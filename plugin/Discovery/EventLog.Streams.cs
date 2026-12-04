// The UI-event and binding-write streams follow the approach of FootballManagerMCP's
// InteropRecorder (MIT); see THIRD_PARTY_NOTICES.md.
using System;
using System.Collections.Generic;
using System.Reflection;
using System.Text.Json.Nodes;
using HarmonyLib;
using SI.Bindable;
using SI.Core;

namespace FmAgent;

/// <summary>
/// The streams a press can travel by besides the interop dispatcher (issue #50): what to look for
/// when a tab, a menu entry or a dropdown is to be found by what it sends rather than by its words.
///
/// <list type="bullet">
/// <item><b>The plugin layer</b> of the dispatcher, <c>GamePlugin.SendEvent</c>: the subsystem's
/// method is thin enough to be inlined into some callers, so an event can skip the hook above it.
/// Always on with the dispatcher; an event both layers see in one frame is recorded once.</item>
/// <item><b>ui</b>: <c>EventSubsystem.SendEvent(EventBase)</c> and
/// <c>EventDispatcher.SendEvent(EventBase)</c>, the screens' own events (tab and menu presses
/// among them). Pointer, hover and layout chatter is dropped by type name.</item>
/// <item><b>writes</b>: <c>GameInteropSubsystem.UpdateChannelData(Bindings.Key, TypedValue)</c>,
/// <c>GamePlugin.UpdateChannelData(ChannelAction, TypedValue)</c> and
/// <c>GamePlugin.PerformChannelActions</c>: a dropdown or a toggle writing one binding. Each entry
/// names the property and its path in the binding tree. These prefixes take struct arguments,
/// the least proven kind, so they are opt-in.</item>
/// <item><b>contexts</b>: every event context the screens send (stream <c>send</c>), whatever its
/// type. <c>EventContextBase.PrepareToSend</c> is not virtual, so one postfix there sees every
/// <c>EventContextBase</c> subclass (269 in FM.UI and SI.Bindable by an offline count, and others
/// such as FM.GamePlugin's <c>EventToPluginContext</c>), where the always-on <c>context</c> stream
/// patches 13 tactics families one by one. Each entry names the context's own type, its event id, the
/// element it was set up on (name, type, USS classes, named ancestors) and the binding paths of
/// its source and root keys, and fills its event to read the payload. Opt-in, because filling an
/// event on every send costs time on the game's thread.</item>
/// </list>
/// Like the rest of the log, every prefix returns and the game's call proceeds; nothing escapes.
/// </summary>
internal static partial class EventLog
{
    private const int MaxPathDepth = 40;

    // The game's background chatter: an idle timer written every second, an audit heartbeat.
    private static readonly HashSet<string> IgnoredProperties = new() { "IdleTime" };
    private static readonly HashSet<string> IgnoredEvents = new() { "EventFmxAuditHeartbeat" };

    // UI events a pointer or a layout pass sends many times a second: never what a press is. They
    // are matched as the first word of the type's own name (PointerMoveEvent, FocusInEvent), so a
    // press whose name merely contains one (RecruitmentFocus…, …Ticket…) is kept.
    private static readonly string[] IgnoredLeadingWords =
    {
        "Pointer", "Mouse", "Wheel", "Layout", "Geometry", "Focus", "Blur", "Tick", "Idle",
    };

    // Hover and tooltip events, matched anywhere in the name: no press is named after them.
    private static readonly string[] IgnoredWords = { "Hover", "Tooltip" };

    private static long _sequence;
    private static bool _ui;
    private static bool _writes;
    private static bool _contexts;
    private static (int Frame, uint Event)? _lastDispatch;
    private static (int Frame, ulong Key)? _lastWrite;
    private static (int Frame, IntPtr Event)? _lastUiEvent;

    private static (bool Ui, bool Writes, bool Contexts) StreamFlags(string raw)
    {
        try
        {
            if (!string.IsNullOrEmpty(raw) && JsonNode.Parse(raw) is JsonObject request)
            {
                return (
                    request["ui"]?.GetValue<bool>() ?? false,
                    request["writes"]?.GetValue<bool>() ?? false,
                    request["contexts"]?.GetValue<bool>() ?? false);
            }
        }
        catch
        {
            // A request without flags starts the plain log.
        }
        return (false, false, false);
    }

