using System;
using System.Collections.Generic;
using System.Threading.Tasks;
using SI.Bindable;
using SI.Core;

// Compile the real MarkStep with only its game/channel boundaries faked. No game, save
// or proprietary assemblies are loaded. In particular NewsItemReference has NO bool setter.
FmAgent.Inbox.CheckImportant(false);
FmAgent.Inbox.CheckImportant(false, reprobe: true);
FmAgent.Inbox.CheckImportant(false, liveNode: true);
FmAgent.Inbox.CheckImportant(false, reprobe: true, exhaust: true);
FmAgent.Inbox.CheckImportant(true);
FmAgent.Inbox.CheckImportantTimeoutDiagnostics();
FmAgent.Inbox.CheckReadBackLimit(timed: false, lastSucceeds: false);
FmAgent.Inbox.CheckReadBackLimit(timed: true, lastSucceeds: false);
FmAgent.Inbox.CheckReadBackLimit(timed: true, lastSucceeds: true);
Console.WriteLine("important: verified, stale read-back, reorder budget, no-op, timeout evidence: PASS");

namespace FmAgent
{
    internal static partial class Inbox
    {
        private enum Mode { Mark }
        private enum Step { Mark, Cleanup }
        private enum FieldKind { Value }
        private sealed class Field { public string Key; public uint Id; public FieldKind Kind; }
        private sealed class Channel
        {
            public bool Ready = true;
            public Bindings.Key Key;
            public Field Field;
            public TypedValue Value;
            public readonly List<TypedValue> Retired = new();
        }
        private sealed class Job
        {
            public int Budget = 8;
            public MarkState Mark;
            public readonly FM.UI.NewsItemReference Human = new("manager");
            public FM.UI.NewsItemReference Team => null;
            public readonly Channel ListChannel = new();
            public readonly List<Channel> Sweep = new();
            public readonly List<Channel> Flags = new();
            public Step Step;
            public object Reply;
            public readonly TaskCompletionSource<object> Completion = new();
        }
        private static Job active;
        private static Job BeginJob(Mode _, bool __, bool ___) => active = new();
        private static FM.UI.NewsItemReference FindHuman() => active.Human;
        private static TypedValue LiveListValue(Job j) => j.ListChannel.Value;
        private static int CountOf(TypedValue list) => ((Array)list.Data).Length;
        private static FM.UI.NewsItemReference ReferenceAtIndex(TypedValue list, int i) =>
            ((FM.UI.NewsItemReference[])list.Data)[i];
        private static uint PropertyId(string property) => property == "NewsItemIsImportant" ? 11U : 22U;
        private static bool? ParseBool(TypedValue v) => v?.Data as bool?;
        private static readonly Bindings render = new();
        private static Bindings BindingsInstance() => render;
        private static bool initiallyStarred;
        private static Channel OpenChannel(Job job, FM.UI.NewsItemReference target, Field field,
            FM.UI.NewsItemReference human, FM.UI.NewsItemReference team)
        {
            Check(target.GetPersistentIdentity() == "news:73" && field.Key == "NewsItemIsImportant",
                "wrong property or target");
            var channel = new Channel { Key = new(101 + job.Flags.Count), Field = field,
                Value = TypedValue.Create(initiallyStarred) };
            job.Flags.Add(channel);
            return channel;
        }
        private static void Check(bool ok, string error) { if (!ok) throw new Exception(error); }
        private static void TickUntil(Func<bool> done)
        {
            for (int i = 0; i < 32 && !done(); i++) MarkStep(active);
            Check(done(), "state machine did not reach expected step");
        }
        // A list callback can force a read leaf replacement without any timer firing.
        // Reorders and timed probes must spend one shared post-dispatch budget.
        internal static void CheckReadBackLimit(bool timed, bool lastSucceeds)
        {
            initiallyStarred = false;
            render.Nodes.Clear();
            var writes = GameSubsystems.Interop.Writes;
            writes.Clear();
            _ = BeginMark("news:73", "important");
            var rows = new FM.UI.NewsItemReference[] { new("news:72"), new("news:73") };
            active.ListChannel.Value = new TypedValue(rows);
            TickUntil(() => writes.Count == 1);
            active.Mark.NextProbeAt = long.MaxValue;
            TickUntil(() => active.Flags.Count == 2);

            void Reorder()
            {
                active.ListChannel.Retired.Add(active.ListChannel.Value);
                rows = (FM.UI.NewsItemReference[])rows.Clone();
                Array.Reverse(rows);
                active.ListChannel.Value = new TypedValue(rows);
            }

            if (timed) active.Mark.NextProbeAt = 0;
            else Reorder();
            TickUntil(() => active.Flags.Count == 3);
            active.Mark.NextProbeAt = long.MaxValue;
            Reorder();
            TickUntil(() => active.Flags.Count == 4);
            var third = active.Flags[3];
            if (lastSucceeds)
            {
                third.Value = TypedValue.Create(true);
                TickUntil(() => active.Step == Step.Cleanup);
                Check(active.Reply != null, "last allowed leaf was ignored");
            }
            else
            {
                active.Mark.NextProbeAt = 0;
                MarkStep(active);
                Check(!active.Sweep.Contains(third), "timer discarded the last allowed read");
                third.Value = TypedValue.Create(true); // obsolete as soon as the list changes
                Reorder();
                try
                {
                    for (int i = 0; i < 10; i++) MarkStep(active);
                    throw new Exception("inbox churn did not exhaust the independent read budget");
                }
                catch (InvalidOperationException ex)
                {
                    Check(ex.Message.Contains("sent once but was not verified") &&
                        ex.Message.Contains("independent_leaves=3") && !ex.Message.Contains("news:73") &&
                        !ex.Message.Contains("manager"), "inaccurate or sensitive budget error");
                    Check(active.Reply == null, "stale leaf certified the write");
                }
            }
            Check(active.Flags.Count == 4 && active.Mark.ReadBackLeaves == 3 && writes.Count == 1 &&
                !active.Sweep.Contains(active.Flags[0]), "extra channel, repeated write or lost write leaf");
        }

