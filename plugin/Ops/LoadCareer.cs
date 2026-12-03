using System;
using System.Collections.Generic;
using System.IO;
using System.Text.RegularExpressions;
using System.Reflection;
using System.Threading.Tasks;
using FM.GamePlugin;
using FM.UI;
using SI.Bindable;
using SI.Core;
using Il2CppInterop.Runtime.InteropTypes;
using UnityEngine;

namespace FmAgent;

/// <summary>
/// The bridge's <c>load_last_save</c> op: load the career the main menu offers as the most
/// recent one — the same act the "Carregar Carreira Mais Recente" panel performs, without a
/// click. It calls <see cref="LoadGameHandlerModule.StartLoadingSave"/> with the record the
/// game's own bindings delivered at boot (<c>m_loadGameDataRecord</c>), which the panel would
/// have passed along.
///
/// The preflight is game_continue's inverted: with an active in-game continue module a career is
/// already loaded and the op refuses rather than discarding a running session. The load itself
/// runs in the game over tens of seconds, so the reply reports the dispatch and points the
/// caller at <c>game_continue</c> for the poll — it never claims the world is open before it is.
/// The signatures came from this install's IL2CPP metadata (REA, 2026-11-29, issue #19).
/// </summary>
internal static class LoadCareer
{
    private const int MaxFrames = 600;
    private const int JobTimeoutMs = 10000;
    private const int MaxWalkNodes = 2048;
    private const int MaxWalkDepth = 32;

    private sealed class Job
    {
        public TaskCompletionSource<object> Completion;
        public long StartedAt;
        public int Frames;
        public Exception Error;
        public object Reply;
        public string Experiment;
    }

    private static Job _job;

    public static Task<object> Begin(string experiment)
    {
        if (_job != null)
        {
            var age = Environment.TickCount64 - _job.StartedAt;
            if (age < JobTimeoutMs)
            {
                throw new InvalidOperationException("another career-load request is still running");
            }
            _job = null;
        }
        var job = new Job
        {
            Completion = new TaskCompletionSource<object>(TaskCreationOptions.RunContinuationsAsynchronously),
            StartedAt = Environment.TickCount64,
            Experiment = experiment,
        };
        _job = job;
        return job.Completion.Task;
    }

    /// <summary>Runs the whole op in one tick: it is one preflight read plus one dispatch.</summary>
    public static void Tick()
    {
        var job = _job;
        if (job == null) return;
        try
        {
            job.Frames++;
            if (Environment.TickCount64 - job.StartedAt > JobTimeoutMs)
            {
                Fail(job, new TimeoutException("the career-load request did not finish in time"));
                return;
            }
            job.Reply = Run(job);
            _job = null;
            job.Completion.TrySetResult(job.Reply);
        }
        catch (Exception error)
        {
            Fail(job, error);
        }
    }

    private static object Run(Job job)
    {
        // Inverse of game_continue's preflight: an active, in-scene module means a career is live.
        var continueModule = Continue.FindModule();
        if (continueModule != null)
        {
            throw new InvalidOperationException(
                "a career is already loaded (the continue module is active); use game_continue to advance it, " +
                "or save and quit before loading another one");
        }

