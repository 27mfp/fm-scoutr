using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using HarmonyLib;
using Il2CppInterop.Runtime.InteropTypes;
using SI.Core;
using SI.Interop;

namespace FmAgent;

/// <summary>
/// The passive event-payload observer (issue #21): two Harmony prefixes the operator approved on
/// 2026-11-29, both off until the bridge op <c>event_log_start</c> applies them, drained by
/// <c>event_log_read</c> and unhooked by <c>event_log_stop</c>. Nothing is altered — every prefix
/// returns and the game's call proceeds.
///
/// <list type="bullet">
/// <item><c>GameInteropSubsystem.SendEvent(uint, InteropReference, TypedValue)</c> — the one path
/// every dispatched game event goes through, whether a screen, the inbox reply or this plugin
/// sent it. The prefix declares the event id and the payload reference, and records both: the id
/// answers WHICH event an action sends (the quick pick included, which no context hook sees), and
/// the reference's own properties answer WHAT it carries.</item>
/// <item>Each FM.UI <c>EventContext</c> in the tactics/selection families' <c>Serialize</c> — the
/// screens' write path. <c>FillEvent</c> copies the context's bound values onto a fresh event and
/// every <c>get_*</c> property is read by name, code zero per type.</item>
/// </list>
/// The TypedValue struct itself never appears in a prefix signature: it does not marshal for the
/// Harmony-IL2CPP trampoline, which is why the dispatcher prefix takes its two neighbours only.
/// </summary>
internal static class EventLog
{
    private const int Capacity = 64;

    // The context families the agent surface writes through: team selection, tactic edits,
    // budget adjustments. Their Serialize takes the reference-only stream.
    private static readonly string[] ContextFamilies =
    {
        "ConfirmTeamSelectionEventContext",
        "TacticTeamSelectionDropdownEventContext",
        "TacticSelectPlayerForPositionDropdownEventContext",
        "ModifyTacticEventContext",
        "FormationOptionEventContext",
        "QuickChangeTacticInstructionEventContext",
        "ResetTacticalTweaksEventContext",
        "ToggleTacticalTweakEventContext",
        "TacticsPitchPositionEventContext",
        "TacticsPositionButtonEventContext",
        "TacticRoleMenuShowEventContext",
        "TacticsTeamInstructionShowContextMenuEventContext",
        "DeleteTacticEventContext",
    };
    private static readonly object Gate = new();
    private static readonly Queue<Dictionary<string, object>> Entries = new();
    private static Harmony _harmony;
    private static MethodInfo? _prefix;
    private static bool _patched;

    /// <summary>How many properties of one dispatched reference are read per event.</summary>
    private const int PayloadProperties = 24;

    private static Dictionary<uint, string>? _eventNames;

    public static object Start()
    {
        lock (Gate)
        {
            if (_patched)
            {
                Entries.Clear();
                return new Dictionary<string, object> { ["recording"] = true, ["already_patched"] = true };
            }
            _harmony = new Harmony("com.fmscoutr.fmagent.eventlog");
            _prefix = typeof(EventLog).GetMethod(nameof(Prefix), BindingFlags.Static | BindingFlags.NonPublic);
            var patched = new List<string>();
            var failed = new List<string>();
            PatchDispatcher(patched, failed);
            // Every FM.UI EventContext whose Serialize takes the reference-only stream, filtered
            // to the tactics/selection/budget families the agent surface needs. All take
            // reference-only parameters, so the trampolines compile.
            foreach (var typeName in ContextFamilies)
            {
                try
                {
                    var contextType = FindLoadedType("FM.UI." + typeName);
                    var serialize = contextType?.GetMethod(
                        "Serialize",
                        BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance,
                        null,
                        new[] { typeof(SI.Core.SerializationStream) },
                        null);
                    if (contextType == null || serialize == null)
                    {
                        failed.Add(typeName + ": not found");
                        continue;
                    }
                    _harmony.Patch(serialize, prefix: new HarmonyMethod(_prefix));
                    patched.Add(typeName);
                }
                catch (Exception error)
                {
                    failed.Add(typeName + ": " + error.GetType().Name);
                }
            }
            _patched = true;
            Entries.Clear();
            return new Dictionary<string, object> { ["recording"] = true, ["patched"] = patched, ["failed"] = failed };
        }
    }