        internal static void CheckImportantTimeoutDiagnostics()
        {
            static void Match(MarkState mark, string evidence)
            {
                var message = MarkTimeout(mark).Message;
                Check(message.EndsWith(evidence, StringComparison.Ordinal), "missing precise timeout evidence: " + message);
                Check(!message.Contains("news:73") && !message.Contains("manager"),
                    "timeout evidence leaks identity");
            }

            // Before the write; legacy read/unread errors are unchanged.
            Check(MarkTimeout(new MarkState { Action = "important" }).Message.EndsWith("no write sent"),
                "incorrect pre-dispatch timeout");
            foreach (var action in new[] { "read", "unread" })
                Match(new MarkState { Action = action, Dispatched = true }, "inspect before retrying");

            initiallyStarred = false;
            render.Nodes.Clear();
            var writes = GameSubsystems.Interop.Writes;
            writes.Clear();
            _ = BeginMark("news:73", "important");
            active.ListChannel.Value = new TypedValue(new FM.UI.NewsItemReference[] { new("news:73") });
            TickUntil(() => writes.Count == 1);
            active.Mark.NextProbeAt = long.MaxValue;
            Match(active.Mark, "independent_leaves=0, latest_callback=unavailable, latest_live_node=unavailable");
            active.Flags[0].Value = TypedValue.Create(true); // the write-leaf echo is not evidence
            TickUntil(() => active.Flags.Count == 2);
            var leaf = active.Flags[1];
            leaf.Ready = false;
            MarkStep(active);
            Match(active.Mark, "independent_leaves=1, latest_callback=unavailable, latest_live_node=unavailable");
            render.Nodes[leaf.Key] = new() { Value = TypedValue.Create(false) };
            MarkStep(active);
            Match(active.Mark, "independent_leaves=1, latest_callback=unavailable, latest_live_node=false");
            leaf.Ready = true;
            leaf.Value = TypedValue.Create(true); // conflicting callback; existing live false wins
            MarkStep(active);
            Match(active.Mark, "independent_leaves=1, latest_callback=true, latest_live_node=false");
            Check(writes.Count == 1 && active.Reply == null, "timeout diagnostics confirmed or repeated the write");
        }

