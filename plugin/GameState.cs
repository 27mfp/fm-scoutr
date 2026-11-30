using System;
using System.Collections.Generic;
using System.Linq;
using UnityEngine;

namespace FmAgent;

/// <summary>
/// The bridge's <c>game_state</c> op: where the game is, read without changing anything.
///
/// <c>phase</c> is one of <c>in_game</c> (the continue module is active in the main game scene),
/// <c>main_menu</c> (the menu's load handler is registered and no career is open), or
/// <c>not_ready</c> (neither: the game is booting, loading a career, or between scenes). In game
/// it adds the continue flow state, read from the module's field — the read <c>game_continue</c>
/// does before it dispatches, without the dispatch. At the menu it says whether the last-save
/// record is reachable, which is what <c>load_last_save</c> needs. <c>open_panels</c> lists the
/// loaded <c>PanelID</c> assets the panel manager reports as open.
/// </summary>
internal static class GameState
{
    public static object Capture()
    {
        var reply = new Dictionary<string, object>();
        string phase;
        var module = Continue.FindModule();
        if (module != null)
        {
            phase = "in_game";
            var (state, value) = Continue.ReadFlowState(module);
            reply["flow_state"] = state;
            reply["flow_state_value"] = value;
            reply["is_processing"] = Safe(() => (bool?)module.IsProcessing);
        }
        else if (LoadCareer.MenuReady(out var lastSave))
        {
            phase = "main_menu";
            reply["last_save_loadable"] = lastSave;
        }
        else
        {
            phase = "not_ready";
        }
        reply["phase"] = phase;
        reply["open_panels"] = OpenPanels();
        return reply;
    }

    private static List<string> OpenPanels()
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
