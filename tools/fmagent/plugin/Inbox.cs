using System;
using System.Collections.Generic;
using System.Globalization;
using System.Reflection;
using System.Text;
using System.Threading.Tasks;
using Il2CppInterop.Runtime;
using Il2CppInterop.Runtime.InteropTypes;
using SI.Bindable;
using SI.Bindable.Reference.Core;
using SI.Core;
using SI.Interop;

namespace FmAgent;

/// <summary>
/// Read-only reader for the manager's inbox, ported from the MIT upstream
/// (MadDogFG/fm27-assistant-mcp): the list is a native property channel opened on the
/// active <c>human</c> reference, and each row is a <c>FM.UI.NewsItemReference</c> whose
/// fields are further property channels keyed by row index.
///
/// Field names come from a live run of <c>inbox_fields</c>: the clean title/body are
/// <c>ManagerTaskTitle</c>/<c>NewsFirstBubbleSpeechString</c> (the News*String properties
/// return templates with serialized arguments), and the sender is <c>NewsPersonSender</c>.
///
/// Nothing here writes a property, sends a native event or drives UI input. A request is
/// handed to the main thread, split into frames (a property value arrives through a native
/// callback on a later tick, and the streamed list materialises rows progressively) and
/// completed through a <see cref="Task"/>; the socket thread keeps waiting while the game
/// keeps running. When the deadline expires the page is returned with
/// <c>"partial": true</c> instead of failing.
/// </summary>
internal static class Inbox
{
    private const int MaxMessages = 200;
    private const int MaxProperties = 100;
    private const int RowsPerBatch = 4;       // 17 fields per row => 68 channels in flight
    private const int PropertiesPerBatch = 16;
    private const int MaxSenderNameFields = 8;
    private const int MaxSenderJobFields = 8;
    private const int BatchTimeoutMs = 2000;
    private const int ColdGraceMs = 400;       // never-delivered fields get a short grace
    private const int TeamTimeoutMs = 1200;
    private const int StallTimeoutMs = 3000;   // unmaterialised rows end the page as partial
    private const int JobTimeoutMs = 15000;
    private const int MaxTextChars = 500;

    private static readonly string SessionId = Guid.NewGuid().ToString("N");
    private static readonly Dictionary<string, uint> PropertyIdsByName = new(StringComparer.Ordinal);
    private static readonly Dictionary<uint, string> PropertyNamesById = new();

    private static Bindings _bindings;
    private static Bindings.ValueChangedCallback _callback;
    private static ulong _nextRoot;

    private static readonly Dictionary<ulong, Channel> Channels = new();
    private static Job _job;

    private enum FieldKind
    {
        Value,       // a row field, reported in the message object
        SenderName,  // candidate property for the sender's display name
        SenderJob,   // candidate property for the sender's job
    }

    /// <summary>Opened property channel: a private root node plus the bound property leaf.</summary>
    private sealed class Channel
    {
        public Bindings.Key Key;
        public Bindings.Key Root;
        public string Name;
        public TypedValue Value;
        public bool Ready;
        public readonly List<TypedValue> Retired = new();
    }

    private sealed class Field
    {
        public string Key;
        public uint Id;
        public FieldKind Kind;
        public int Priority;      // sender candidates: lower wins
        public bool Delivered;    // has ever returned a value in this request
    }

    private sealed class Row
    {
        public int Index;
        public InteropReference Reference;
        public string Identity;
        public string SenderIdentity;
        public readonly List<Channel> Channels = new();
        public readonly Dictionary<string, Channel> ByKey = new(StringComparer.Ordinal);
        public Dictionary<string, object> Data;
    }

    private sealed class Batch
    {
        public long StartedAt;
        public readonly List<Row> Rows = new();
        public List<Field> Fields;
        public int Cursor;
    }

    private enum Mode
    {
        List,
        Fields,
    }

    private enum Step
    {
        Start,
        Team,
        List,
        Unread,
        Rows,
        Done,
    }

    private sealed class Job
    {
        public Mode Mode;
        public TaskCompletionSource<object> Completion;
        public long Deadline;
        public Step Step = Step.Start;

        public InteropReference Human;
        public InteropReference Team;
        public bool TeamTried;
        public Channel TeamChannel;
        public long TeamStartedAt;

        public Channel ListChannel;
        public int Total;
        public Channel UnreadChannel;
        public int? Unread;

        public Batch Batch;
        public int NextIndex;
        public long StallSince;
        public bool ForcedPartial;
        public readonly List<Field> Fields = new();

        public readonly List<Row> Rows = new();
        public readonly List<object> Properties = new();

        // Sender resolution: one distinct sender at a time, cached by identity.
        public readonly List<string> PendingSenders = new();
        public readonly HashSet<string> SenderQueued = new(StringComparer.Ordinal);
        public readonly Dictionary<string, InteropReference> SenderRefs = new(StringComparer.Ordinal);
        public readonly Dictionary<string, TypedValue> SenderValues = new(StringComparer.Ordinal);
        public readonly Dictionary<string, Dictionary<string, object>> SenderCache = new(StringComparer.Ordinal);
        public Batch SenderBatch;
        public string SenderIdentity;
    }

    // ------------------------------------------------------------------ ops

    public static Task<object> BeginList() => Begin(Mode.List);

    public static Task<object> BeginFields() => Begin(Mode.Fields);

    private static Task<object> Begin(Mode mode)
    {
        if (_job != null)
        {
            return Task.FromException<object>(new InvalidOperationException("another inbox request is still running"));
        }

        var job = new Job
        {
            Mode = mode,
            Completion = new TaskCompletionSource<object>(TaskCreationOptions.RunContinuationsAsynchronously),
            Deadline = Environment.TickCount64 + JobTimeoutMs,
        };
        if (mode == Mode.List)
        {
            ListFields(job.Fields);
        }
        _job = job;
        try
        {
            TickJob(job);
        }
        catch (Exception error)
        {
            FinishError(job, error);
        }
        return job.Completion.Task;
    }

