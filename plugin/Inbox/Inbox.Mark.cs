using System;
using System.Collections.Generic;
using System.Threading.Tasks;
using SI.Bindable;
using SI.Core;

namespace FmAgent;

internal static partial class Inbox
{
    private const int MaxImportantReadBackLeaves = 3;
    private const string UnverifiedMark = "inbox flag was sent once but was not verified; inspect before retrying";

    // One instance per Inbox job. No game object, row index or channel survives that job.
    private sealed class MarkState
    {
        public string Id, Action, ManagerId;
        public int Generation = -1, Count, Cursor, Index = -1;
        public FM.UI.NewsItemReference Target;
        public Channel Flag;
        public bool? Before;
        public bool Dispatched;
        public long NextProbeAt;
        public int ReadBackLeaves;
        public bool? LastReadBackCallback, LastReadBackNode;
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

        var verifyingImportance = mark.Dispatched && mark.Action == "important";
        if (mark.Flag == null)
        {
            // A replacement snapshot also retires a read leaf. Never open a fourth
            // subscription or certify this generation using a retired observation.
            if (verifyingImportance && mark.ReadBackLeaves >= MaxImportantReadBackLeaves)
                throw new InvalidOperationException(UnverifiedMark +
                    $"; inbox changed after important read-back: independent_leaves={mark.ReadBackLeaves}");
            var field = new Field { Key = mark.Property, Id = PropertyId(mark.Property), Kind = FieldKind.Value };
            if (!mark.Target.AcceptsProperty(field.Id))
                throw new InvalidOperationException(mark.Property + " is not available on the target");
            mark.Flag = OpenChannel(job, mark.Target, field, job.Human, job.Team);
            if (verifyingImportance)
            {
                mark.ReadBackLeaves++;
                mark.LastReadBackCallback = null;
                mark.LastReadBackNode = null;
            }
            return true;
        }
        if (!mark.Flag.Ready && !verifyingImportance) return false;
        // An independent read leaf can be updated before (or without) its first callback.
        var observed = mark.Flag.Ready ? ParseBool(mark.Flag.Value) : null;
        if (verifyingImportance)
        {
            // Report the channels separately if the watchdog expires. Differentiate a
            // missing observation from a flag that is still false; neither is a receipt.
            mark.LastReadBackCallback = observed;
            mark.LastReadBackNode = null;
            // This is a separate, post-dispatch read leaf, never the write channel. The
            // callback snapshot may remain stale even when the live leaf has refreshed.
            try
            {
                var key = mark.Flag.Key;
                var valueNow = ParseBool(BindingsInstance().GetNode(ref key)?.Value);
                mark.LastReadBackNode = valueNow;
                if (valueNow.HasValue) observed = valueNow;
            }
            catch { /* The independent callback remains usable if the node is not ready. */ }
        }
        if (!observed.HasValue && !verifyingImportance)
            throw new InvalidOperationException(mark.Property + " did not report a boolean");

        if (!mark.Before.HasValue) mark.Before = observed;
        if (observed == mark.Want)
        {
            job.Reply = new Dictionary<string, object> {
                ["message_id"] = mark.Id, ["action"] = mark.Action, ["before"] = mark.Before.Value,
                ["after"] = observed.Value, ["dispatched"] = mark.Dispatched,
            };
            job.Step = Step.Cleanup; // owned channels drain before completing the task
            return true;
        }
        if (mark.Dispatched)
        {
            // A read opened immediately after an asynchronous write may cache the old flag
            // and not deliver another callback. Reopen only the independent read subscription,
            // at most twice, within the original watchdog. The mutation is never repeated.
            if (verifyingImportance && mark.ReadBackLeaves < MaxImportantReadBackLeaves &&
                Environment.TickCount64 >= mark.NextProbeAt)
            {
                mark.NextProbeAt = Environment.TickCount64 + 750;
                job.Sweep.Add(mark.Flag);
                mark.Flag = null;
                return true;
            }
            return false;
        }

        var interop = SI.Core.GameSubsystems.Get<FM.GamePlugin.GameInteropSubsystem>()
            ?? throw new InvalidOperationException("the game interoperability subsystem is unavailable");
        mark.Dispatched = true;
        if (mark.Action == "important")
        {
            // The game writes through the subscribed property leaf, not a setter on the
            // NewsItemReference. Do not set the local node: its echo is not native evidence.
            interop.UpdateChannelData(mark.Flag.Key, TypedValue.Create(true));
        }
        else if (mark.Want) interop.SendEvent(75, mark.Target, TypedValue.Create(true));
        else interop.SendEvent(138, mark.Target, TypedValue.Create(false));

        // Keep the write channel owned until cleanup: the game may consume the queued
        // update on a later frame. Re-resolve the ID and use a distinct fresh channel for
        // verification; neither an acknowledgement nor an echo on the write leaf suffices.
        mark.NextProbeAt = Environment.TickCount64 + 250;
        ResetMarkScan(job, mark, keepWriteChannel: mark.Action == "important");
        return true;
    }

    private static TimeoutException MarkTimeout(MarkState mark)
    {
        if (!mark.Dispatched)
            return new TimeoutException("could not resolve a unique inbox message and flag before timeout; no write sent");
        if (mark.Action != "important") return new TimeoutException(UnverifiedMark);
        // Diagnostics contain no message/manager contents or identifiers. A sample is
        // meaningful only on a fresh leaf after re-resolving the same manager and message.
        return new TimeoutException(UnverifiedMark + "; important read-back: " +
            $"independent_leaves={mark.ReadBackLeaves}, " +
            $"latest_callback={DescribeMarkFlag(mark.LastReadBackCallback)}, " +
            $"latest_live_node={DescribeMarkFlag(mark.LastReadBackNode)}");
    }

    private static string DescribeMarkFlag(bool? value) =>
        value == true ? "true" : value == false ? "false" : "unavailable";

    private static FM.UI.NewsItemReference NewsAt(TypedValue list, int index) =>
        ReferenceAtIndex(list, index)?.TryCast<FM.UI.NewsItemReference>();

    private static void ResetMarkScan(Job job, MarkState mark, bool keepWriteChannel = false)
    {
        if (mark.Flag != null && !keepWriteChannel) job.Sweep.Add(mark.Flag);
        mark.Flag = null;
        mark.LastReadBackCallback = null;
        mark.LastReadBackNode = null;
        mark.Target = null;
        mark.Generation = -1;
        mark.Index = -1;
        mark.Cursor = 0;
    }
}