    /// <summary>Whether a type's own name is pointer, layout or hover chatter.</summary>
    private static bool IsChatter(string fullName)
    {
        var dot = fullName.LastIndexOf('.');
        var name = dot < 0 ? fullName : fullName[(dot + 1)..];
        foreach (var word in IgnoredLeadingWords)
        {
            if (name.StartsWith(word, StringComparison.Ordinal))
            {
                return true;
            }
        }
        foreach (var word in IgnoredWords)
        {
            if (name.Contains(word, StringComparison.Ordinal))
            {
                return true;
            }
        }
        return false;
    }

    private static List<string> Streams()
    {
        var streams = new List<string> { "event", "context" };
        if (_ui)
        {
            streams.Add("ui");
        }
        if (_writes)
        {
            streams.Add("write");
        }
        if (_contexts)
        {
            streams.Add("send");
        }
        return streams;
    }

    private static void ResetStreams()
    {
        _ui = false;
        _writes = false;
        _contexts = false;
        _lastDispatch = null;
        _lastWrite = null;
        _lastUiEvent = null;
    }

    private static void PatchStreams(bool ui, bool writes, bool contexts, List<string> patched, List<string> failed)
    {
        if (contexts && !_contexts)
        {
            _contexts = Patch(typeof(SI.Bindable.Events.EventContextBase), "PrepareToSend", Type.EmptyTypes,
                nameof(ContextSendPostfix), patched, failed, postfix: true);
        }
        if (ui && !_ui)
        {
            var any = Patch(typeof(EventSubsystem), "SendEvent", new[] { typeof(EventBase) }, nameof(UiEventPrefix), patched, failed);
            any |= Patch(typeof(EventDispatcher), "SendEvent", new[] { typeof(EventBase) }, nameof(UiEventPrefix), patched, failed);
            _ui = any;
        }
        if (writes && !_writes)
        {
            var any = Patch(typeof(FM.GamePlugin.GameInteropSubsystem), "UpdateChannelData",
                new[] { typeof(Bindings.Key), typeof(TypedValue) }, nameof(SubsystemWritePrefix), patched, failed);
            any |= Patch(typeof(FM.GamePlugin.GamePlugin), "UpdateChannelData",
                new[] { typeof(FM.GamePlugin.ChannelAction), typeof(TypedValue) }, nameof(PluginWritePrefix), patched, failed);
            any |= Patch(typeof(FM.GamePlugin.GamePlugin), "PerformChannelActions", null, nameof(BatchPrefix), patched, failed);
            _writes = any;
        }
    }

    /// <summary>The dispatcher's lower layer, hooked beside the subsystem's.</summary>
    private static void PatchPluginDispatcher(List<string> patched, List<string> failed)
    {
        Patch(typeof(FM.GamePlugin.GamePlugin), "SendEvent",
            new[] { typeof(uint), typeof(SI.Interop.InteropReference), typeof(TypedValue) },
            nameof(PluginEventPrefix), patched, failed);
    }

    private static bool Patch(Type type, string method, Type[] parameters, string hookName, List<string> patched,
        List<string> failed, bool postfix = false)
    {
        var name = type.Name + "." + method;
        try
        {
            var original = AccessTools.Method(type, method, parameters)
                ?? throw new MissingMethodException(type.FullName, method);
            var hook = new HarmonyMethod(typeof(EventLog).GetMethod(hookName, BindingFlags.Static | BindingFlags.NonPublic));
            if (postfix)
            {
                _harmony!.Patch(original, postfix: hook);
            }
            else
            {
                _harmony!.Patch(original, prefix: hook);
            }
            patched.Add(name);
            return true;
        }
        catch (Exception error)
        {
            failed.Add(name + ": " + error.GetType().Name + ": " + error.Message);
            return false;
        }
    }

    private static int Frame()
    {
        try
        {
            return UnityEngine.Time.frameCount;
        }
        catch
        {
            return -1;
        }
    }

    // ------------------------------------------------------------- prefixes

    private static void PluginEventPrefix(uint __0, object __1, object __2)
    {
        try
        {
            if (!_patched || _lastDispatch == (Frame(), __0))
            {
                return;
            }
            RecordDispatch(__0, __1, __2, "GamePlugin.SendEvent");
        }
        catch
        {
            // The observer must never break the observed call.
        }
    }

    private static void UiEventPrefix(EventBase __0)
    {
        try
        {
            if (!_patched || !_ui || __0 == null)
            {
                return;
            }
            // The subsystem hands its events to the dispatcher, which would record them again.
            var pointer = __0.Pointer;
            if (_lastUiEvent == (Frame(), pointer))
            {
                return;
            }
            _lastUiEvent = (Frame(), pointer);
            string name;
            try { name = __0.GetIl2CppType().FullName; } catch { name = __0.GetType().FullName; }
            if (IsChatter(name))
            {
                return;
            }
            var entry = new Dictionary<string, object>
            {
                ["stream"] = "ui",
                ["event"] = name,
            };
            var properties = UiPayload(__0, name);
            if (properties.Count > 0)
            {
                entry["payload"] = properties;
            }
            Enqueue(entry);
        }
        catch
        {
            // The observer must never break the observed call.
        }
    }