    /// <summary>Advances the current job one frame. Called from the injected Update loop.</summary>
    public static void Tick()
    {
        var job = _job;
        if (job == null)
        {
            return;
        }
        try
        {
            if (job.Completion.Task.IsCompleted)
            {
                _job = null;
                return;
            }
            if (Environment.TickCount64 > job.Deadline)
            {
                // A page already in progress is returned as-is, flagged partial; only a
                // request that never got the list at all is a failure.
                if (job.ListChannel != null && job.ListChannel.Ready)
                {
                    try
                    {
                        FinishSuccess(job, true);
                        return;
                    }
                    catch (Exception error)
                    {
                        FinishError(job, error);
                        return;
                    }
                }
                FinishError(job, new TimeoutException("the inbox did not answer within " + (JobTimeoutMs / 1000) + "s"));
                return;
            }
            TickJob(job);
        }
        catch (Exception error)
        {
            FinishError(job, error);
        }
    }

    private static void TickJob(Job job)
    {
        while (true)
        {
            switch (job.Step)
            {
                case Step.Start:
                    job.Human = FindHuman();
                    job.Step = Step.Team;
                    break;
                case Step.Team:
                    if (!EnsureTeam(job)) return;
                    job.Step = Step.List;
                    break;
                case Step.List:
                    if (!EnsureList(job)) return;
                    job.Step = job.Mode == Mode.List ? Step.Unread : Step.Rows;
                    break;
                case Step.Unread:
                    EnsureUnread(job);
                    job.Step = Step.Rows;
                    break;
                case Step.Rows:
                    if (!Advance(job)) return;
                    job.Step = Step.Done;
                    break;
                case Step.Done:
                    FinishSuccess(job, false);
                    return;
            }
        }
    }

    // ----------------------------------------------------------- references

    private static Bindings GetBindings()
    {
        if (_bindings != null)
        {
            return _bindings;
        }
        var subsystem = SI.Core.GameSubsystems.Get<SI.Bindable.BindingSubsystem>();
        if (subsystem == null)
        {
            throw new InvalidOperationException("Binding subsystem is unavailable");
        }
        _bindings = subsystem;
        return _bindings;
    }

    private static Bindings.ValueChangedCallback Callback()
    {
        if (_callback == null)
        {
            _callback = DelegateSupport.ConvertDelegate<Bindings.ValueChangedCallback>(
                new Action<Bindings.Key, TypedValue>(OnValueChanged));
        }
        return _callback;
    }

    private static void OnValueChanged(Bindings.Key key, TypedValue value)
    {
        try
        {
            if (!Channels.TryGetValue(key.m_key, out var channel))
            {
                return;
            }
            var copy = value == null ? null : TypedValue.CreateCopyFrom(value);
            var previous = channel.Value;
            channel.Value = copy;
            channel.Ready = true;
            // Keep earlier snapshots alive until the request ends: a row reference read from
            // the old list value must not dangle if the game pushes an update mid-batch.
            if (previous != null && !ReferenceEquals(previous, copy))
            {
                channel.Retired.Add(previous);
            }
        }
        catch
        {
            // A callback must never abort the game thread.
        }
    }

    // The upstream walks the live Bindings tree for a node named "Human" and keeps one
    // distinct PersonReference; 0 or >1 candidates is an error, never a guess.
    private static InteropReference FindHuman()
    {
        var found = new Dictionary<string, InteropReference>(StringComparer.Ordinal);
        var visited = 0;
        Walk(BindingsInstance().RootNode, found, ref visited, 0);
        if (found.Count == 0)
        {
            throw new InvalidOperationException("no active manager reference (no 'Human' binding node; load a save)");
        }
        if (found.Count > 1)
        {
            throw new InvalidOperationException("expected one active human reference; found " + found.Count);
        }
        foreach (var reference in found.Values)
        {
            return reference;
        }
        throw new InvalidOperationException("no active manager reference");
    }

    private static Bindings BindingsInstance() => GetBindings();

    private static void Walk(IReadOnlyNode node, Dictionary<string, InteropReference> result, ref int visited, int depth)
    {
        if (node == null || visited++ > 10000 || depth > 80)
        {
            return;
        }
        try
        {
            var name = node.Name;
            // Never treat our own subscription roots (and their context children) as the
            // manager: stale ones could otherwise look like a second human reference.
            if (!string.IsNullOrEmpty(name) && name.StartsWith("FmAgentInbox", StringComparison.Ordinal))
            {
                return;
            }
            if (name == "Human")
            {
                var reference = Raw(node.Value)?.TryCast<FM.UI.PersonReference>();
                if (reference != null)
                {
                    var identity = null as string;
                    try { identity = reference.GetPersistentIdentity(); } catch { }
                    result[string.IsNullOrEmpty(identity) ? "ptr:" + reference.Pointer : identity] = reference;
                }
            }
        }
        catch
        {
            // A single malformed node must not abort the walk.
        }

        IReadOnlyNode child;
        try { child = node.FirstChild; } catch { return; }
        while (child != null && visited < 10000)
        {
            Walk(child, result, ref visited, depth + 1);
            try { child = child.NextSibling; } catch { return; }
        }
    }

    // ------------------------------------------------------------- channels

    private static bool EnsureTeam(Job job)
    {
        if (job.TeamTried)
        {
            if (job.TeamChannel != null && job.TeamChannel.Ready)
            {
                job.Team = ReferenceOf(job.TeamChannel);
                return true;
            }
            if (job.TeamChannel != null && !job.TeamChannel.Ready &&
                Environment.TickCount64 - job.TeamStartedAt < TeamTimeoutMs)
            {
                return false;
            }
            // Unemployed managers simply have no Team; the list itself decides whether it
            // is required (missing required context is reported, never guessed).
            if (job.TeamChannel != null)
            {
                CloseChannel(job.TeamChannel);
                job.TeamChannel = null;
            }
            return true;
        }

        job.TeamTried = true;
        try
        {
            var id = PropertyId("Team");
            if (!job.Human.AcceptsProperty(id))
            {
                return true;
            }
            job.TeamChannel = Open(job.Human, id, job.Human, null);
            job.TeamStartedAt = Environment.TickCount64;
            SafeUpdate();
            RefreshChannels();
            if (job.TeamChannel.Ready)
            {
                job.Team = ReferenceOf(job.TeamChannel);
                return true;
            }
            return false;
        }
        catch
        {
            job.Team = null;
            return true;
        }
    }

