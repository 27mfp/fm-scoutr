using System;
using System.Collections.Generic;
using System.Linq;
using UnityEngine;
using UnityEngine.UIElements;

namespace FmAgent;

/// <summary>
/// Answers "where is the UI?" without guessing: counts the UI Toolkit roots and the live
/// MonoBehaviour types whose names look like a screen, so a missing panel is a fact and not a hunch.
/// </summary>
internal static class Probe
{
    public static object Capture()
    {
        var documents = Safe(() => Resources.FindObjectsOfTypeAll<UIDocument>().Length, -1);
        var panels = Safe(() => Resources.FindObjectsOfTypeAll<PanelSettings>().Length, -1);

        var histogram = new Dictionary<string, int>();
        var total = 0;
        try
        {
            foreach (var behaviour in Resources.FindObjectsOfTypeAll<MonoBehaviour>())
            {
                if (behaviour == null) continue;
                total++;
                var name = behaviour.GetType().Name;
                if (name.IndexOf("Doc", StringComparison.OrdinalIgnoreCase) < 0 &&
                    name.IndexOf("Screen", StringComparison.OrdinalIgnoreCase) < 0 &&
                    name.IndexOf("Panel", StringComparison.OrdinalIgnoreCase) < 0 &&
                    name.IndexOf("Lattice", StringComparison.OrdinalIgnoreCase) < 0 &&
                    name.IndexOf("UI", StringComparison.OrdinalIgnoreCase) < 0)
                {
                    continue;
                }
                histogram[name] = histogram.TryGetValue(name, out var count) ? count + 1 : 1;
            }
        }
        catch { }

        var top = histogram.OrderByDescending(pair => pair.Value).Take(25)
            .ToDictionary(pair => pair.Key, pair => pair.Value);

        return new Dictionary<string, object>
        {
            ["uidocuments"] = documents,
            ["panelsettings"] = panels,
            ["monobehaviours"] = total,
            ["ui_types"] = top,
        };
    }

    private static int Safe(Func<int> read, int fallback)
    {
        try { return read(); } catch { return fallback; }
    }
}
