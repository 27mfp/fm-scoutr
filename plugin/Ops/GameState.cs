using System;
using System.Collections.Generic;
using System.Linq;
using UnityEngine;

namespace FmAgent;

/// <summary>
/// The bridge's <c>game_state</c> op: where the game is, read without changing anything.
///
/// <c>phase</c> is one of <c>in_game</c> (the continue module is active in the main game scene),
/// <c>in_match</c> (a match screen is open: loading, team news, team talk, line-ups or the match
/// itself, where the continue module is not active and the menu's handler still answers),
/// <c>main_menu</c> (the menu's load handler is registered and no career is open), or
/// <c>not_ready</c> (neither: the game is booting, loading a career, or between scenes). In game
/// it adds the continue flow state, read from the module's field — the read <c>game_continue</c>
/// does before it dispatches, without the dispatch. At the menu it says whether the last-save
/// record is reachable, which is what <c>load_last_save</c> needs. <c>open_panels</c> lists the
/// loaded <c>PanelID</c> assets the panel manager reports as open.
/// </summary>
internal static class GameState
{
    /// <summary>The panels that only open on match day, from the loading screen to the result.</summary>
    private static readonly string[] MatchPanels =
    {
        "MatchLoadingScreen", "TeamNewsPanel", "TeamTalkPanel", "TeamLineupPanel",
        "OverviewPrototype", "InstantResultPanel", "MatchPreferencesCard",
    };

    public static object Capture()
    {
        var reply = new Dictionary<string, object>();
        string phase;
        var panels = OpenPanels();
        var matchPanel = MatchPanels.FirstOrDefault(panels.Contains);
        var module = Continue.FindModule();
        if (module != null)
        {
            phase = "in_game";
            var (state, value) = Continue.ReadFlowState(module);
            reply["flow_state"] = state;
            reply["flow_state_value"] = value;
            reply["is_processing"] = Safe(() => (bool?)module.IsProcessing);
            // Live-match check for fail-closed write guards (#52): true if any match panel is open
            // or a bound IsLiveMatch node reports true; false when the main continue module is
            // active in a loaded career outside a match.
            var boundLive = BoundIsLiveMatch();
            reply["is_live_match"] = (boundLive == true) || matchPanel != null;
        }
        else if (matchPanel != null)
        {
            // checked before the menu: during a match the menu's load handler still reports ready
            phase = "in_match";
            reply["match_panel"] = matchPanel;
            reply["is_live_match"] = true;
        }
        else if (LoadCareer.MenuReady(out var lastSave))
        {
            phase = "main_menu";
            reply["last_save_loadable"] = lastSave;
            reply["is_live_match"] = null;
        }
        else
        {
            phase = "not_ready";
            reply["is_live_match"] = null;
        }
        reply["phase"] = phase;
        reply["open_panels"] = panels;
        return reply;
    }

    /// <summary>
    /// Reads any bound <c>IsLiveMatch</c> boolean from <c>SI.Bindable.Bindings.RootNode</c>
    /// (for example <c>Team.NextFixture.IsLiveMatch</c>) without opening channels (#52).
    /// Returns null if no such node is currently bound.
    /// </summary>
    private static bool? BoundIsLiveMatch()
    {
        try
        {
            var root = Inbox.BindingsInstance()?.RootNode;
            if (root == null) return null;
            var pending = new Stack<SI.Bindable.IReadOnlyNode>();
            if (root.FirstChild is { } first) pending.Push(first);
            var visited = 0;
            bool? seen = null;
            for (; pending.Count > 0 && visited < 20000; visited++)
            {
                var node = pending.Pop();
                if (node.NextSibling is { } sibling) pending.Push(sibling);
                var name = node.Name;
                if (name?.StartsWith("FmAgent", StringComparison.Ordinal) == true) continue;
                if (node.FirstChild is { } child) pending.Push(child);
                if (string.Equals(name, "IsLiveMatch", StringComparison.OrdinalIgnoreCase))
                {
                    var text = Safe(() => node.Value?.AsString());
                    if (bool.TryParse(text, out var flag))
                    {
                        if (flag) return true;
                        seen = false;
                    }
                }
            }
            return seen;
        }
        catch
        {
            return null;
        }
    }

    internal static List<string> OpenPanels()
    {
        var open = new List<string>();
        try
        {
            if (!SI.Bindable.PanelManager.Exists())
            {
                return open;
            }
            var manager = SI.Bindable.PanelManager.Instance;
            foreach (var id in Resources.FindObjectsOfTypeAll<SI.Bindable.PanelID>())
            {
                if (id == null) continue;
                try
                {
                    if (manager.IsOpen(id.ID)) open.Add(id.name);
                }
                catch
                {
                    // a panel id the manager will not answer for is not reported open
                }
            }
        }
        catch
        {
            // no panel manager yet (booting): no panels are open
        }
        open.Sort(StringComparer.Ordinal);
        return open.Distinct().ToList();
    }

    private static T Safe<T>(Func<T> read)
    {
        try { return read(); } catch { return default; }
    }
}