    private static bool EnsureList(Job job)
    {
        if (job.ListChannel == null)
        {
            var id = PropertyId("HumanPortalFilteredMessages");
            if (!job.Human.AcceptsProperty(id))
            {
                throw new InvalidOperationException("the active manager does not accept HumanPortalFilteredMessages");
            }
            job.ListChannel = Open(job.Human, id, job.Human, job.Team);
            SafeUpdate();
            RefreshChannels();
        }
        if (!job.ListChannel.Ready)
        {
            return false;
        }
        var value = job.ListChannel.Value;
        if (value == null || value.IsNull)
        {
            throw new InvalidOperationException("the complete inbox returned no value");
        }
        job.Total = CountOf(value);
        return true;
    }

    private static void EnsureUnread(Job job)
    {
        if (job.UnreadChannel == null)
        {
            try
            {
                var id = PropertyId("NumberUnreadMessages");
                if (!job.Human.AcceptsProperty(id))
                {
                    return;
                }
                job.UnreadChannel = Open(job.Human, id, job.Human, job.Team);
                SafeUpdate();
                RefreshChannels();
            }
            catch
            {
                job.UnreadChannel = null;
            }
        }
        if (job.UnreadChannel != null && job.UnreadChannel.Ready && !job.Unread.HasValue)
        {
            job.Unread = ParseInt(job.UnreadChannel.Value);
        }
    }

    /// <summary>The list total right now: the streamed list grows as the game materialises rows.</summary>
    private static int CurrentTotal(Job job)
    {
        try
        {
            if (job.ListChannel != null && job.ListChannel.Ready &&
                job.ListChannel.Value != null && !job.ListChannel.Value.IsNull)
            {
                return CountOf(job.ListChannel.Value);
            }
        }
        catch
        {
            // Fall back to the total seen when the list arrived.
        }
        return job.Total;
    }

    // ---------------------------------------------------------------- rows

    private static bool Advance(Job job)
    {
        if (job.Mode == Mode.Fields)
        {
            return AdvanceFields(job);
        }

        // Senders discovered by the previous row batch are resolved first, one distinct
        // sender at a time, so the channel budget stays bounded.
        while (job.SenderBatch != null || job.PendingSenders.Count > 0)
        {
            if (job.SenderBatch == null)
            {
                StartSenderBatch(job);
                if (job.SenderBatch == null)
                {
                    continue; // identity skipped (no reference / no candidates)
                }
            }
            if (!PumpSenderBatch(job))
            {
                return false;
            }
        }

        var limit = Math.Min(CurrentTotal(job), MaxMessages);
        if (job.NextIndex >= limit)
        {
            return true;
        }

        if (job.Batch == null)
        {
            job.Batch = BuildBatch(job, Math.Min(RowsPerBatch, limit - job.NextIndex));
            if (job.Batch.Rows.Count == 0)
            {
                // The streamed list has not materialised this row yet; retry next frame.
                // If it never does, end the page as partial instead of spinning to the
                // deadline: the count is re-read from the live value every frame.
                job.Batch = null;
                if (Stall(job))
                {
                    job.ForcedPartial = true;
                    return true;
                }
                return false;            }
            job.StallSince = 0;
            SafeUpdate();
            RefreshChannels();
        }

        if (!AllReady(job.Batch))
        {
            RefreshChannels();
            if (!AllReady(job.Batch) &&
                WaitMore(job, job.Batch, Environment.TickCount64 - job.Batch.StartedAt))
            {
                return false;
            }
            // Slow/unavailable fields degrade to null; never a fabricated value.
        }

        foreach (var row in job.Batch.Rows)
        {
            CollectRow(job, row);
        }
        LearnDelivered(job, job.Batch);
        job.NextIndex = job.Batch.Cursor;
        CloseBatch(job.Batch);
        job.Batch = null;

        var done = job.NextIndex >= Math.Min(CurrentTotal(job), MaxMessages);
        return done && job.PendingSenders.Count == 0 && job.SenderBatch == null;
    }

    private static bool AdvanceFields(Job job)
    {
        if (CurrentTotal(job) == 0)
        {
            return true;
        }

        if (job.Fields.Count == 0)
        {
            var row = RowAt(job, 0);
            if (row == null)
            {
                return StallDone(job);
            }
            job.StallSince = 0;
            EnumerateFields(job, row.Reference);
            if (job.Fields.Count == 0)
            {
                return true;
            }
        }

        if (job.NextIndex >= job.Fields.Count)
        {
            return true;
        }

        if (job.Batch == null)
        {
            var row = RowAt(job, 0);
            if (row == null)
            {
                return StallDone(job);
            }
            job.StallSince = 0;
            var batch = new Batch { StartedAt = Environment.TickCount64, Cursor = job.NextIndex };
            var slice = new List<Field>();
            for (var i = job.NextIndex; i < job.Fields.Count && slice.Count < PropertiesPerBatch; i++)
            {
                slice.Add(job.Fields[i]);
            }
            batch.Fields = slice;
            OpenRow(job, row, slice);
            batch.Rows.Add(row);
            job.Batch = batch;
            SafeUpdate();
            RefreshChannels();
        }

        if (!AllReady(job.Batch))
        {
            RefreshChannels();
            if (!AllReady(job.Batch) &&
                WaitMore(job, job.Batch, Environment.TickCount64 - job.Batch.StartedAt))
            {
                return false;
            }
        }

        var current = job.Batch.Rows[0];
        foreach (var field in job.Batch.Fields)
        {
            current.ByKey.TryGetValue(field.Key, out var channel);
            job.Properties.Add(new Dictionary<string, object>
            {
                ["name"] = field.Key,
                ["value"] = DescribeValue(channel?.Value),
            });
        }
        LearnDelivered(job, job.Batch);
        job.NextIndex = job.Batch.Cursor + job.Batch.Fields.Count;
        CloseBatch(job.Batch);
        job.Batch = null;

        return job.NextIndex >= job.Fields.Count;
    }

    /// <summary>
    /// True once a row has been unavailable for <see cref="StallTimeoutMs"/>: the page ends
    /// as partial instead of spinning until the deadline.
    /// </summary>
    private static bool Stall(Job job)
    {
        if (job.StallSince == 0)
        {
            job.StallSince = Environment.TickCount64;
        }
        return Environment.TickCount64 - job.StallSince >= StallTimeoutMs;
    }

    private static bool StallDone(Job job)
    {
        if (!Stall(job))
        {
            return false;
        }
        job.ForcedPartial = true;
        return true;
    }

