using System;
using System.Collections.Generic;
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
            var subsystem = SI.Core.GameSubsystems.Get<FM.GamePlugin.GameInteropSubsystem>();
            if (subsystem == null)
            {
                throw new InvalidOperationException("no GameInteropSubsystem is registered yet");
            }
            _harmony = new Harmony("com.fmscoutr.fmagent.eventlog");
            _prefix = typeof(EventLog).GetMethod(nameof(Prefix), BindingFlags.Static | BindingFlags.NonPublic);
            var target = typeof(FM.GamePlugin.GameInteropSubsystem).GetMethod(
                "SendEvent",
                BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance,
                null,
                new[] { typeof(uint), typeof(SI.Interop.InteropReference), typeof(TypedValue) },
                null);
            if (target == null)
            {
                throw new InvalidOperationException(
                    "the SendEvent(uint, InteropReference, TypedValue) overload was not found on the proxy");
            }
            _harmony.Patch(target, prefix: new HarmonyMethod(_prefix));
            _patched = true;
            Entries.Clear();
            return new Dictionary<string, object> { ["recording"] = true };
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
    private static void Prefix(uint interopEventId, SI.Interop.InteropReference target, TypedValue data)
    {
        try
        {
            if (!_patched)
            {
                return;
            }
            var entry = new Dictionary<string, object>
            {
                ["event_id"] = interopEventId,
                ["target"] = SafeTarget(target),
                ["payload_type"] = data == null || data.IsNull ? null : SafeType(data),
                ["payload"] = Render(data),
            };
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

    private static string SafeTarget(Il2CppObjectBase target)
    {
        try
        {
            var method = target?.GetType().GetMethod(
                "GetPersistentIdentity",
                BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance,
                null,
                Type.EmptyTypes,
                null);
            return method?.Invoke(target, null) as string ?? target?.GetType().Name;
        }
        catch
        {
            return target?.GetType().Name;
        }
    }

    private static string SafeType(TypedValue value)
    {
        try { return value.DataType?.FullName ?? "?"; } catch { return "?"; }
    }

    /// <summary>The game's own string form of the payload; never re-parsed here.</summary>
    private static string Render(TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            var text = value.AsString();
            return text == null ? null : text.Length <= 256 ? text : text[..256];
        }
        catch
        {
            return null;
        }
    }
}
