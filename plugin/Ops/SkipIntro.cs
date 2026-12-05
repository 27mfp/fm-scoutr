using System;
using System.IO;
using System.Reflection;
using BepInEx.Logging;
using HarmonyLib;
using SI.Bindable;
using UnityEngine;

namespace FmAgent;

/// <summary>
/// Opt-in startup accelerator for isolated live test runs: skips/fast-forwards the splash
/// videos, blocks the photosensitivity warning screen and its post-warning pause, and trims
/// the offline SI Live startup timeout.
///
/// Off by default so normal play keeps the game's original startup intact. Enabled only when
/// <c>FM_AGENT_SKIP_INTRO=1</c> (or <c>true</c>) is set or a <c>skip-intro</c> marker file sits
/// next to <c>FmAgent.dll</c> (same convention as the <c>off</c> safety switch).
/// </summary>
internal static class SkipIntro
{
    private const float FastPlaybackSpeed = 10f;
    private const float StartupTimeScale = 10f;
    private const float FastClockFailsafeSeconds = 10f;
    private const float OfflineLiveTimeoutSeconds = 1f;

    private static ManualLogSource _log;
    private static Harmony _harmony;
    private static bool _fastClockActive;
    private static float _previousTimeScale = 1f;
    private static float _fastClockStartedAt;

    public static bool Enabled()
    {
        var env = Environment.GetEnvironmentVariable("FM_AGENT_SKIP_INTRO");
        if (string.Equals(env, "1", StringComparison.Ordinal) ||
            string.Equals(env, "true", StringComparison.OrdinalIgnoreCase))
        {
            return true;
        }
        try
        {
            var dir = Path.GetDirectoryName(typeof(Plugin).Assembly.Location) ?? ".";
            return File.Exists(Path.Combine(dir, "skip-intro"));
        }
        catch
        {
            return false;
        }
    }

    public static void Install(ManualLogSource log)
    {
        _log = log;
        if (!Enabled())
        {
            return;
        }

        try
        {
            _harmony = new Harmony("com.fmscoutr.fmagent.skipintro");
            var applied = 0;

            var splashType = RuntimeTypes.FindType("SplashScreenController");
            if (splashType != null)
            {
                applied += Patch(splashType, "VideoPrepared",
                    prefix: nameof(VideoPreparedPrefix));
                applied += Patch(splashType, "GetPhotosensitivityWarningDisplayTime",
                    postfix: nameof(PhotosensitivityTimePostfix));
                applied += Patch(splashType, "SplashScreensDone",
                    postfix: nameof(SplashScreensDonePostfix));
            }

            // Block PhotosensitivityWarning_SplashScreen and stop the fast clock on MainMenu / LoadingScreen.
            foreach (var open in typeof(PanelManager).GetMethods(BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance))
            {
                if (open.Name != "Open") continue;
                var parms = open.GetParameters();
                if (parms.Length == 0 || parms[0].ParameterType != typeof(PanelID)) continue;
                try
                {
                    _harmony.Patch(open, prefix: new HarmonyMethod(typeof(SkipIntro), nameof(PanelOpenPrefix)));
                    applied++;
                }
                catch { }
            }

            // Trim offline SI Live startup timeout so isolated runs do not wait on remote catalog.
            var liveType = typeof(SI.Live.SILiveManager);
            applied += Patch(liveType, "Run", prefix: nameof(LiveRunPrefix));

            _log?.LogInfo($"[FmAgent] skip-intro active ({applied} patches installed)");
        }
        catch (Exception ex)
        {
            _log?.LogWarning("[FmAgent] skip-intro install failed: " + Plugin.Describe(ex));
        }
    }

    public static void Tick()
    {
        if (!_fastClockActive) return;
        try
        {
            if (Time.realtimeSinceStartup - _fastClockStartedAt >= FastClockFailsafeSeconds)
            {
                StopFastClock("failsafe");
            }
        }
        catch
        {
            StopFastClock("tick-error");
        }
    }

    public static void Shutdown()
    {
        StopFastClock("shutdown");
        try { _harmony?.UnpatchSelf(); } catch { }
        _harmony = null;
    }