    // After PrepareToSend, so the context has bound its data and its event can be filled.
    private static void ContextSendPostfix(SI.Bindable.Events.EventContextBase __instance)
    {
        try
        {
            if (!_patched || !_contexts || __instance == null)
            {
                return;
            }
            string name;
            try { name = __instance.GetIl2CppType().FullName; } catch { name = __instance.GetType().FullName; }
            if (IsChatter(name))
            {
                return;
            }
            var entry = new Dictionary<string, object>
            {
                ["stream"] = "send",
                ["context"] = name,
            };
            try { entry["event_id"] = __instance.SerializableIdentity; } catch { }
            try { entry["status"] = __instance.Status.ToString(); } catch { }
            AddTarget(entry, __instance);
            try { entry["source_path"] = PathOf(NodeOf(__instance.SourceKey)); } catch { }
            try { entry["root_path"] = PathOf(NodeOf(__instance.EventRootKey)); } catch { }
            // The context's own proxy type declares FillEvent with its event type; the base proxy
            // the hook receives does not.
            var own = FindLoadedType(name);
            if (own == null)
            {
                entry["fill_error"] = "no managed proxy for " + name;
            }
            else
            {
                try
                {
                    var context = own == __instance.GetType()
                        ? __instance
                        : Activator.CreateInstance(own, __instance.Pointer);
                    AddFilledPayload(entry, context);
                }
                catch (Exception error)
                {
                    entry["fill_error"] = error.GetType().Name + ": " + error.Message;
                }
            }
            Enqueue(entry);
        }
        catch
        {
            // The observer must never break the observed call.
        }
    }

    /// <summary>
    /// The element the context was set up on, as ui_find reports it, so a recorded press names a
    /// control by what it is; or, for a component target, the component's type.
    /// </summary>
    private static void AddTarget(Dictionary<string, object> entry, SI.Bindable.Events.EventContextBase context)
    {
        try
        {
            var target = context.Target;
            if (target == null || target.IsNull)
            {
                return;
            }
            var element = target.Element;
            if (element != null)
            {
                entry["target"] = UiControl.DescribeTarget(element);
                return;
            }
            var component = target.Component;
            if (component != null)
            {
                entry["target"] = new Dictionary<string, object> { ["component"] = component.GetIl2CppType().FullName };
            }
        }
        catch (Exception error)
        {
            entry["target_error"] = error.GetType().Name;
        }
    }

    private static Dictionary<string, object> UiPayload(EventBase evt, string name)
    {
        if (name == "SI.Bindable.Events.OpenPanelEvent"
            && evt.TryCast<SI.Bindable.Events.OpenPanelEvent>() is { } open)
        {
            var bindings = new List<object>();
            if (open.Arguments != null)
            {
                for (var index = 0; index < Math.Min(open.Arguments.Count, 16); index++)
                {
                    var argument = open.Arguments[index];
                    bindings.Add(new Dictionary<string, object>
                    {
                        ["name"] = argument.name,
                        ["path"] = argument.path,
                        ["key"] = argument.key.m_key.ToString(),
                        ["method"] = argument.method.ToString(),
                        ["binding_path"] = PathOf(NodeOf(argument.key)),
                    });
                }
            }
            return new Dictionary<string, object>
            {
                ["panel_guid"] = open.PanelID?.AssetGUID,
                ["panel"] = open.PanelID?.Asset?.name,
                ["anchor"] = open.Anchor,
                ["arguments"] = open.Arguments?.Count,
                ["bindings"] = bindings,
                ["rebind"] = open.RebindMethod.ToString(),
                ["check_existing"] = open.CheckForExistingOpenedPanel,
            };
        }
        if (name == "FM.UI.SelectSubtabEvent" && evt.TryCast<FM.UI.SelectSubtabEvent>() is { } tab)
        {
            return new Dictionary<string, object>
            {
                ["panel"] = tab.SubtabPanelID?.name,
                ["panel_id"] = tab.SubtabPanelID?.ID,
                ["secondary"] = tab.SecondaryTab,
                ["object_id"] = tab.ObjectUniqueID,
                ["action_entry"] = tab.ActionEntry?.DataType?.FullName,
            };
        }
        return PropertiesOf(evt);
    }

