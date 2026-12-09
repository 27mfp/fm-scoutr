// A partial of the Inbox class, whose inbox reader is ported from MadDogFG/fm27-assistant-mcp (MIT); see THIRD_PARTY_NOTICES.md.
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

internal static partial class Inbox
{
    // ------------------------------------------------------------- channels

    private static Channel OpenChannel(Job job, InteropReference reference, Field field, InteropReference human, InteropReference team) =>
        OpenChannel(job, reference == null ? null : reference.TryCast<Il2CppSystem.Object>(), field, human, team);

    /// <summary>
    /// Opens a property channel on any binding source. The root is a typed value holding the
    /// source object itself (never a path under the parent channel: that shape froze the game).
    /// </summary>
    private static Channel OpenChannel(Job job, Il2CppSystem.Object source, Field field, InteropReference human, InteropReference team)
    {
        if (job.Owned.Count >= MaxOpenChannels)
        {
            throw new InvalidOperationException("inbox channel budget exceeded");
        }

        var bindings = BindingsInstance();
        var contexts = RequiredContexts(source, field.Id);
        var values = new List<KeyValuePair<string, TypedValue>>(contexts.Length);
        foreach (var name in contexts)
        {
            var value = ContextValue(job, name, human, team);
            if (value == null)
            {
                throw new ArgumentException("missing required context '" + name + "' for " + field.Key);
            }
            values.Add(new KeyValuePair<string, TypedValue>(name, value));
        }

        var rootPath = MakeSpan("FmAgentInbox" + SessionId + "r" + (++_nextRoot).ToString("x16"));
        var root = bindings.Create(ref rootPath, Bindings.NodeFlags.None);
        try
        {
            bindings.Set(ref root, MakeObjectTypedValue(source), Bindings.SetFlags.Default);
            foreach (var pair in values)
            {
                var contextPath = MakeSpan(pair.Key);
                bindings.Set(ref root, ref contextPath, pair.Value, Bindings.NodeFlags.None, Bindings.SetFlags.Default);
            }

            var relative = MakeSpan(PropertyName(field.Id));
            var key = bindings.Create(ref root, ref relative, Bindings.NodeFlags.None);
            var channel = new Channel { Key = key, Root = root, Name = field.Key, Field = field };
            Channels[key.m_key] = channel;
            job.Owned.Add(channel);
            try
            {
                // Bind only registers our callback. The game's own update loop delivers the
                // value; Bindings.Update() is deliberately never called here.
                bindings.Bind(ref key, bindings.TryCast<Il2CppSystem.Object>(), Callback());
            }
            catch
            {
                Channels.Remove(key.m_key);
                job.Owned.Remove(channel);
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

    private static Channel TryOpenChannel(Job job, InteropReference reference, Field field, InteropReference human, InteropReference team) =>
        TryOpenChannel(job, reference == null ? null : reference.TryCast<Il2CppSystem.Object>(), field, human, team);

    private static Channel TryOpenChannel(Job job, Il2CppSystem.Object source, Field field, InteropReference human, InteropReference team)
    {
        try
        {
            return OpenChannel(job, source, field, human, team);
        }
        catch
        {
            return null; // absent/unsupported property => null, never a guess
        }
    }

    private static bool Accepts(InteropReference reference, uint property)
    {
        try { return reference.AcceptsProperty(property); } catch { return true; }
    }

    private static TypedValue LiveListValue(Job job)
    {
        try
        {
            if (job.ListChannel == null)
            {
                return null;
            }
            var bindings = BindingsInstance();
            var key = job.ListChannel.Key;
            var node = bindings.GetNode(ref key);
            return node?.Value;
        }
        catch
        {
            return null;
        }
    }

    private static int CurrentTotal(Job job) => ObservedListCount(job) ?? job.Total;

    private static int? ObservedListCount(Job job)
    {
        var live = LiveListValue(job);
        if (live != null && !live.IsNull)
        {
            try { return CountOf(live); } catch { }
        }
        try
        {
            if (job.ListChannel != null && job.ListChannel.Ready &&
                job.ListChannel.Value != null && !job.ListChannel.Value.IsNull)
            {
                return CountOf(job.ListChannel.Value);
            }
        }
        catch { }
        return null;
    }

    private static Row RowAt(Job job, int index)
    {
        if (job.ListChannel == null || !job.ListChannel.Ready)
        {
            return null;
        }

        var live = LiveListValue(job);
        var reference = ReferenceAtIndex(live, index) ?? ReferenceAtIndex(job.ListChannel.Value, index);
        if (reference == null)
        {
            NoteUnresolvableRow(job, index, live);
            return null;
        }

        var row = new Row { Index = index, Reference = reference };
        try { row.Identity = reference.GetPersistentIdentity(); } catch { row.Identity = null; }
        return row;
    }

    private static InteropReference ReferenceAtIndex(TypedValue container, int index)
    {
        if (container == null || container.IsNull)
        {
            return null;
        }
        try
        {
            var entry = ResolveRow(container, index);
            return Raw(entry)?.TryCast<InteropReference>();
        }
        catch
        {
            return null;
        }
    }

    private static void NoteUnresolvableRow(Job job, int index, TypedValue live)
    {
        if (job.LoggedRowShape)
        {
            return;
        }
        job.LoggedRowShape = true;
        try
        {
            var containerType = "unavailable";
            var entryType = "absent";
            string entryText = null;
            if (live != null && !live.IsNull)
            {
                try { containerType = Raw(live)?.GetIl2CppType().FullName ?? "?"; } catch { }
                try
                {
                    var entry = ResolveRow(live, index);
                    if (entry != null)
                    {
                        entryType = entry.IsNull ? "null" : entry.DataType?.FullName ?? "?";
                        try { entryText = Clip(entry.AsString()); } catch { }
                    }
                }
                catch { }
            }
            Plugin.Instance?.Log.LogWarning("[FmAgent] inbox row " + index +
                " is not resolvable yet: container=" + containerType + ", entry=" + entryType +
                (string.IsNullOrEmpty(entryText) ? "" : ", text='" + entryText + "'"));
        }
        catch { }
    }

    // ------------------------------------------------------------- contexts

    private static string[] RequiredContexts(InteropReference reference, uint property) =>
        RequiredContexts(reference == null ? null : reference.TryCast<Il2CppSystem.Object>(), property);

    /// <summary>
    /// The contexts a property declares, read from the source's static interop metadata
    /// (<c>GetContextsInternal</c>), which works for data references that are not
    /// <c>InteropReference</c>. Only a real <c>InteropReference</c> falls back to its instance
    /// <c>GetContexts</c>.
    /// </summary>
    private static string[] RequiredContexts(Il2CppSystem.Object source, uint property)
    {
        var type = RuntimeTypeOf(source);
        var cacheKey = (type.FullName ?? "?") + "|" + property.ToString(CultureInfo.InvariantCulture);
        if (ContextCache.TryGetValue(cacheKey, out var cached))
        {
            return cached;
        }

        var contexts = new Il2CppSystem.Collections.Generic.List<ContextID>();
        MethodInfo method = null;
        try
        {
            foreach (var candidate in type.GetMethods(BindingFlags.Public | BindingFlags.Static))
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

        var interop = source == null ? null : source.TryCast<InteropReference>();
        if (method != null)
        {
            var invoked = false;
            try
            {
                method.Invoke(null, new object[] { property, contexts });
                invoked = true;
            }
            catch
            {
                invoked = false;
            }
            if (!invoked)
            {
                try { interop?.GetContexts(property, contexts); } catch { }
            }
        }
        else
        {
            try { interop?.GetContexts(property, contexts); } catch { }
        }

        var names = new string[contexts.Count];
        for (var i = 0; i < contexts.Count; i++)
        {
            names[i] = contexts[i].ToString().Split(':')[0];
        }
        if (ContextCache.Count < 512)
        {
            ContextCache[cacheKey] = names;
        }
        return names;
    }

    private static TypedValue ContextValue(Job job, string name, InteropReference human, InteropReference team)
    {
        switch ((name ?? string.Empty).ToLowerInvariant())
        {
            case "human":
                return human == null ? null : MakeObjectTypedValue(human);
            case "team":
                if (team != null) return MakeObjectTypedValue(team);
                // The key is required; its native value may be null when the
                // manager has no job. Do not invent a team or omit the key.
                if (job.TeamReportedAbsent) return TypedValue.Null;
                if (job.Step == Step.List)
                {
                    // The Rust inbox reader retries this timeout rather than
                    // advancing as if a manager's messages had been checked.
                    throw new TimeoutException("the complete inbox was not delivered by the game: no Team value");
                }
                return null;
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
    /// metadata methods live on the real type (<c>FM.UI.NewsItemReference</c> or a plain
    /// data-reference type such as <c>FM.UI.SpeakToActionsReference</c>).
    /// </summary>
    private static Type RuntimeTypeOf(InteropReference reference) =>
        RuntimeTypeOf(reference == null ? null : reference.TryCast<Il2CppSystem.Object>());

    private static Type RuntimeTypeOf(Il2CppSystem.Object source)
    {
        try
        {
            var fullName = source.GetIl2CppType().FullName;
            var type = RuntimeTypes.FindType(fullName);
            if (type != null)
            {
                return type;
            }
        }
        catch { }
        try { return source.GetType(); } catch { return typeof(Il2CppSystem.Object); }
    }

    // ------------------------------------------------------------- callbacks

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

    internal static Bindings BindingsInstance() => GetBindings();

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
            // the old list value must not dangle if the game pushes an update mid-read.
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
}
