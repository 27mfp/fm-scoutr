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
/// Nothing here writes a property, sends a native event or drives UI input. A request is
/// handed to the main thread, split into frames (a property value arrives through a native
/// callback on a later tick) and completed through a <see cref="Task"/>; the socket thread
/// keeps waiting while the game keeps running.
/// </summary>
internal static class Inbox
{
    private const int MaxMessages = 200;
    private const int MaxProperties = 100;
    private const int RowsPerBatch = 8;      // 6 fields per row => 48 channels in flight
    private const int PropertiesPerBatch = 16;
    private const int BatchTimeoutMs = 2000;
    private const int TeamTimeoutMs = 1200;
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
    }

    private sealed class Row
    {
        public int Index;
        public InteropReference Reference;
        public string Identity;
        public readonly List<Channel> Channels = new();
        public readonly Dictionary<string, Channel> ByKey = new(StringComparer.Ordinal);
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

        public readonly List<Field> Fields = new();
        public readonly List<object> Messages = new();
        public readonly List<object> Properties = new();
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
                    FinishSuccess(job);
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

    private static bool Advance(Job job)
    {
        var limit = Math.Min(job.Total, MaxMessages);
        if (job.Mode == Mode.Fields)
        {
            return AdvanceFields(job);
        }

        if (job.NextIndex >= limit)
        {
            return true;
        }

        if (job.Batch == null)
        {
            job.Batch = BuildBatch(job, Math.Min(RowsPerBatch, limit - job.NextIndex));
            if (job.Batch.Rows.Count == 0)
            {
                job.NextIndex = limit;
                return true;
            }
            SafeUpdate();
            RefreshChannels();
        }

        if (!AllReady(job.Batch))
        {
            RefreshChannels();
            if (!AllReady(job.Batch))
            {
                if (Environment.TickCount64 - job.Batch.StartedAt < BatchTimeoutMs)
                {
                    return false;
                }
                // Slow/unavailable fields degrade to null; never a fabricated value.
            }
        }

        foreach (var row in job.Batch.Rows)
        {
            job.Messages.Add(BuildMessage(row));
        }
        job.NextIndex = job.Batch.Cursor;
        CloseBatch(job.Batch);
        job.Batch = null;

        if (job.NextIndex >= limit)
        {
            return true;
        }
        return false; // next batch on the next frame keeps per-frame work bounded
    }

    private static bool AdvanceFields(Job job)
    {
        if (job.Total == 0)
        {
            return true;
        }

        if (job.Fields.Count == 0)
        {
            var row = RowAt(job, 0);
            if (row == null)
            {
                throw new InvalidOperationException("the inbox returned no first message");
            }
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
                throw new InvalidOperationException("the inbox returned no first message");
            }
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
            if (!AllReady(job.Batch))
            {
                if (Environment.TickCount64 - job.Batch.StartedAt < BatchTimeoutMs)
                {
                    return false;
                }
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
        job.NextIndex = job.Batch.Cursor + job.Batch.Fields.Count;
        CloseBatch(job.Batch);
        job.Batch = null;

        return job.NextIndex >= job.Fields.Count;
    }

    private static Batch BuildBatch(Job job, int requested)
    {
        var batch = new Batch { StartedAt = Environment.TickCount64, Cursor = job.NextIndex };
        var fields = ListFields();
        for (var i = 0; i < requested; i++)
        {
            var row = RowAt(job, job.NextIndex);
            if (row == null)
            {
                break;
            }
            OpenRow(job, row, fields);
            batch.Rows.Add(row);
            job.NextIndex++;
            batch.Cursor = job.NextIndex;
        }
        return batch;
    }

    private static List<Field> ListFields()
    {
        var fields = new List<Field>();
        AddField(fields, "title", "NewsTitleString");
        AddField(fields, "body", "NewsBodyString");
        AddField(fields, "read", "NewsItemHasBeenRead");
        AddField(fields, "important", "NewsItemIsImportant");
        AddField(fields, "can_respond", "CanRespond");
        AddField(fields, "responded", "NewsHasResponded");
        return fields;
    }

    private static void AddField(List<Field> fields, string key, string name)
    {
        try
        {
            fields.Add(new Field { Key = key, Id = PropertyId(name) });
        }
        catch
        {
            // A property this build does not expose stays null, never guessed.
        }
    }

    private static void EnumerateFields(Job job, InteropReference row)
    {
        var properties = new Il2CppSystem.Collections.Generic.List<PropertyID>();
        row.GetProperties(properties);
        var seen = new Dictionary<string, int>(StringComparer.Ordinal);
        for (var i = 0; i < properties.Count && job.Fields.Count < MaxProperties; i++)
        {
            var id = properties[i].id;
            var name = PropertyName(id);
            if (string.IsNullOrEmpty(name))
            {
                continue;
            }
            if (seen.TryGetValue(name, out var count))
            {
                seen[name] = count + 1;
                name = name + "#" + (count + 1);
            }
            else
            {
                seen[name] = 1;
            }
            job.Fields.Add(new Field { Key = name, Id = id });
        }
    }

    private static Row RowAt(Job job, int index)
    {
        if (job.ListChannel == null || !job.ListChannel.Ready)
        {
            throw new InvalidOperationException("the complete inbox is not ready");
        }
        var rowValue = ResolveRow(job.ListChannel.Value, index);
        var raw = Raw(rowValue);
        var reference = raw?.TryCast<InteropReference>();
        if (reference == null)
        {
            throw new InvalidOperationException("inbox row " + index + " is not an interoperability reference");
        }
        var row = new Row { Index = index, Reference = reference };
        try { row.Identity = reference.GetPersistentIdentity(); } catch { row.Identity = null; }
        return row;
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

    // -------------------------------------------------------------- results

    private static Dictionary<string, object> BuildMessage(Row row)
    {
        var message = new Dictionary<string, object>
        {
            ["index"] = row.Index,
            ["id"] = row.Identity,
            ["title"] = TextOf(row, "title"),
            ["body"] = TextOf(row, "body"),
            ["read"] = BoolOf(row, "read"),
            ["important"] = BoolOf(row, "important"),
            ["can_respond"] = BoolOf(row, "can_respond"),
            ["responded"] = BoolOf(row, "responded"),
        };
        return message;
    }

    private static string TextOf(Row row, string key)
    {
        if (!row.ByKey.TryGetValue(key, out var channel) || channel?.Value == null || channel.Value.IsNull)
        {
            return null;
        }
        try { return channel.Value.AsString(); } catch { return null; }
    }

    private static bool? BoolOf(Row row, string key)
    {
        if (!row.ByKey.TryGetValue(key, out var channel) || channel?.Value == null || channel.Value.IsNull)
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

    private static void FinishSuccess(Job job)
    {
        object result;
        if (job.Mode == Mode.List)
        {
            SafeUpdate();
            RefreshChannels();
            EnsureUnread(job);
            result = new Dictionary<string, object>
            {
                ["count"] = job.Total,
                ["unread"] = job.Unread,
                ["messages"] = job.Messages,
            };
        }
        else
        {
            result = new Dictionary<string, object>
            {
                ["count"] = job.Properties.Count,
                ["properties"] = job.Properties,
            };
        }

        CloseAll();
        _job = null;
        job.Completion.TrySetResult(result);
    }

    private static void FinishError(Job job, Exception error)
    {
        CloseAll();
        _job = null;
        job.Completion.TrySetException(error);
    }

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
        return Raw(channel?.Value)?.TryCast<InteropReference>();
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