    private static Batch BuildBatch(Job job, int requested)
    {
        var batch = new Batch { StartedAt = Environment.TickCount64, Cursor = job.NextIndex };
        for (var i = 0; i < requested; i++)
        {
            var row = RowAt(job, job.NextIndex);
            if (row == null)
            {
                break; // not materialised yet; the next frame retries from here
            }
            OpenRow(job, row, job.Fields);
            batch.Rows.Add(row);
            job.NextIndex++;
            batch.Cursor = job.NextIndex;
        }
        return batch;
    }

    /// <summary>The row fields of an inbox message, in output order.</summary>
    private static void ListFields(List<Field> fields)
    {
        AddField(fields, "ManagerTaskTitle", FieldKind.Value);              // clean title
        AddField(fields, "DynamicTitle", FieldKind.Value);                  // title fallback
        AddField(fields, "NewsTitleString", FieldKind.Value);               // title fallback (template)
        AddField(fields, "NewsFirstBubbleSpeechString", FieldKind.Value);   // clean body
        AddField(fields, "NewsBodyString", FieldKind.Value);                // body fallback (template)
        AddField(fields, "NewsItemHasBeenRead", FieldKind.Value);
        AddField(fields, "NewsItemIsImportant", FieldKind.Value);
        AddField(fields, "NewsItemIsPriority", FieldKind.Value);
        AddField(fields, "CanRespond", FieldKind.Value);
        AddField(fields, "NewsHasResponded", FieldKind.Value);
        AddField(fields, "NewsItemTimeSent", FieldKind.Value);
        AddField(fields, "NewsItemAgeString", FieldKind.Value);
        AddField(fields, "ManagerTaskDeadlineDateText", FieldKind.Value);
        AddField(fields, "NewsItemAction", FieldKind.Value);
        AddField(fields, "AttachmentsNewsItem", FieldKind.Value);
        AddField(fields, "SpeakTo", FieldKind.Value);
        AddField(fields, "NewsPersonSender", FieldKind.Value);
    }

    private static void AddField(List<Field> fields, string name, FieldKind kind)
    {
        try
        {
            fields.Add(new Field { Key = name, Id = PropertyId(name), Kind = kind });
        }
        catch
        {
            // A property this build does not expose stays null, never guessed.
        }
    }

    private static List<KeyValuePair<uint, string>> EnumerateProperties(InteropReference reference, int cap)
    {
        var result = new List<KeyValuePair<uint, string>>();
        var properties = new Il2CppSystem.Collections.Generic.List<PropertyID>();
        reference.GetProperties(properties);
        for (var i = 0; i < properties.Count && result.Count < cap; i++)
        {
            var id = properties[i].id;
            var name = PropertyName(id);
            if (string.IsNullOrEmpty(name))
            {
                continue;
            }
            result.Add(new KeyValuePair<uint, string>(id, name));
        }
        return result;
    }

    private static void EnumerateFields(Job job, InteropReference row)
    {
        var seen = new Dictionary<string, int>(StringComparer.Ordinal);
        foreach (var property in EnumerateProperties(row, 256))
        {
            if (job.Fields.Count >= MaxProperties)
            {
                break;
            }
            var name = property.Value;
            if (seen.TryGetValue(name, out var count))
            {
                seen[name] = count + 1;
                name = name + "#" + (count + 1);
            }
            else
            {
                seen[name] = 1;
            }
            job.Fields.Add(new Field { Key = name, Id = property.Key, Kind = FieldKind.Value });
        }
    }

    /// <summary>
    /// A row of the streamed list, or null when the game has not materialised it yet (or
    /// it is not a reference). Never throws: a missing row is a fact, not a failure.
    /// </summary>
    private static Row RowAt(Job job, int index)
    {
        if (job.ListChannel == null || !job.ListChannel.Ready)
        {
            return null;
        }
        try
        {
            var rowValue = ResolveRow(job.ListChannel.Value, index);
            var reference = Raw(rowValue)?.TryCast<InteropReference>();
            if (reference == null)
            {
                return null;
            }
            var row = new Row { Index = index, Reference = reference };
            try { row.Identity = reference.GetPersistentIdentity(); } catch { row.Identity = null; }
            return row;
        }
        catch
        {
            return null;
        }
    }

    private static void OpenRow(Job job, Row row, List<Field> fields)
    {
        foreach (var field in fields)
        {
            if (!ReferenceOfPropertyAccepted(row.Reference, field.Id))
            {
                continue;
            }
            try
            {
                var channel = Open(row.Reference, field.Id, job.Human, job.Team);
                row.Channels.Add(channel);
                row.ByKey[field.Key] = channel;
            }
            catch
            {
                // Absent/unsupported property => null in the output, never a guess.
            }
        }
    }

    private static bool ReferenceOfPropertyAccepted(InteropReference reference, uint property)
    {
        try { return reference.AcceptsProperty(property); } catch { return true; }
    }

    /// <summary>
    /// Decides whether a batch is worth another frame. Fields that have delivered before
    /// get the full timeout (a slow frame is normal); fields that have never delivered get
    /// a short grace, so one dead property cannot stall every batch of a long page.
    /// </summary>
    private static bool WaitMore(Job job, Batch batch, long elapsed)
    {
        var warm = false;
        var cold = false;
        foreach (var row in batch.Rows)
        {
            foreach (var pair in row.ByKey)
            {
                var channel = pair.Value;
                if (channel == null || channel.Ready)
                {
                    continue;
                }
                var field = FindField(job, pair.Key);
                if (field != null && field.Delivered)
                {
                    warm = true;
                }
                else
                {
                    cold = true;
                }
            }
        }
        if (warm)
        {
            return elapsed < BatchTimeoutMs;
        }
        if (cold)
        {
            return elapsed < ColdGraceMs;
        }
        return false;
    }

    private static Field FindField(Job job, string key)
    {
        foreach (var field in job.Fields)
        {
            if (string.Equals(field.Key, key, StringComparison.Ordinal))
            {
                return field;
            }
        }
        return null;
    }

    private static void LearnDelivered(Job job, Batch batch)
    {
        foreach (var row in batch.Rows)
        {
            foreach (var pair in row.ByKey)
            {
                if (pair.Value != null && pair.Value.Ready)
                {
                    var field = FindField(job, pair.Key);
                    if (field != null)
                    {
                        field.Delivered = true;
                    }
                }
            }
        }
    }

    // --------------------------------------------------------------- sender