    /// <summary>
    /// Hook the one dispatcher every event goes through. The prefix declaring the payload
    /// reference is tried first; if its trampoline will not compile, the id alone is still worth
    /// recording, so the patch is retried with that signature and the reply names which bound.
    /// </summary>
    private static void PatchDispatcher(List<string> patched, List<string> failed)
    {
        const string name = "GameInteropSubsystem.SendEvent";
        try
        {
            var subsystem = FindLoadedType("FM.GamePlugin.GameInteropSubsystem");
            MethodInfo? send = null;
            if (subsystem != null)
            {
                foreach (var candidate in subsystem.GetMethods(BindingFlags.Public | BindingFlags.Instance))
                {
                    if (candidate.Name != "SendEvent")
                    {
                        continue;
                    }
                    var parameters = candidate.GetParameters();
                    if (parameters.Length == 3 && parameters[0].ParameterType == typeof(uint))
                    {
                        send = candidate;
                        break;
                    }
                }
            }
            if (send == null)
            {
                failed.Add(name + ": not found");
                return;
            }
            // Three signatures, tried strongest first: the id, the reference and the TypedValue
            // (where a slot pick carries the player); the id and the reference; the id alone.
            var withTypedValue = typeof(EventLog).GetMethod(
                nameof(SendEventPrefixWithValue), BindingFlags.Static | BindingFlags.NonPublic);
            var withReference = typeof(EventLog).GetMethod(
                nameof(SendEventPrefix), BindingFlags.Static | BindingFlags.NonPublic);
            foreach (var (prefix, label) in new[]
            {
                (withTypedValue, "id + payload reference + typed value"),
                (withReference, "id + payload reference"),
            })
            {
                try
                {
                    _harmony!.Patch(send, prefix: new HarmonyMethod(prefix));
                    patched.Add(name + " (" + label + ")");
                    return;
                }
                catch
                {
                    // This signature did not marshal; the next one down still maps the action.
                }
            }
            var idOnly = typeof(EventLog).GetMethod(
                nameof(SendEventIdPrefix), BindingFlags.Static | BindingFlags.NonPublic);
            _harmony!.Patch(send, prefix: new HarmonyMethod(idOnly));
            patched.Add(name + " (id only)");
        }
        catch (Exception error)
        {
            failed.Add(name + ": " + error.GetType().Name + ": " + error.Message);
        }
    }

    /// <summary>The dispatched event: which one, and the reference it carries.</summary>
    private static void SendEventPrefix(uint __0, object __1)
    {
        RecordDispatch(__0, __1, null);
    }

    /// <summary>
    /// The same record when the third argument can also be declared: on a slot pick that struct
    /// carries the player, which the reference alone does not name.
    /// </summary>
    private static void SendEventPrefixWithValue(uint __0, object __1, object __2)
    {
        RecordDispatch(__0, __1, __2);
    }

    /// <summary>The same record when the reference parameter cannot be declared.</summary>
    private static void SendEventIdPrefix(uint __0)
    {
        RecordDispatch(__0, null, null);
    }