        internal static void CheckImportant(bool alreadyStarred, bool reprobe = false, bool liveNode = false, bool exhaust = false)
        {
            initiallyStarred = alreadyStarred;
            render.Nodes.Clear();
            var writes = GameSubsystems.Interop.Writes;
            writes.Clear();
            _ = BeginMark("news:73", "important");
            var rows = new FM.UI.NewsItemReference[] { new("news:72"), new("news:73") };
            active.ListChannel.Value = new TypedValue(rows);
            if (!alreadyStarred)
            {
                TickUntil(() => writes.Count > 0);
                active.Mark.NextProbeAt = long.MaxValue; // no dependency on machine timing
                var write = active.Flags[0];
                Check(writes[0] == (write.Key, true) && !active.Sweep.Contains(write),
                    "write did not target or retain the live importance leaf");
                write.Value = TypedValue.Create(true); // echo on the WRITE key is not proof
                Array.Reverse(rows); // the same persistent ID is now at a different index
                active.ListChannel.Retired.Add(active.ListChannel.Value);
                TickUntil(() => active.Flags.Count == 2);
                for (int i = 0; i < 3; i++) MarkStep(active);
                Check(active.Reply == null && writes.Count == 1, "stale read confirmed or resent");
                var readback = active.Flags[1];
                Check(readback.Key != write.Key, "verification reused the write channel");
                if (reprobe)
                {
                    readback.Ready = false; // no first callback from the new subscription
                    active.Mark.NextProbeAt = 0;
                    TickUntil(() => active.Flags.Count == 3);
                    Check(active.Sweep.Contains(readback) && !active.Sweep.Contains(write) &&
                          writes.Count == 1 && active.Reply == null, "refresh resent the write or reused its channel");
                    readback = active.Flags[2];
                    if (exhaust)
                    {
                        readback.Ready = false;
                        active.Mark.NextProbeAt = 0;
                        TickUntil(() => active.Flags.Count == 4);
                        readback = active.Flags[3];
                        active.Mark.NextProbeAt = 0;
                        for (int i = 0; i < 10; i++) MarkStep(active);
                        Check(active.Flags.Count == 4 && writes.Count == 1 && active.Reply == null,
                            "probe budget exceeded or a missing callback confirmed the flag");
                    }
                }
                if (liveNode)
                {
                    readback.Ready = false;
                    render.Nodes[readback.Key] = new() { Value = TypedValue.Create(true) };
                }
                else readback.Value = TypedValue.Create(true); // independent native callback
            }
            TickUntil(() => active.Step == Step.Cleanup);
            var r = (Dictionary<string, object>)active.Reply;
            Check((string)r["message_id"] == "news:73" && (bool)r["before"] == alreadyStarred &&
                (bool)r["after"] && (bool)r["dispatched"] == !alreadyStarred &&
                writes.Count == (alreadyStarred ? 0 : 1), "incorrect native receipt");
        }
    }
}

namespace SI.Bindable { public class Bindings {
    public record struct Key(int Id);
    public class Node { public TypedValue Value; }
    public Dictionary<Key,Node> Nodes = new();
    public Node GetNode(ref Key key) => Nodes.GetValueOrDefault(key);
} }
namespace SI.Core
{
    public sealed class TypedValue
    {
        public object Data { get; }
        public bool IsNull => Data == null;
        public TypedValue(object data) => Data = data;
        public static TypedValue Create(bool value) => new(value);
    }
    public static class GameSubsystems
    {
        public static readonly FM.GamePlugin.GameInteropSubsystem Interop = new();
        public static T Get<T>() where T : class => Interop as T;
    }
}
namespace SI.Interop { public class InteropReference {} }
namespace FM.UI
{
    public sealed class NewsItemReference : SI.Interop.InteropReference
    {
        private readonly string id;
        public NewsItemReference(string id) => this.id = id;
        public string GetPersistentIdentity() => id;
        public bool AcceptsProperty(uint prop) => prop == 11;
        public T TryCast<T>() where T : class => this as T;
    }
}
namespace FM.GamePlugin
{
    public sealed class GameInteropSubsystem
    {
        public readonly List<(Bindings.Key, bool)> Writes = new();
        public void UpdateChannelData(Bindings.Key key, TypedValue value) => Writes.Add((key, (bool)value.Data));
        public void SendEvent(int unused, FM.UI.NewsItemReference target, TypedValue value) =>
            throw new Exception("important must not dispatch a read/unread event");
    }
}