    private static void StartSenderBatch(Job job)
    {
        var identity = job.PendingSenders[0];
        job.PendingSenders.RemoveAt(0);
        job.SenderIdentity = identity;

        if (!job.SenderRefs.TryGetValue(identity, out var reference) || reference == null)
        {
            job.SenderCache[identity] = null;
            job.SenderIdentity = null;
            return;
        }

        var fields = SenderFields(reference);
        if (fields.Count == 0)
        {
            job.SenderCache[identity] = SenderResult(null, null);
            LogSender(identity, null, null, null, null);
            job.SenderIdentity = null;
            return;
        }

        var batch = new Batch { StartedAt = Environment.TickCount64, Cursor = 0, Fields = fields };
        var row = new Row { Index = -1, Reference = reference };
        OpenRow(job, row, fields);
        batch.Rows.Add(row);
        job.SenderBatch = batch;
        SafeUpdate();
        RefreshChannels();
    }

    private static bool PumpSenderBatch(Job job)
    {
        var batch = job.SenderBatch;
        if (!AllReady(batch))
        {
            RefreshChannels();
            if (!AllReady(batch) &&
                WaitMore(job, batch, Environment.TickCount64 - batch.StartedAt))
            {
                return false;
            }
        }

        string name = null, jobText = null, nameProperty = null, jobProperty = null;
        var row = batch.Rows[0];
        foreach (var field in batch.Fields) // name candidates first, then job candidates
        {
            if (!row.ByKey.TryGetValue(field.Key, out var channel) || channel == null || !channel.Ready)
            {
                continue;
            }
            var value = channel.Value;
            if (value == null || value.IsNull)
            {
                continue;
            }
            string text;
            try { text = value.AsString(); } catch { continue; }
            var type = value.DataType?.FullName ?? "";
            // A person's name/job is text: accept real strings and any non-boolean scalar
            // whose text contains a letter, so a rendered name value is not missed.
            if (type != "System.String" && (type == "System.Boolean" || !IsScalar(type)))
            {
                continue;
            }
            if (string.IsNullOrEmpty(text) || !HasLetter(text))
            {
                continue;
            }
            if (field.Kind == FieldKind.SenderName && name == null)
            {
                name = text;
                nameProperty = field.Key;
            }
            else if (field.Kind == FieldKind.SenderJob && jobText == null)
            {
                jobText = text;
                jobProperty = field.Key;
            }
        }

        CloseBatch(batch);
        job.SenderBatch = null;
        var identity = job.SenderIdentity;
        job.SenderIdentity = null;
        if (identity != null)
        {
            job.SenderCache[identity] = SenderResult(name, jobText);
            LogSender(identity, name, nameProperty, jobText, jobProperty);
        }
        return true;
    }

    private static Dictionary<string, object> SenderResult(string name, string job) =>
        new()
        {
            ["name"] = name,
            ["job"] = job,
        };

    /// <summary>
    /// Sender name/job discovery: the sender is a PersonReference property bag with no
    /// known field names, so its properties are enumerated and the best name-/job-looking
    /// candidates are opened (bounded), the first delivered string wins.
    /// </summary>
    private static List<Field> SenderFields(InteropReference sender)
    {
        var names = new List<Field>();
        var jobs = new List<Field>();
        foreach (var property in EnumerateProperties(sender, 256))
        {
            var lower = property.Value.ToLowerInvariant();
            var namePriority = NamePriority(lower);
            if (namePriority >= 0 && names.Count < MaxSenderNameFields)
            {
                names.Add(new Field { Key = property.Value, Id = property.Key, Kind = FieldKind.SenderName, Priority = namePriority });
            }
            var jobPriority = JobPriority(lower);
            if (jobPriority >= 0 && jobs.Count < MaxSenderJobFields)
            {
                jobs.Add(new Field { Key = property.Value, Id = property.Key, Kind = FieldKind.SenderJob, Priority = jobPriority });
            }
        }
        Order(names);
        Order(jobs);
        var fields = names;
        fields.AddRange(jobs);
        return fields;
    }

    private static void Order(List<Field> fields) =>
        fields.Sort((a, b) => a.Priority != b.Priority
            ? a.Priority.CompareTo(b.Priority)
            : string.CompareOrdinal(a.Key, b.Key));

    private static readonly string[] NotPersonNames =
    {
        "team", "club", "media", "source", "stadium", "city", "nation", "league",
        "competition", "shortlist", "group", "company", "urname",
    };

    private static int NamePriority(string lower)
    {
        if (lower == "name") return 0;
        if (lower == "personname") return 1;
        if (lower == "fullname" || lower == "displayname" || lower == "commonname" || lower == "knownname") return 2;
        if (lower.EndsWith("name", StringComparison.Ordinal) && !ContainsAny(lower, NotPersonNames)) return 3;
        return -1;
    }

    private static int JobPriority(string lower)
    {
        if (lower == "job") return 0;
        if (lower == "jobtitle" || lower == "jobname") return 1;
        if (lower == "jobstring" || lower == "currentjob" || lower == "personjob" || lower == "jobrole") return 2;
        if (lower.IndexOf("job", StringComparison.Ordinal) >= 0) return 3;
        return -1;
    }

    private static bool ContainsAny(string text, string[] parts)
    {
        foreach (var part in parts)
        {
            if (text.IndexOf(part, StringComparison.Ordinal) >= 0)
            {
                return true;
            }
        }
        return false;
    }

    private static bool HasLetter(string text)
    {
        foreach (var character in text)
        {
            if (char.IsLetter(character))
            {
                return true;
            }
        }
        return false;
    }

    private static void LogSender(string identity, string name, string nameProperty, string job, string jobProperty)
    {
        try
        {
            Plugin.Instance?.Log.LogInfo("[FmAgent] inbox sender " + identity + ": name" +
                (nameProperty == null ? "=none" : "='" + name + "' via " + nameProperty) +
                ", job" + (jobProperty == null ? "=none" : "='" + job + "' via " + jobProperty));
        }
        catch
        {
            // Logging is best effort.
        }
    }

    // -------------------------------------------------------------- collect