        // First: the module instance through the subsystem registry (upstream's static Get<T>),
        // whose m_loadGameDataRecord carries the record the bindings delivered at the menu.
        var handler = FindLoadHandler();
        if (handler != null)
        {
            var lastSaveRecord = Continue.ModuleProperty(handler, "m_loadGameDataRecord");
            SI.Core.Record typed = null;
            try
            {
                typed = lastSaveRecord == null ? null : ((Il2CppObjectBase)lastSaveRecord).TryCast<SI.Core.Record>();
            }
            catch
            {
                typed = null;
            }
            // The module's field is assigned from its binding delivery, so when it is still null
            // the record can be read from the node itself — the same value one step earlier.
            var via = "StartLoadingSave";
            if (typed == null)
            {
                typed = ReadBoundRecord(handler);
                via = "StartLoadingSave with the record from m_bindingKey";
            }
            if (typed == null)
            {
                // Last route before refusing: the record the module's own binding delivery
                // carries, found by name in the tree. The instance is the part the tree cannot
                // give and the node is the part the instance has not received yet, so together
                // they are the menu's own pair.
                typed = FindLastSaveRecord(out var seenInTree);
                via = "StartLoadingSave with the record from the bindings tree";
                if (typed == null)
                {
                    throw new InvalidOperationException(
                        "the load handler was found but no last-save record is reachable: " +
                        "m_loadGameDataRecord and m_bindingKey are empty and the tree holds none" +
                        (seenInTree.Count > 0 ? "; save-related nodes seen: " + string.Join("; ", seenInTree) : "") +
                        "; " + DiagnosticMap());
                }
            }
            if (job.Experiment != null)
            {
                typed = ExperimentRecord(typed, job.Experiment);
                via = "StartLoadingSave with an explicit local experiment save";
            }
            var saveName = Inbox.RecordScalar(typed, "SelectedFileName");
            try
            {
                handler.StartLoadingSave(typed);
            }
            catch (Exception error)
            {
                throw new InvalidOperationException("StartLoadingSave failed: " + Plugin.Describe(error));
            }
            return new Dictionary<string, object>
            {
                ["dispatched"] = true,
                ["via"] = via,
                ["save_path"] = LastSavePath(),
                ["save_name"] = saveName,
                ["note"] = "the load runs in the game over tens of seconds; poll game_state until " +
                           "phase is in_game (it reads the state without continuing the game)",
            };
        }

        // Without the menu's load handler there is nothing that is known to load: an earlier
        // fallback sent EventFmxLoadGame with the last-save record, answered dispatched and left
        // the menu where it was (2026-11-30, while the menu was still building). Refuse instead,
        // so a caller retries once game_state reports main_menu.
        throw new InvalidOperationException(
            "the main menu is not ready to load yet (its load handler is not registered); poll game_state " +
            "until phase is main_menu, then retry; " + DiagnosticMap());
    }

