using System;
using System.Collections.Generic;
using System.Reflection;
using System.Threading.Tasks;
using SI.Bindable;
using SI.Core;
using SI.Interop;

namespace FmAgent;

internal static partial class Inbox
{
    // One instance per Inbox job. No game object, row index or channel survives that job.
    private sealed class MarkState
    {
        public string Id, Action, ManagerId;
        public int Generation = -1, Count, Cursor, Index = -1;
        public FM.UI.NewsItemReference Target;
        public Channel Flag;
        public bool? Before;
        public bool Dispatched;
        public bool Want => Action != "unread";
        public string Property => Action == "important" ? "NewsItemIsImportant" : "NewsItemHasBeenRead";
    }

    public static Task<object> BeginMark(string id, string action)
    {
        if (string.IsNullOrWhiteSpace(id) || id.Length > 200 ||
            action is not ("read" or "unread" or "important"))
            throw new ArgumentException("inbox_mark needs a persistent message_id and read, unread or important");
        var job = BeginJob(Mode.Mark, false, false);
        job.Mark = new MarkState { Id = id, Action = action };
        return job.Completion.Task;
    }

    // HumanPortalFilteredMessages is the full reference list; the returned inbox page can
    // be partial merely because title/body/flags could not all be hydrated before timeout.
    // Scan references without opening a single property per non-target row. Each tick uses
    // the same action/time/ownership budgets as the other Inbox jobs.
    private static bool MarkStep(Job job)
    {
        job.Budget--;
        var mark = job.Mark;
        var list = job.ListChannel;
        if (!list.Ready) return false;
        // A callback can fire before every list entry materialises: prefer the live value,
        // never a paged result or an old row index, exactly as the regular inbox reader does.
        var value = LiveListValue(job);
        if (value == null || value.IsNull) value = list.Value;
        if (value == null || value.IsNull) return false;

        if (mark.Generation < 0)
        {
            mark.ManagerId ??= job.Human.GetPersistentIdentity();
            if (string.IsNullOrWhiteSpace(mark.ManagerId))
                throw new InvalidOperationException("the active manager has no persistent identity");
            mark.Generation = list.Retired.Count;
            mark.Count = CountOf(value);
        }

        // If a callback replaced the snapshot, do not mix rows between generations.
        // A read/unread event may reorder the list. Restart only the identity scan (within
        // the original watchdog deadline), never the write.
        if (list.Retired.Count != mark.Generation || CountOf(value) != mark.Count)
        {
            ResetMarkScan(job, mark);
            return true;
        }

        if (mark.Cursor < mark.Count)
        {
            var index = mark.Cursor;
            var target = NewsAt(value, index);
            var id = target?.GetPersistentIdentity();
            if (string.IsNullOrWhiteSpace(id)) return false; // wait for binding or fail on deadline
            if (string.Equals(id, mark.Id, StringComparison.Ordinal))
            {
                if (mark.Index >= 0)
                    throw new InvalidOperationException("more than one inbox message has the requested persistent ID");
                mark.Index = index;
                mark.Target = target;
            }
            mark.Cursor++;
            return true;
        }

        if (mark.Target == null)
            throw new InvalidOperationException("message_id not found in the active manager's inbox");
        // Resolve the index *again*; never send an event to a neighbour after a reorder.
        if (FindHuman()?.GetPersistentIdentity() != mark.ManagerId ||
            NewsAt(value, mark.Index)?.GetPersistentIdentity() != mark.Id)
            throw new InvalidOperationException("active manager or inbox message changed during flag handling");

        if (mark.Flag == null)
        {
            var field = new Field { Key = mark.Property, Id = PropertyId(mark.Property), Kind = FieldKind.Value };
            if (!mark.Target.AcceptsProperty(field.Id))
                throw new InvalidOperationException(mark.Property + " is not available on the target");
            mark.Flag = OpenChannel(job, mark.Target, field, job.Human, job.Team);
            return true;
        }
        if (!mark.Flag.Ready) return false;
        var observed = ParseBool(mark.Flag.Value);
        if (!observed.HasValue)
            throw new InvalidOperationException(mark.Property + " did not report a boolean");

        if (!mark.Before.HasValue) mark.Before = observed;
        if (observed.Value == mark.Want)
        {
            job.Reply = new Dictionary<string, object> {
                ["message_id"] = mark.Id, ["action"] = mark.Action, ["before"] = mark.Before.Value,
                ["after"] = observed.Value, ["dispatched"] = mark.Dispatched,
            };
            job.Step = Step.Cleanup; // owned channels drain before completing the task
            return true;
        }
        if (mark.Dispatched) return false; // await a fresh callback; watchdog never resends

        if (mark.Action == "important")
        {
            // Different builds need not expose a writable boolean on InteropReference.
            // Never coerce true into an integer setter or write into our own subscription
            // node: either can look successful without changing NewsItemIsImportant.
            var setter = typeof(InteropReference).GetMethod("SetValue",
                BindingFlags.Instance | BindingFlags.Public | BindingFlags.ExactBinding, null,
                new[] { typeof(uint), typeof(bool) }, null);
            if (setter == null)
                throw new InvalidOperationException("NewsItemIsImportant is read-only through this bridge build (no boolean setter); nothing changed");
            mark.Dispatched = true;
            setter.Invoke(mark.Target, new object[] { mark.Flag.Field.Id, true });
        }
        else
        {
            var interop = SI.Core.GameSubsystems.Get<FM.GamePlugin.GameInteropSubsystem>()
                ?? throw new InvalidOperationException("the game interoperability subsystem is unavailable");
            mark.Dispatched = true;
            if (mark.Want) interop.SendEvent(75, mark.Target, TypedValue.Create(true));
            else interop.SendEvent(138, mark.Target, TypedValue.Create(false));
        }
        // The pre-dispatch observation is not a read-back. Freshly bind only the target
        // flag after resolving the ID again; a stale value cannot confirm the write.
        ResetMarkScan(job, mark);
        return true;
    }

    private static FM.UI.NewsItemReference NewsAt(TypedValue list, int index) =>
        ReferenceAtIndex(list, index)?.TryCast<FM.UI.NewsItemReference>();

    private static void ResetMarkScan(Job job, MarkState mark)
    {
        if (mark.Flag != null) job.Sweep.Add(mark.Flag);
        mark.Flag = null;
        mark.Target = null;
        mark.Generation = -1;
        mark.Index = -1;
        mark.Cursor = 0;
    }
}