    private static void CollectRow(Job job, Row row)
    {
        var data = new Dictionary<string, object>
        {
            ["title"] = FirstText(row, "ManagerTaskTitle", "DynamicTitle", "NewsTitleString"),
            ["body"] = FirstText(row, "NewsFirstBubbleSpeechString", "NewsBodyString"),
            ["read"] = BoolAt(row, "NewsItemHasBeenRead"),
            ["important"] = BoolAt(row, "NewsItemIsImportant"),
            ["priority"] = BoolAt(row, "NewsItemIsPriority"),
            ["can_respond"] = BoolAt(row, "CanRespond"),
            ["responded"] = BoolAt(row, "NewsHasResponded"),
            ["time"] = TextAt(row, "NewsItemTimeSent"),
            ["age"] = TextAt(row, "NewsItemAgeString"),
            ["deadline"] = TextAt(row, "ManagerTaskDeadlineDateText"),
            ["action"] = IntAt(row, "NewsItemAction"),
            ["has_attachments"] = AttachmentsAt(row),
            ["speak_to"] = IdentityAt(row, "SpeakTo"),
        };

        var senderChannel = ChannelAt(row, "NewsPersonSender");
        var sender = ReferenceOf(senderChannel);
        if (sender != null)
        {
            var identity = null as string;
            try { identity = sender.GetPersistentIdentity(); } catch { }
            if (!string.IsNullOrEmpty(identity))
            {
                row.SenderIdentity = identity;
                if (!job.SenderQueued.Contains(identity))
                {
                    job.SenderQueued.Add(identity);
                    job.SenderRefs[identity] = sender;
                    if (senderChannel != null)
                    {
                        try { job.SenderValues[identity] = TypedValue.CreateCopyFrom(senderChannel.Value); } catch { }
                    }
                    job.PendingSenders.Add(identity);
                }
            }
        }

        row.Data = data;
        job.Rows.Add(row);
    }

    private static Channel ChannelAt(Row row, string key) =>
        row.ByKey.TryGetValue(key, out var channel) ? channel : null;

    private static string TextAt(Row row, string key)
    {
        var channel = ChannelAt(row, key);
        if (channel == null || !channel.Ready || channel.Value == null || channel.Value.IsNull)
        {
            return null;
        }
        try { return channel.Value.AsString(); } catch { return null; }
    }

    private static string FirstText(Row row, params string[] keys)
    {
        foreach (var key in keys)
        {
            var text = TextAt(row, key);
            if (!string.IsNullOrEmpty(text))
            {
                return text;
            }
        }
        return null;
    }

    private static bool? BoolAt(Row row, string key)
    {
        var channel = ChannelAt(row, key);
        if (channel == null || !channel.Ready || channel.Value == null || channel.Value.IsNull)
        {
            return null;
        }
        try
        {
            return bool.TryParse(channel.Value.AsString(), out var value) ? value : (bool?)null;
        }
        catch
        {
            return null;
        }
    }

    private static int? IntAt(Row row, string key)
    {
        var channel = ChannelAt(row, key);
        if (channel == null || !channel.Ready || channel.Value == null || channel.Value.IsNull)
        {
            return null;
        }
        return ParseInt(channel.Value);
    }

    private static string IdentityAt(Row row, string key)
    {
        var channel = ChannelAt(row, key);
        if (channel == null || !channel.Ready || channel.Value == null || channel.Value.IsNull)
        {
            return null;
        }
        try
        {
            return ReferenceOf(channel)?.GetPersistentIdentity();
        }
        catch
        {
            return null;
        }
    }

    private static bool? AttachmentsAt(Row row)
    {
        var channel = ChannelAt(row, "AttachmentsNewsItem");
        if (channel == null || !channel.Ready)
        {
            return null;
        }
        var value = channel.Value;
        if (value == null || value.IsNull)
        {
            return false;
        }
        try
        {
            var raw = Raw(value);
            var list = raw?.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
            if (list != null)
            {
                return list.Count > 0;
            }
            var record = raw?.TryCast<SI.Core.Record>();
            if (record != null)
            {
                return record.Count > 0;
            }
        }
        catch
        {
            // Fall through: a non-container value still means "present".
        }
        return true;
    }

    // -------------------------------------------------------------- results

    private static Dictionary<string, object> BuildMessage(Job job, Row row)
    {
        var message = new Dictionary<string, object>
        {
            ["index"] = row.Index,
            ["id"] = row.Identity,
        };
        if (row.Data != null)
        {
            foreach (var pair in row.Data)
            {
                message[pair.Key] = pair.Value;
            }
        }

        object sender = null;
        if (!string.IsNullOrEmpty(row.SenderIdentity))
        {
            job.SenderCache.TryGetValue(row.SenderIdentity, out var info);
            sender = new Dictionary<string, object>
            {
                ["identity"] = row.SenderIdentity,
                ["name"] = InfoValue(info, "name"),
                ["job"] = InfoValue(info, "job"),
            };
        }
        message["sender"] = sender;
        return message;
    }

    private static object InfoValue(Dictionary<string, object> info, string key) =>
        info != null && info.TryGetValue(key, out var value) ? value : null;

    private static void FinishSuccess(Job job, bool forcedPartial)
    {
        SafeUpdate();
        RefreshChannels();

        object result;
        if (job.Mode == Mode.List)
        {
            EnsureUnread(job);
            var count = CurrentTotal(job);
            var returned = job.Rows.Count;
            var expected = Math.Min(count, MaxMessages);
            var partial = forcedPartial || job.ForcedPartial || returned < expected;
            var messages = new List<object>(job.Rows.Count);
            foreach (var row in job.Rows)
            {
                messages.Add(BuildMessage(job, row));
            }
            result = new Dictionary<string, object>
            {
                ["count"] = count,
                ["returned"] = returned,
                ["unread"] = job.Unread,
                ["partial"] = partial,
                ["messages"] = messages,
            };
        }
        else
        {
            var partial = forcedPartial || job.ForcedPartial || job.NextIndex < job.Fields.Count;
            result = new Dictionary<string, object>
            {
                ["count"] = job.Properties.Count,
                ["partial"] = partial,
                ["properties"] = job.Properties,
            };
        }

        CloseAll();
        foreach (var value in job.SenderValues.Values)
        {
            try { value?.Dispose(); } catch { }
        }
        job.SenderValues.Clear();
        _job = null;
        job.Completion.TrySetResult(result);
    }

    private static void FinishError(Job job, Exception error)
    {
        CloseAll();
        foreach (var value in job.SenderValues.Values)
        {
            try { value?.Dispose(); } catch { }
        }
        job.SenderValues.Clear();
        _job = null;
        job.Completion.TrySetException(error);
    }

    // ------------------------------------------------------------- channels