    private static int Patch(Type targetType, string methodName, string prefix = null, string postfix = null)
    {
        try
        {
            var method = targetType.GetMethod(
                methodName,
                BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Static);
            if (method == null) return 0;
            _harmony.Patch(
                method,
                prefix: prefix != null ? new HarmonyMethod(typeof(SkipIntro), prefix) : null,
                postfix: postfix != null ? new HarmonyMethod(typeof(SkipIntro), postfix) : null);
            return 1;
        }
        catch (Exception ex)
        {
            _log?.LogWarning($"[FmAgent] skip-intro could not patch {targetType.Name}.{methodName}: {ex.Message}");
            return 0;
        }
    }

    private static void VideoPreparedPrefix(object __0)
    {
        if (__0 == null) return;
        try
        {
            var t = __0.GetType();
            var clip = t.GetProperty("clip")?.GetValue(__0);
            var clipName = clip?.GetType().GetProperty("name")?.GetValue(clip) as string ?? "";
            if (!clipName.StartsWith("FM_SPLASH-SCREEN_", StringComparison.OrdinalIgnoreCase))
            {
                return;
            }
            var canSpeed = (bool?)t.GetProperty("canSetPlaybackSpeed")?.GetValue(__0) ?? true;
            if (canSpeed)
            {
                t.GetProperty("playbackSpeed")?.SetValue(__0, FastPlaybackSpeed);
            }
            // Jump straight to the end on non-loading splash/licence videos so EndVideoReached fires
            // on the next frame; loading videos run at 10x while background init proceeds.
            var isLoading = clipName.IndexOf("Loading", StringComparison.OrdinalIgnoreCase) >= 0;
            if (!isLoading)
            {
                var canTime = (bool?)t.GetProperty("canSetTime")?.GetValue(__0) ?? false;
                var length = (double?)t.GetProperty("length")?.GetValue(__0) ?? 0.0;
                if (canTime && length > 0.15)
                {
                    t.GetProperty("time")?.SetValue(__0, length - 0.05);
                }
            }
            _log?.LogInfo($"[FmAgent] skip-intro fast-forwarded splash '{clipName}'");
        }
        catch { }
    }

    private static void PhotosensitivityTimePostfix(ref float __result)
    {
        __result = 0f;
    }

    private static void SplashScreensDonePostfix()
    {
        StopFastClock("splash-done");
    }

    private static bool PanelOpenPrefix(PanelID __0)
    {
        if (__0 == null) return true;
        try
        {
            var name = __0.name ?? "";
            if (name.IndexOf("Photosensitivity", StringComparison.OrdinalIgnoreCase) >= 0)
            {
                _log?.LogInfo($"[FmAgent] skip-intro blocked '{name}'");
                StartFastClock();
                return false;
            }
            if (name == "LoadingScreen" || name == "MainMenu")
            {
                StopFastClock(name);
            }
        }
        catch { }
        return true;
    }

    private static void LiveRunPrefix(SI.Live.SILiveManager __instance)
    {
        if (__instance == null) return;
        try
        {
            if (__instance.m_startupTimeoutSeconds > OfflineLiveTimeoutSeconds)
            {
                _log?.LogInfo($"[FmAgent] skip-intro SI Live startup timeout {__instance.m_startupTimeoutSeconds:0.0}s -> {OfflineLiveTimeoutSeconds:0.0}s");
                __instance.m_startupTimeoutSeconds = OfflineLiveTimeoutSeconds;
            }
        }
        catch { }
    }

    private static void StartFastClock()
    {
        if (_fastClockActive) return;
        try
        {
            _previousTimeScale = Time.timeScale;
            _fastClockStartedAt = Time.realtimeSinceStartup;
            Time.timeScale = StartupTimeScale;
            _fastClockActive = true;
            _log?.LogInfo($"[FmAgent] skip-intro fast clock ON (x{StartupTimeScale:0})");
        }
        catch { }
    }

    private static void StopFastClock(string reason)
    {
        if (!_fastClockActive) return;
        _fastClockActive = false;
        try
        {
            var elapsed = Time.realtimeSinceStartup - _fastClockStartedAt;
            Time.timeScale = _previousTimeScale > 0f ? _previousTimeScale : 1f;
            _log?.LogInfo($"[FmAgent] skip-intro fast clock OFF ({reason}, {elapsed:0.00}s real)");
        }
        catch { }
    }
}
