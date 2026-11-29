using System;
using System.Collections.Generic;
using System.Reflection;
using FM.UI;
using SI.Core;

namespace FmAgent;

/// <summary>
/// The bridge's <c>save_game</c> op: the game's own "Guardar" (save, not "save as"), without a
/// click or Ctrl+S.
///
/// The write path in this build is narrow (resolved from the interop projection, 2026-11-29):
/// <c>SaveGameHandlerModule.DoSaveGame</c> is <c>static void DoSaveGame(SI.Core.Record)</c> — the
/// record is the save descriptor, which only the game's own save event carries — and
/// <c>GlobalGameModule.SaveBeforeQuitting()</c> is the one save trigger that needs no record.
/// So the op asks the game to save through that zero-argument path and reports the boolean the
/// game returned; only if that module is unreachable does it fall back to the static method with
/// a null record, and it says so.
///
/// The bytes land after the call returns, so the reply never claims the file is written:
/// <c>saves_list</c> and the file's mtime are the confirmation.
/// </summary>
internal static class SaveGame
{
    public static object Run()
    {
        // A save needs an open career. The continue module is the game's own "a career is running"
        // flag, and LoadCareer reads the same one to refuse the opposite way.
        if (Continue.FindModule() == null)
        {
            throw new InvalidOperationException(
                "no career is open (the continue module is not active): there is nothing to save — " +
                "load a career from the main menu first (fm_load_career)");
        }

        // The save module's own gate: false means the game is mid-action and would refuse too.
        var handler = Find<SaveGameHandlerModule>();
        var canSave = handler == null ? null : Continue.ModuleProperty(handler, "m_canSave") as bool?;
        if (canSave == false)
        {
            throw new InvalidOperationException(
                "the game's save module reports m_canSave=false: it would refuse a save right now " +
                "(a match or a blocking dialog is running)");
        }

        var global = Find<GlobalGameModule>();
        if (global != null)
        {
            var method = typeof(GlobalGameModule).GetMethod(
                "SaveBeforeQuitting",
                BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance);
            if (method != null)
            {
                object returned;
                try
                {
                    returned = method.Invoke(global, Array.Empty<object>());
                }
                catch (Exception error)
                {
                    throw new InvalidOperationException(
                        "SaveBeforeQuitting failed: " + Plugin.Describe(Unwrap(error)));
                }
                return new Dictionary<string, object>
                {
                    ["dispatched"] = true,
                    ["via"] = "GlobalGameModule.SaveBeforeQuitting",
                    ["returned"] = returned?.ToString() ?? "null",
                    ["verified"] = false,
                    ["note"] = "the game writes the save after this call returns; the file's mtime and " +
                               "saves_list are what confirm it, not this reply",
                };
            }
        }

        // Fallback: the static writer, with the null record the menu would never pass. It is here
        // because a build that moved SaveBeforeQuitting still exposes this; the reply is explicit.
        var writer = typeof(SaveGameHandlerModule).GetMethod(
            "DoSaveGame",
            BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Static);
        if (writer == null)
        {
            throw new InvalidOperationException(
                "neither GlobalGameModule.SaveBeforeQuitting nor SaveGameHandlerModule.DoSaveGame " +
                "exists in this build, so there is no managed save entry point to call");
        }
        try
        {
            writer.Invoke(null, new object[] { null });
        }
        catch (Exception error)
        {
            throw new InvalidOperationException(
                "DoSaveGame(null) failed: " + Plugin.Describe(Unwrap(error)));
        }
        return new Dictionary<string, object>
        {
            ["dispatched"] = true,
            ["via"] = "SaveGameHandlerModule.DoSaveGame",
            ["parameters"] = "saveRecord=null",
            ["verified"] = false,
            ["note"] = "the save writer was called with no record because the zero-argument trigger " +
                       "was unreachable; a game that needs the record will have refused it — check the " +
                       "file's mtime before trusting this",
        };
    }

    /// <summary>
    /// One module through the same three ladders LoadCareer uses, so both resolve alike: the
    /// subsystem registry, the Unity object search, then the <see cref="GameModules"/> registry.
    /// </summary>
    private static T Find<T>() where T : UnityEngine.Object
    {
        try
        {
            var module = GameSubsystems.Get<T>();
            if (module != null)
            {
                return module;
            }
        }
        catch (Exception error)
        {
            Log(typeof(T).Name + " via GameSubsystems.Get: " + error.Message);
        }

        try
        {
            foreach (var candidate in UnityEngine.Resources.FindObjectsOfTypeAll<T>())
            {
                if (candidate != null)
                {
                    return candidate;
                }
            }
        }
        catch (Exception error)
        {
            Log(typeof(T).Name + " via FindObjectsOfTypeAll: " + error.Message);
        }

        try
        {
            var registry = GameSubsystems.Get<GameModules>();
            if (registry != null)
            {
                var module = registry.Get<T>();
                if (module != null)
                {
                    return module;
                }
            }
        }
        catch (Exception error)
        {
            Log(typeof(T).Name + " via GameModules: " + error.Message);
        }

        return null;
    }

    private static Exception Unwrap(Exception error) =>
        error is TargetInvocationException invocation && invocation.InnerException != null
            ? invocation.InnerException
            : error;

    private static void Log(string message)
    {
        try { Plugin.Instance?.Log.LogInfo("[FmAgent] save-game: " + message); } catch { }
    }
}