    private static Channel Open(InteropReference reference, uint property, InteropReference human, InteropReference team)
    {
        var bindings = BindingsInstance();
        var contexts = Contexts(reference, property);
        var values = new List<KeyValuePair<string, TypedValue>>();
        foreach (var context in contexts)
        {
            var name = context.ToString().Split(':')[0];
            var value = ContextValue(name, human, team);
            if (value == null)
            {
                throw new ArgumentException("missing required context '" + name + "' for " + PropertyName(property));
            }
            values.Add(new KeyValuePair<string, TypedValue>(name, value));
        }

        var rootPath = MakeSpan("FmAgentInbox" + SessionId + "r" + (++_nextRoot).ToString("x16"));
        var root = bindings.Create(ref rootPath, Bindings.NodeFlags.None);
        try
        {
            bindings.Set(ref root, MakeObjectTypedValue(reference), Bindings.SetFlags.Default);
            foreach (var pair in values)
            {
                var contextPath = MakeSpan(pair.Key);
                bindings.Set(ref root, ref contextPath, pair.Value, Bindings.NodeFlags.None, Bindings.SetFlags.Default);
            }

            var propertyName = PropertyName(property);
            var relative = MakeSpan(propertyName);
            var key = bindings.Create(ref root, ref relative, Bindings.NodeFlags.None);
            var channel = new Channel { Key = key, Root = root, Name = propertyName };
            Channels[key.m_key] = channel;
            try
            {
                bindings.Bind(ref key, bindings.TryCast<Il2CppSystem.Object>(), Callback());
            }
            catch
            {
                Channels.Remove(key.m_key);
                throw;
            }
            return channel;
        }
        catch
        {
            try { bindings.Remove(ref root); } catch { }
            throw;
        }
    }

    private static TypedValue ContextValue(string name, InteropReference human, InteropReference team)
    {
        switch ((name ?? string.Empty).ToLowerInvariant())
        {
            case "human":
                return human == null ? null : MakeObjectTypedValue(human);
            case "team":
                return team == null ? null : MakeObjectTypedValue(team);
            case "stringtype":
                return TypedValue.Create(string.Empty);
            case "portalmessagestab":
                return TypedValue.Create(0);
            default:
                return null;
        }
    }

    /// <summary>
    /// Resolves the concrete interop class of a value. <c>GetType()</c> is the CLR proxy
    /// requested by <c>TryCast</c> (usually <c>InteropReference</c>), while the static
    /// metadata methods live on the real type (<c>FM.UI.NewsItemReference</c>).
    /// </summary>
    private static Type RuntimeTypeOf(InteropReference reference)
    {
        try
        {
            var fullName = reference.GetIl2CppType().FullName;
            var type = RuntimeTypes.FindType(fullName);
            if (type != null)
            {
                return type;
            }
        }
        catch
        {
            // fall through to the proxy type
        }
        try
        {
            return reference.GetType();
        }
        catch
        {
            return typeof(InteropReference);
        }
    }

    private static Il2CppSystem.Collections.Generic.List<ContextID> Contexts(InteropReference reference, uint property)
    {
        var contexts = new Il2CppSystem.Collections.Generic.List<ContextID>();
        MethodInfo method = null;
        try
        {
            var referenceType = RuntimeTypeOf(reference);
            foreach (var candidate in referenceType.GetMethods(BindingFlags.Public | BindingFlags.Static))
            {
                if (candidate.Name == "GetContextsInternal" && candidate.GetParameters().Length == 2)
                {
                    method = candidate;
                    break;
                }
            }
        }
        catch
        {
            method = null;
        }

        if (method != null)
        {
            try
            {
                method.Invoke(null, new object[] { property, contexts });
                return contexts;
            }
            catch
            {
                // Fall through to the instance virtual method.
            }
        }

        try
        {
            reference.GetContexts(property, contexts);
        }
        catch
        {
            // No metadata: assume no required contexts.
        }
        return contexts;
    }

    private static void SafeUpdate()
    {
        try { BindingsInstance().Update(); } catch { }
    }

    private static void RefreshChannels()
    {
        var bindings = BindingsInstance();
        foreach (var channel in Channels.Values)
        {
            if (channel.Ready)
            {
                continue;
            }
            try
            {
                var key = channel.Key;
                var node = bindings.GetNode(ref key);
                var value = node?.Value;
                if (value != null && !value.IsNull)
                {
                    channel.Value = TypedValue.CreateCopyFrom(value);
                    channel.Ready = true;
                }
            }
            catch
            {
                // Not delivered yet.
            }
        }
    }

    private static bool AllReady(Batch batch)
    {
        foreach (var row in batch.Rows)
        {
            foreach (var channel in row.Channels)
            {
                if (!channel.Ready)
                {
                    return false;
                }
            }
        }
        return true;
    }

    private static void CloseBatch(Batch batch)
    {
        foreach (var row in batch.Rows)
        {
            foreach (var channel in row.Channels)
            {
                CloseChannel(channel);
            }
            row.Channels.Clear();
            row.ByKey.Clear();
        }
    }

    private static void CloseChannel(Channel channel)
    {
        if (channel == null)
        {
            return;
        }
        Channels.Remove(channel.Key.m_key);

        // Upstream defers Unbind/Remove for a channel that never received a value: replaying
        // a native teardown on an unopened handle is the documented use-after-free path.
        if (channel.Ready)
        {
            try
            {
                var bindings = BindingsInstance();
                bindings.Unbind(ref channel.Key, Callback());
                bindings.Remove(ref channel.Root);
            }
            catch
            {
                // Leaking a binding node is safer than touching a half-open one.
            }
        }

        try { channel.Value?.Dispose(); } catch { }
        channel.Value = null;
        foreach (var retired in channel.Retired)
        {
            try { retired?.Dispose(); } catch { }
        }
        channel.Retired.Clear();
    }

    private static void CloseAll()
    {
        foreach (var channel in new List<Channel>(Channels.Values))
        {
            CloseChannel(channel);
        }
        Channels.Clear();
    }

    // -------------------------------------------------------------- scalars