    private static void RecordDispatch(uint eventId, object reference, object typedValue)
    {
        try
        {
            if (!_patched)
            {
                return;
            }
            var entry = new Dictionary<string, object>
            {
                ["context"] = "SendEvent",
                ["event_id"] = eventId,
            };
            var name = EventName(eventId);
            if (name != null)
            {
                entry["event"] = name;
            }
            if (reference != null)
            {
                AddReference(entry, reference);
            }
            if (typedValue != null)
            {
                try
                {
                    entry["value_type"] = typedValue.GetType().Name;
                    var properties = PropertiesOf(typedValue);
                    if (properties.Count > 0)
                    {
                        entry["value"] = properties;
                    }
                    // What the value *is*, not just its wrapper: the game's own type name of the
                    // payload it carries, and the identity when that payload is a reference. On a
                    // slot pick this is the player, which the payload reference never names.
                    if (typedValue is TypedValue value)
                    {
                        try
                        {
                            entry["data_type"] = value.DataType?.FullName;
                        }
                        catch
                        {
                            entry["data_type"] = null;
                        }
                        var raw = Inbox.Raw(value);
                        if (raw != null)
                        {
                            var carried = new Dictionary<string, object>();
                            try
                            {
                                carried["type"] = raw.GetIl2CppType().FullName;
                            }
                            catch
                            {
                                carried["type"] = raw.GetType().Name;
                            }
                            try
                            {
                                carried["identity"] = raw.TryCast<InteropReference>()?.GetPersistentIdentity()?.ToString();
                            }
                            catch
                            {
                                carried["identity"] = null;
                            }
                            entry["value_object"] = carried;
                            AddRecordEntries(entry, raw);
                            RememberPickSlot(raw);
                        }
                    }
                }
                catch
                {
                    // a value that will not render is still a value that was seen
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
    /// The person references the game has delivered, by identity. A pick carries its player as a
    /// live reference; remembering it is what lets <c>lineup_set</c> write that exact object
    /// instead of fabricating one from an id.
    /// </summary>
    private static readonly Dictionary<string, Il2CppSystem.Object> Persons = new(StringComparer.Ordinal);

    internal static Il2CppSystem.Object FindPerson(string identity)
    {
        lock (Persons)
        {
            return Persons.TryGetValue(identity, out var person) ? person : null;
        }
    }

    private static void RememberPerson(string identity, Il2CppSystem.Object person)
    {
        lock (Persons)
        {
            if (Persons.Count < 64)
            {
                Persons[identity] = person;
            }
        }
    }

    /// <summary>
    /// The slot index the last pick carried, as the game wrote it. A pick's record is
    /// <c>{DynamicNumber, DynamicReference}</c>: the number is the selection slot the pick was
    /// for, and it is the only name a slot has that this plugin can read — the slot reference
    /// exposes no readable value and its property channels never deliver (proven live).
    /// </summary>
    internal static string LastPickSlotIndex { get; private set; }

    private static void RememberPickSlot(Il2CppSystem.Object raw)
    {
        SI.Core.Record record;
        try { record = raw?.TryCast<SI.Core.Record>(); } catch { return; }
        if (record == null)
        {
            return;
        }
        try
        {
            string index = null;
            var bag = false;
            var keys = new List<uint>();
            var iterator = record.Keys.GetEnumerator();
            while (iterator.MoveNext() && keys.Count < 4)
            {
                keys.Add(iterator.Current);
            }
            if (keys.Count != 2)
            {
                return; // a pick's record is exactly the slot number and the slot bag
            }
            foreach (var key in keys)
            {
                TypedValue value = null;
                try { record.TryGetValue(key, out value); } catch { }
                string type = null;
                try { type = value == null || value.IsNull ? null : value.DataType?.FullName; } catch { }
                if (type == "SI.Core.DynamicNumber")
                {
                    try { index = value.AsString(); } catch { }
                }
                else if (type == "SI.Bindable.DynamicReference")
                {
                    bag = true;
                }
            }
            if (bag && !string.IsNullOrEmpty(index))
            {
                LastPickSlotIndex = index;
            }
        }
        catch
        {
            // a record that will not read leaves the previous pick's slot in place
        }
    }

    /// <summary>
    /// When the carried value is one of the game's records (a property-id to TypedValue map, which
    /// is what a slot pick's DynamicReference is), say what each entry holds: the id, the game's
    /// own type of the value, and its identity when it is a reference.
    /// </summary>
    private static void AddRecordEntries(Dictionary<string, object> entry, Il2CppSystem.Object raw)
    {
        var rows = ReadRecord(raw, 0);
        if (rows.Count > 0)
        {
            entry["record_entries"] = rows;
        }
    }

    /// <summary>
    /// One record's entries, and for each entry that is itself a record, its entries too — two
    /// levels, because a slot pick nests the player reference one bag deep
    /// (DynamicReference{dynamic number, DynamicReference{…}}).
    /// </summary>
    private static List<Dictionary<string, object>> ReadRecord(Il2CppSystem.Object raw, int depth)
    {
        var rows = new List<Dictionary<string, object>>();
        SI.Core.Record record;
        try { record = raw.TryCast<SI.Core.Record>(); } catch { return rows; }
        if (record == null || depth > 1)
        {
            return rows;
        }
        try
        {
            var keys = new List<uint>();
            var iterator = record.Keys.GetEnumerator();
            while (iterator.MoveNext() && keys.Count < 8)
            {
                keys.Add(iterator.Current);
            }
            foreach (var key in keys)
            {
                TypedValue value = null;
                try { record.TryGetValue(key, out value); } catch { }
                var row = new Dictionary<string, object> { ["key"] = key };
                try { row["data_type"] = value?.DataType?.FullName; } catch { }
                try
                {
                    var item = value == null ? null : Inbox.Raw(value);
                    if (item != null)
                    {
                        row["type"] = item.GetIl2CppType().FullName;
                        var identity = item.TryCast<InteropReference>()?.GetPersistentIdentity()?.ToString();
                        row["identity"] = identity;
                        if (identity != null && item.TryCast<FM.UI.PersonReference>() != null)
                        {
                            RememberPerson(identity, item);
                        }
                        var nested = ReadRecord(item, depth + 1);
                        if (nested.Count > 0)
                        {
                            row["entries"] = nested;
                        }
                    }
                }
                catch
                {
                    row["identity"] = null;
                }
                rows.Add(row);
            }
        }
        catch
        {
            // A record that will not enumerate is still a record that was seen.
        }
        return rows;
    }

    /// <summary>What the payload reference is, and the properties it exposes by name.</summary>
    private static void AddReference(Dictionary<string, object> entry, object reference)    {
        var type = reference.GetType();
        entry["payload_type"] = type.Name;
        var properties = PropertiesOf(reference);
        if (properties.Count > 0)
        {
            entry["payload"] = properties;
        }
    }

    /// <summary>Up to 24 named properties of one object, each rendered as text or null.</summary>
    private static Dictionary<string, object> PropertiesOf(object instance)
    {
        var type = instance.GetType();
        var properties = new Dictionary<string, object>();
        foreach (var getter in type.GetProperties(BindingFlags.Public | BindingFlags.Instance))
        {
            if (properties.Count >= PayloadProperties)
            {
                break;
            }
            if (getter.GetMethod == null || getter.GetIndexParameters().Length != 0)
            {
                continue;
            }
            try
            {
                properties[getter.Name] = Text(() => Convert.ToString(getter.GetValue(instance)));
            }
            catch
            {
                properties[getter.Name] = null;
            }
        }
        return properties;
    }

    /// <summary>The id-to-name map of the game's interop events, read once from its own type.</summary>
    private static string? EventName(uint eventId)
    {
        try
        {
            if (_eventNames == null)
            {
                var names = new Dictionary<uint, string>();
                foreach (var field in typeof(FM.GamePlugin.InteropEventIDs).GetFields(
                    BindingFlags.Public | BindingFlags.Static))
                {
                    try
                    {
                        names[Convert.ToUInt32(field.GetValue(null))] = field.Name;
                    }
                    catch
                    {
                        // a field that is not a number is not an event id
                    }
                }
                _eventNames = names;
            }
            return _eventNames.TryGetValue(eventId, out var name) ? name : null;
        }
        catch
        {
            return null;
        }
    }

    public static object Stop()
    {
        lock (Gate)
        {
            if (_patched)
            {
                _harmony?.UnpatchSelf();
                _patched = false;
            }
            var drained = Drain();
            return new Dictionary<string, object> { ["recording"] = false, ["entries"] = drained };
        }
    }

    public static object Read()
    {
        lock (Gate)
        {
            return new Dictionary<string, object> { ["recording"] = _patched, ["entries"] = Drain() };
        }
    }

    private static List<object> Drain()
    {
        var drained = new List<object>();
        while (Entries.Count > 0)
        {
            drained.Add(Entries.Dequeue());
        }
        return drained;
    }

    // The Harmony prefix: runs on the game's own thread inside the game's own call, logs, and
    // lets the original proceed. Any failure here must not break the game: catch everything.
    //
    // The prefix declares ONLY the event id (Harmony prefixes take a subset of parameters by
    // index: __0). The earlier prefix that also declared the TypedValue struct failed to
    // detour-compile (the struct does not marshal for the Harmony-IL2CPP trampoline), and the
    // event id alone still maps WHICH events the screens send to the actions the agent sees.
    private static void Prefix(Il2CppInterop.Runtime.InteropTypes.Il2CppObjectBase __instance, object stream)
    {
        try
        {
            if (!_patched || __instance == null)
            {
                return;
            }
            var contextType = __instance.GetType().Name;
            var entry = new Dictionary<string, object>
            {
                ["context"] = contextType,
            };
            var identityMethod = __instance.GetType().GetMethod(
                "get_SerializableIdentity",
                BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance,
                null,
                Type.EmptyTypes,
                null);
            if (identityMethod != null)
            {
                try { entry["event_id"] = Convert.ToUInt64(identityMethod.Invoke(__instance, null)); } catch { }
            }

            // The generic payload extraction: FillEvent copies the context's bound values onto
            // its event type; every get_* property of the fresh event is then read by name.
            try
            {
                var fill = __instance.GetType().GetMethod(
                    "FillEvent",
                    BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance,
                    null,
                    null,
                    null);
                var eventType = fill?.GetParameters().FirstOrDefault()?.ParameterType;
                if (fill != null && eventType != null)
                {
                    var evt = Activator.CreateInstance(eventType);
                    fill.Invoke(__instance, new[] { evt });
                    var payload = new Dictionary<string, object>();
                    foreach (var getter in eventType.GetProperties(BindingFlags.Public | BindingFlags.Instance))
                    {
                        if (getter.GetMethod == null || getter.GetIndexParameters().Length != 0)
                        {
                            continue;
                        }
                        try
                        {
                            payload[getter.Name] = Text(() => Convert.ToString(getter.GetValue(evt)));
                        }
                        catch
                        {
                            payload[getter.Name] = null;
                        }
                    }
                    entry["payload"] = payload;
                }
            }
            catch (Exception error)
            {
                entry["fill_error"] = error.GetType().Name + ": " + error.Message;
            }

            lock (Gate)
            {
                while (Entries.Count >= Capacity)
                {
                    Entries.Dequeue();
                }
                Entries.Enqueue(entry);
            }
        }
        catch
        {
            // The observer must never break the observed call.
        }
    }

    private static void Enqueue(Dictionary<string, object> entry)
    {
        lock (Gate)
        {
            while (Entries.Count >= Capacity)
            {
                Entries.Dequeue();
            }
            Entries.Enqueue(entry);
        }
    }

    private static System.Type FindLoadedType(string fullName)
    {
        foreach (var assembly in AppDomain.CurrentDomain.GetAssemblies())
        {
            try
            {
                var type = assembly.GetType(fullName, false);
                if (type != null)
                {
                    return type;
                }
            }
            catch
            {
                // a broken interop assembly must not stop the scan
            }
        }
        return null;
    }

    private static string Text(Func<string> read)
    {
        try
        {
            var value = read();
            return value == null || value.Length <= 128 ? value : value[..128];
        }
        catch
        {
            return null;
        }
    }



    /// <summary>The game's own string form of the payload; never re-parsed here.</summary>
}