    private static void SubsystemWritePrefix(Bindings.Key __0, TypedValue __1)
    {
        try
        {
            if (!_patched || !_writes)
            {
                return;
            }
            _lastWrite = (Frame(), __0.m_key);
            RecordWrite(__0, __1, "GameInteropSubsystem.UpdateChannelData");
        }
        catch
        {
            // The observer must never break the observed call.
        }
    }

    // Carries every kind of channel action; only UpdateChannelData is a binding write.
    private static void PluginWritePrefix(FM.GamePlugin.ChannelAction __0, TypedValue __1)
    {
        try
        {
            if (!_patched || !_writes || __0.mode != FM.GamePlugin.ChannelActionMode.UpdateChannelData)
            {
                return;
            }
            if (_lastWrite == (Frame(), __0.key))
            {
                return;
            }
            RecordWrite(KeyOf(__0.key), __1, "GamePlugin.UpdateChannelData");
        }
        catch
        {
            // The observer must never break the observed call.
        }
    }

    // Batched writes: which property was written shows; the values travel in structs holding
    // references, which are not touched.
    private static void BatchPrefix(Il2CppSystem.Collections.Generic.List<FM.GamePlugin.ChannelAction> __0)
    {
        try
        {
            if (!_patched || !_writes || __0 == null)
            {
                return;
            }
            for (var i = 0; i < __0.Count; i++)
            {
                var action = __0[i];
                if (action.mode == FM.GamePlugin.ChannelActionMode.UpdateChannelData)
                {
                    RecordWrite(KeyOf(action.key), null, "GamePlugin.PerformChannelActions");
                }
            }
        }
        catch
        {
            // The observer must never break the observed call.
        }
    }

    // ------------------------------------------------------------- writes

    private static void RecordWrite(Bindings.Key key, TypedValue value, string via)
    {
        var node = NodeOf(key);
        string property = null;
        string path = null;
        if (node != null)
        {
            try { property = node.m_name; } catch { }
            path = PathOf(node);
        }
        if (property != null && IgnoredProperties.Contains(property))
        {
            return;
        }
        // The plugin's own channels (the inbox reader's roots) are not the game's writes.
        if (path != null && path.StartsWith("FmAgent", StringComparison.Ordinal))
        {
            return;
        }
        var entry = new Dictionary<string, object>
        {
            ["stream"] = "write",
            ["via"] = via,
            ["key"] = key.m_key,
            ["property"] = property,
            ["path"] = path,
        };
        if (value == null)
        {
            entry["value"] = "(not read: batched)";
        }
        else
        {
            AddValue(entry, value);
        }
        Enqueue(entry);
    }

    /// <summary>The written value: its game type and, for a scalar, its own string form.</summary>
    private static void AddValue(Dictionary<string, object> entry, TypedValue value)
    {
        try
        {
            var type = value.DataType?.FullName;
            entry["data_type"] = type;
            if (type is "SI.Core.DynamicNumber" or "System.String" or "System.Boolean" or "System.Int32"
                or "System.UInt32" or "System.Single" or "System.Double" or "System.Int64")
            {
                var text = value.AsString();
                entry["value"] = text == null || text.Length <= 80 ? text : text[..80];
            }
            else
            {
                var raw = Inbox.Raw(value);
                if (raw != null)
                {
                    try { entry["value_type"] = raw.GetIl2CppType().FullName; } catch { }
                    try
                    {
                        entry["identity"] = raw.TryCast<SI.Interop.InteropReference>()?.GetPersistentIdentity()?.ToString();
                    }
                    catch { }
                }
            }
        }
        catch
        {
            // a value that will not render is still a write that was seen
        }
    }

    // A Key is its 64 bits; built from them rather than through the game's constructor.
    private static Bindings.Key KeyOf(ulong raw)
    {
        return new Bindings.Key(raw);
    }

    private static Bindings.Node NodeOf(Bindings.Key key)
    {
        try
        {
            var bindings = Inbox.BindingsInstance();
            return bindings.TryGetNode(ref key, out var node) ? node?.TryCast<Bindings.Node>() : null;
        }
        catch
        {
            return null;
        }
    }

    // The node names from the root down: a screen's container, then the record, then the property.
    private static string PathOf(Bindings.Node node)
    {
        try
        {
            var names = new List<string>();
            for (var current = node; current != null && names.Count < MaxPathDepth; current = current.m_parent)
            {
                if (!string.IsNullOrEmpty(current.m_name))
                {
                    names.Add(current.m_name);
                }
            }
            names.Reverse();
            return string.Join(".", names);
        }
        catch
        {
            return null;
        }
    }
}