    /// <summary>Fill the fields the game's local load browser sets on a selected file.</summary>
    private static SI.Core.Record ExperimentRecord(SI.Core.Record template, string name)
    {
        if (!Regex.IsMatch(name, @"\Ascoutr-experiment-[0-9a-f]{12}\z", RegexOptions.CultureInvariant))
        {
            throw new InvalidOperationException("expected the name of a prepared Scoutr experiment save");
        }
        var games = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments),
            "Sports Interactive", "Football Manager 27", "games");
        if (!File.Exists(Path.Combine(games, name + ".fm")))
        {
            throw new InvalidOperationException("the experiment save is missing from the local games directory");
        }

        var record = new SI.Core.Record();
        var keys = template.Keys.GetEnumerator();
        while (keys.MoveNext())
        {
            var key = keys.Current;
            record[key] = TypedValue.CreateCopyFrom(template[key]);
        }
        record[Inbox.PropertyId("SelectedFileName")] = TypedValue.Create(name);
        record[Inbox.PropertyId("SelectedFolderName")] = TypedValue.Create("");
        record[Inbox.PropertyId("SelectedFileType")] = TypedValue.Create(".fm");
        record[Inbox.PropertyId("SelectedSaveMethod")] = TypedValue.Create(0);
        record[Inbox.PropertyId("SelectedLoadScope")] = TypedValue.Create(0);
        return record;
    }

    /// <summary>
    /// The menu map: which save-related Unity objects exist right now and what their fields
    /// hold, so the next pass starts from observations instead of ladders.
    /// </summary>
    private static string DiagnosticMap()
    {
        var map = new List<string>();
        try
        {
            var handlers = Resources.FindObjectsOfTypeAll<FileBrowserHandler>();
            map.Add("FileBrowserHandler x" + handlers.Length);
            foreach (var handler in handlers)
            {
                if (handler == null) continue;
                try
                {
                    map.Add("FileBrowserHandler(path=" + (handler.LastSavePath ?? "null") +
                            ", state=" + handler.State + ")");
                }
                catch (Exception error)
                {
                    map.Add("FileBrowserHandler read failed: " + error.GetType().Name);
                }
                break;
            }
        }
        catch (Exception error)
        {
            map.Add("FileBrowserHandler search threw: " + error.GetType().Name);
        }
        try
        {
            var modules = Resources.FindObjectsOfTypeAll<GameModules>();
            map.Add("GameModules x" + modules.Length);
        }
        catch (Exception error)
        {
            map.Add("GameModules search threw: " + error.GetType().Name);
        }
        try
        {
            var panels = Resources.FindObjectsOfTypeAll<FM.UI.GameWorldPanel>();
            map.Add("GameWorldPanel x" + panels.Length);
        }
        catch (Exception error)
        {
            map.Add("GameWorldPanel search threw: " + error.GetType().Name);
        }
        try
        {
            map.Add("LoadGameHandlerModule x" + Resources.FindObjectsOfTypeAll<LoadGameHandlerModule>().Length);
        }
        catch (Exception error)
        {
            map.Add("LoadGameHandlerModule search threw: " + error.GetType().Name);
        }
        try
        {
            map.Add("ContinueManagerModule x" + Resources.FindObjectsOfTypeAll<ContinueManagerModule>().Length);
        }
        catch (Exception error)
        {
            map.Add("ContinueManagerModule search threw: " + error.GetType().Name);
        }
        try
        {
            map.Add("SaveGameHandlerModule x" + Resources.FindObjectsOfTypeAll<SaveGameHandlerModule>().Length);
        }
        catch (Exception error)
        {
            map.Add("SaveGameHandlerModule search threw: " + error.GetType().Name);
        }
        map.Add("subsystems: LoadGameHandlerModule=" + Reachable<LoadGameHandlerModule>() +
                ", GameModules=" + Reachable<GameModules>());
        return "menu map: " + string.Join(", ", map);
    }

    /// <summary>Whether the subsystem registry answers for one module right now.</summary>
    private static string Reachable<T>() where T : UnityEngine.Object
    {
        try
        {
            return GameSubsystems.Get<T>() == null ? "null" : "found";
        }
        catch (Exception error)
        {
            return "threw " + error.GetType().Name;
        }
    }

    /// <summary>
    /// A bounded walk of the bindings tree for the last-save record: the node the module's
    /// OnLastSave subscribes to. Every save-related node name is collected either way, so a
    /// miss reports the map instead of a bare null.
    /// </summary>
    private static SI.Core.Record FindLastSaveRecord(out List<string> seen)
    {
        seen = new List<string>();
        Bindings bindings;
        try
        {
            bindings = Inbox.BindingsInstance();
        }
        catch (Exception error)
        {
            throw new InvalidOperationException(
                "the bindings tree is unavailable: " + error.Message + "; " + DiagnosticMap());
        }

        var root = bindings.RootNode;
        if (root == null)
        {
            throw new InvalidOperationException("the binding tree is unavailable");
        }

        SI.Core.Record found = null;
        var queue = new Queue<(IReadOnlyNode Node, int Depth)>();
        queue.Enqueue((root, 0));
        var visited = 0;
        while (queue.Count > 0 && visited < MaxWalkNodes && found == null)
        {
            var (node, depth) = queue.Dequeue();
            visited++;
            if (node == null)
            {
                continue;
            }

            string name;
            try { name = node.Name; } catch { continue; }
            if (string.IsNullOrEmpty(name) || name.StartsWith("FmAgentInbox", StringComparison.Ordinal))
            {
                continue;
            }

            if (name.IndexOf("Save", StringComparison.OrdinalIgnoreCase) >= 0)
            {
                TypedValue value = null;
                try { value = node.Value; } catch { }
                var raw = Inbox.Raw(value);
                SI.Core.Record record = null;
                try { record = raw?.TryCast<SI.Core.Record>(); } catch { }
                var describe = raw == null
                    ? (value == null || value.IsNull ? "null" : value.DataType?.FullName ?? "?")
                    : raw.GetIl2CppType().FullName;
                var entry = name + " (" + describe + ")";
                if (seen.Count < 40)
                {
                    seen.Add(entry);
                }
                if (record != null)
                {
                    found = record;
                }
            }

            if (depth >= 32)
            {
                continue;
            }
            IReadOnlyNode child;
            try { child = node.FirstChild; } catch { continue; }
            while (child != null && queue.Count < MaxWalkNodes * 2)
            {
                queue.Enqueue((child, depth + 1));
                try { child = child.NextSibling; } catch { break; }
            }
        }
        return found;
    }

    /// <summary>
    /// The last-save record as the module's own bindings key holds it. OnLastSave gets the same
    /// value through this node, so reading it here is the delivery one step earlier; the key
    /// lives in <c>m_bindingKey</c> and a zero key means the menu has not bound it yet.
    /// </summary>
    private static SI.Core.Record ReadBoundRecord(LoadGameHandlerModule handler)
    {
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;
        object boxed;
        try
        {
            var field = typeof(LoadGameHandlerModule).GetField("m_bindingKey", flags);
            if (field == null)
            {
                Log("the load module declares no m_bindingKey");
                return null;
            }
            boxed = field.GetValue(handler);
        }
        catch (Exception error)
        {
            Log("m_bindingKey read failed: " + error.Message);
            return null;
        }
        if (boxed is not Bindings.Key key)
        {
            Log("m_bindingKey is not a Bindings.Key (" + (boxed?.GetType().FullName ?? "null") + ")");
            return null;
        }
        try
        {
            var bindings = Inbox.BindingsInstance();
            if (bindings == null)
            {
                return null;
            }
            var value = bindings.Get(ref key);
            if (value == null || value.IsNull)
            {
                return null;
            }
            return Inbox.Raw(value)?.TryCast<SI.Core.Record>();
        }
        catch (Exception error)
        {
            Log("the bound record could not be read: " + error.Message);
            return null;
        }
    }

    /// <summary>
    /// Whether the main menu can take a load now: its load handler is registered and no career is
    /// open. <paramref name="lastSave"/> says whether the last-save record is reachable by any of
    /// the routes <see cref="Run"/> uses. Read-only.
    /// </summary>
    internal static bool MenuReady(out bool lastSave)
    {
        lastSave = false;
        LoadGameHandlerModule handler;
        // No m_modules walk here: game_state polls this while the game starts, and enumerating the
        // half-built module list then read freed memory and killed the process (an access
        // violation, which no catch stops; live 2026-11-30, cold start).
        try { handler = FindLoadHandler(walkModules: false); } catch { return false; }
        if (handler == null)
        {
            return false;
        }
        try
        {
            lastSave = Continue.ModuleProperty(handler, "m_loadGameDataRecord") != null
                       || ReadBoundRecord(handler) != null
                       || FindLastSaveRecord(out _) != null;
        }
        catch
        {
            lastSave = false;
        }
        return true;
    }

    private static LoadGameHandlerModule FindLoadHandler(bool walkModules = true)
    {
        // The subsystem registry is a static map (upstream's Get<T>() works on the type alone).
        LoadGameHandlerModule handler = null;
        try
        {
            handler = SI.Core.GameSubsystems.Get<LoadGameHandlerModule>();
        }
        catch (Exception error)
        {
            Log("GameSubsystems.Get<LoadGameHandlerModule>: " + error.Message);
        }
        if (handler != null)
        {
            return handler;
        }

        // The handler is a ScriptableObject, so the Unity object search finds the live instance
        // even when the subsystem map has not registered it yet (the menu's own module is created
        // before the registry answers). LoadCareer's registry ladders can all miss this one.
        try
        {
            foreach (var candidate in Resources.FindObjectsOfTypeAll<LoadGameHandlerModule>())
            {
                if (candidate != null)
                {
                    return candidate;
                }
            }
        }
        catch (Exception error)
        {
            Log("LoadGameHandlerModule search: " + error.Message);
        }

        // The module registry needs its instance; the modules are not Unity objects, so the
        // FindObjectsOfTypeAll route used for the continue module finds nothing here. The
        // ladders: the registry itself may be a subsystem, and the game-world panel holds it
        // too (INBOX-PLAN §5: GameWorldPanel.m_gameModules).
        GameModules registry = null;
        try
        {
            registry = SI.Core.GameSubsystems.Get<GameModules>();
        }
        catch (Exception error)
        {
            Log("GameSubsystems.Get<GameModules>: " + error.Message);
        }
        if (registry == null)
        {
            try
            {
                foreach (var panel in Resources.FindObjectsOfTypeAll<FM.UI.GameWorldPanel>())
                {
                    if (panel == null) continue;
                    var held = Continue.ModuleProperty(panel, "m_gameModules");
                    var casted = held == null ? null : ((Il2CppObjectBase)held).TryCast<GameModules>();
                    if (casted != null)
                    {
                        registry = casted;
                        Log("m_gameModules found via GameWorldPanel");
                        break;
                    }
                }
            }
            catch (Exception error)
            {
                Log("panel search: " + error.Message);
            }
        }
        if (registry == null)
        {
            try
            {
                foreach (var candidate in Resources.FindObjectsOfTypeAll<GameModules>())
                {
                    if (candidate != null)
                    {
                        registry = candidate;
                        break;
                    }
                }
            }
            catch (Exception error)
            {
                Log("registry search: " + error.Message);
            }
        }
        if (registry != null)
        {
            try
            {
                handler = registry.Get<LoadGameHandlerModule>();
                if (handler != null)
                {
                    return handler;
                }
            }
            catch (Exception error)
            {
                Log("Get<LoadGameHandlerModule>: " + error.Message);
            }

            if (!walkModules)
            {
                return null;
            }
            try
            {
                var modules = Continue.ModuleProperty(registry, "m_modules");
                var enumerable = modules == null
                    ? null
                    : ((Il2CppObjectBase)modules).TryCast<Il2CppSystem.Collections.IEnumerable>();
                if (enumerable != null)
                {
                    var enumerator = enumerable.GetEnumerator();
                    var visited = 0;
                    while (enumerator.MoveNext() && visited < 128)
                    {
                        visited++;
                        var current = enumerator.Current;
                        if (current == null) continue;
                        if (current.GetIl2CppType().Name == "LoadGameHandlerModule")
                        {
                            return current.TryCast<LoadGameHandlerModule>();
                        }
                    }
                }
            }
            catch (Exception error)
            {
                Log("m_modules walk: " + error.Message);
            }
        }
        return null;
    }

    private static void Log(string message)
    {
        try { Plugin.Instance?.Log.LogInfo("[FmAgent] load-career: " + message); } catch { }
    }

    /// <summary>The last save's path, as the game's own file browser recorded it.</summary>
    private static string LastSavePath()
    {
        try
        {
            foreach (var candidate in Resources.FindObjectsOfTypeAll<FileBrowserHandler>())
            {
                if (candidate == null) continue;
                var path = candidate.LastSavePath;
                if (!string.IsNullOrEmpty(path))
                {
                    return path;
                }
            }
        }
        catch
        {
            // The identity is a nice-to-have: the dispatch does not depend on it.
        }
        return null;
    }

    private static void Fail(Job job, Exception error)
    {
        _job = null;
        job.Error = error;
        job.Completion.TrySetException(error);
    }
}
