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
/// The passive event-payload observer (issue #21): a Harmony prefix on
/// <c>GameInteropSubsystem.SendEvent(uint, InteropReference, TypedValue)</c> that records the
/// event id and an honest rendering of the payload while the game's own screens perform their
/// writes. Nothing is altered — the prefix returns true and the game's call proceeds.
///
/// Off by default: the bridge op <c>event_log_start</c> applies the patch,
/// <c>event_log_read</c> drains the bounded ring, <c>event_log_stop</c> unhooks. The plugin's
/// "no Harmony hooks" design rule was scoped to the bridge's own paths; this module is a
/// diagnostic the operator approved (2026-11-29).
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
            // Every FM.UI EventContext whose Serialize takes the reference-only stream, filtered
            // to the tactics/selection/budget families the agent surface needs. All take
            // reference-only parameters, so the trampolines compile.
            var patched = new List<string>();
            var failed = new List<string>();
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