    private static int? ParseInt(TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            if (!long.TryParse(value.AsString(), NumberStyles.Integer, CultureInfo.InvariantCulture, out var parsed))
            {
                return null;
            }
            if (parsed < int.MinValue || parsed > int.MaxValue)
            {
                return null;
            }
            return (int)parsed;
        }
        catch
        {
            return null;
        }
    }

    private static int CountOf(TypedValue value)
    {
        var raw = Raw(value);
        if (raw == null)
        {
            throw new InvalidOperationException("the complete inbox is not a container");
        }
        var list = raw.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
        if (list != null)
        {
            return list.Count;
        }
        var record = raw.TryCast<SI.Core.Record>();
        if (record != null)
        {
            return record.Count;
        }
        throw new InvalidOperationException("the complete inbox has unexpected type " + TypeName(raw));
    }

    private static TypedValue ResolveRow(TypedValue value, int index)
    {
        var raw = Raw(value);
        if (raw == null)
        {
            throw new InvalidOperationException("the complete inbox is empty");
        }
        var record = raw.TryCast<SI.Core.Record>();
        if (record != null && record.TryGetValue((uint)index, out var item))
        {
            return item;
        }
        var list = raw.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
        if (list != null && index >= 0 && index < list.Count)
        {
            return list[index];
        }
        throw new InvalidOperationException("inbox row " + index + " is not present");
    }

    // ----------------------------------------------------------- value text

    private static string DescribeValue(TypedValue value, int depth = 2)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            var type = value.DataType?.FullName ?? "unknown";
            if (IsScalar(type))
            {
                return Clip(value.AsString());
            }
            var raw = Raw(value);
            if (raw == null)
            {
                return Clip(value.AsString());
            }
            var reference = raw.TryCast<InteropReference>();
            if (reference != null)
            {
                var identity = null as string;
                try { identity = reference.GetPersistentIdentity(); } catch { }
                return Clip(TypeName(reference) + (identity == null ? "" : "@" + identity));
            }
            if (depth <= 0)
            {
                return Clip("<" + type + ">");
            }
            var record = raw.TryCast<SI.Core.Record>();
            if (record != null)
            {
                var text = new StringBuilder("{");
                var keys = record.Keys.GetEnumerator();
                var count = 0;
                while (keys.MoveNext() && count < 16)
                {
                    var key = keys.Current;
                    if (count > 0) text.Append(',');
                    text.Append("0x").Append(key.ToString("x8")).Append('=').Append(DescribeValue(record[key], depth - 1));
                    count++;
                }
                if (record.Count > count) text.Append(",...");
                text.Append('}');
                return Clip(text.ToString());
            }
            var list = raw.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
            if (list != null)
            {
                var text = new StringBuilder("[");
                for (var i = 0; i < list.Count && i < 16; i++)
                {
                    if (i > 0) text.Append(',');
                    text.Append(DescribeValue(list[i], depth - 1));
                }
                if (list.Count > 16) text.Append(",...");
                text.Append(']');
                return Clip(text.ToString());
            }
            return Clip(value.AsString());
        }
        catch
        {
            return null;
        }
    }

    private static bool IsScalar(string type)
    {
        return type == "SI.Core.DynamicNumber" || type == "FM.GamePlugin.GameDate" ||
               type == "System.String" || type == "System.Boolean" ||
               type.StartsWith("System.Int", StringComparison.Ordinal) ||
               type.StartsWith("System.UInt", StringComparison.Ordinal) ||
               type == "System.Single" || type == "System.Double" ||
               type == "System.Byte" || type == "System.SByte" || type == "System.Char";
    }

    private static string Clip(string text)
    {
        if (text == null || text.Length <= MaxTextChars)
        {
            return text;
        }
        return text.Substring(0, MaxTextChars) + "…";
    }

    private static string TypeName(Il2CppSystem.Object value)
    {
        try { return value.GetIl2CppType().FullName; } catch { return "?"; }
    }

    // ------------------------------------------------------------ plumbing

    public static Il2CppSystem.ReadOnlySpan<char> MakeSpan(string text)
    {
        text ??= string.Empty;
        var array = new Il2CppInterop.Runtime.InteropTypes.Arrays.Il2CppStructArray<char>(text.Length);
        for (var i = 0; i < text.Length; i++)
        {
            array[i] = text[i];
        }
        return new Il2CppSystem.ReadOnlySpan<char>(array);
    }

    private static TypedValue MakeObjectTypedValue(object value)
    {
        var baseValue = (Il2CppObjectBase)value;
        try
        {
            return TypedValue.Create<Il2CppSystem.Object>(baseValue.TryCast<Il2CppSystem.Object>());
        }
        catch
        {
            var referenceValue = TypedValue.GetReferenceTypedValue();
            referenceValue.SetValue(baseValue.TryCast<Il2CppSystem.Object>());
            return referenceValue;
        }
    }

    // Values whose managed box is not a reference (numbers/dates) must not be cast.
    private static Il2CppSystem.Object Raw(TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        var type = value.DataType?.FullName;
        if (type == "SI.Core.DynamicNumber" || type == "FM.GamePlugin.GameDate")
        {
            return null;
        }
        return value.Get();
    }

    private static InteropReference ReferenceOf(Channel channel)
    {
        if (channel == null || !channel.Ready || channel.Value == null || channel.Value.IsNull)
        {
            return null;
        }
        try
        {
            return Raw(channel.Value)?.TryCast<InteropReference>();
        }
        catch
        {
            return null;
        }
    }

    // ---------------------------------------------------- property registry

    private static void EnsurePropertyMaps()
    {
        if (PropertyIdsByName.Count > 0)
        {
            return;
        }
        // Mirrors upstream InternalCommands.EnsurePropertyMaps: the game's own name<->id
        // registry, never a hardcoded id.
        var registry = PropertyIdentifierSet.Instance;
        foreach (var pair in registry.m_idToInfo)
        {
            var name = pair.Value?.Name;
            if (string.IsNullOrEmpty(name))
            {
                continue;
            }
            PropertyIdsByName.TryAdd(name, pair.Key);
            PropertyNamesById.TryAdd(pair.Key, name);
        }
    }

    private static uint PropertyId(string name)
    {
        EnsurePropertyMaps();
        if (!PropertyIdsByName.TryGetValue(name, out var id))
        {
            throw new ArgumentException("unknown game property: " + name);
        }
        return id;
    }

    private static string PropertyName(uint id)
    {
        EnsurePropertyMaps();
        if (PropertyNamesById.TryGetValue(id, out var name) && !string.IsNullOrEmpty(name))
        {
            return name.Split(':')[0];
        }
        try
        {
            return new PropertyID(id).ToString().Split(':')[0];
        }
        catch
        {
            return "0x" + id.ToString("x8");
        }
    }
}
