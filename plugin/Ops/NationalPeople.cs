using System;
using System.Collections.Generic;
using Il2CppInterop.Runtime.InteropTypes;
using SI.Bindable;
using SI.Bindable.Events;
using SI.Core;
using UnityEngine;
using UnityEngine.UIElements;

namespace FmAgent;

/// <summary>Read references attached to rendered national-player controls. The number in
/// &lt;link="0"&gt; is a local link index, not a person id. Never click it or look up a name.</summary>
internal static class NationalPeople
{
    internal static bool IsActive(List<string> open) =>
        Array.Exists(NationalNameScope.Layouts, layout => open.Contains(layout.Panel));

    internal static (bool Complete, int Observed, int Unresolved) Read(string filter, Action<string, string> add,
        List<string> open = null, Action<string> unresolvedPath = null)
    {
        var complete = true;
        var observed = 0;
        var unresolved = 0;
        open ??= GameState.OpenPanels();
        // An overlapping pool and squad is an ambiguous transition, not two proven lists.
        if (Array.TrueForAll(NationalNameScope.Layouts, layout => open.Contains(layout.Panel)))
            return (false, 0, 0);
        foreach (var layout in NationalNameScope.Layouts)
        {
            if (!open.Contains(layout.Panel)) continue;
            var source = layout.Panel + "." + layout.Anchor + "." + layout.Table + "." + layout.Template;
            if (!string.IsNullOrEmpty(filter) && source.IndexOf(filter, StringComparison.OrdinalIgnoreCase) < 0)
                continue;
            var tables = new List<string>();
            var tableScan = UiControl.VisitMatches(null, layout.Table, "StreamedTable", null, 128, (table, path) =>
            {
                // A generic ListViewFrame is shared with other reports; the table must
                // belong to the national owner before its player bindings are evidence.
                if (UiControl.Shown(table) && Under(table, layout.Anchor)) tables.Add(path);
            });
            if (!tableScan.Complete || tables.Count != 1) { complete = false; continue; }
            var previous = observed;
            var scan = UiControl.VisitMatches(null, "primary-text", "SIText", tables[0], 1024, (cell, path) =>
            {
                if (!UiControl.Shown(cell)) return;
                var chain = new List<VisualElement>();
                for (var v = cell; v != null && chain.Count < 64; v = v.hierarchy.parent)
                {
                    if (v.name == layout.Table) break;
                    chain.Add(v);
                }
                var names = chain.ConvertAll(v => v.name);
                var scope = layout.CellScope(names);
                if (scope < 0 || names.Contains("ClubLink")) return;
                observed++;
                var candidates = new NationalNameScope.Identity();
                try
                {
                    // Only this name control and its wrappers, never a row sibling, the
                    // entire table's source, or a cache of people from other screens.
                    for (var k = 0; k <= scope; k++) CollectControl(chain[k], candidates);
                    // The title and its ShowPerson binding can be sibling children of the
                    // same player template. Never leave that template to inspect a neighbour.
                    CollectShowPerson(chain[names.IndexOf(layout.Template)], candidates);
                }
                catch { candidates.Incomplete = true; }
                if (candidates.Value is { } id) add(id, source);
                else { unresolved++; complete = false; unresolvedPath?.Invoke(path); }
            });
            complete &= scan.Complete && observed != previous;
        }
        return (complete, observed, unresolved);
    }

    private static bool Under(VisualElement el, string anchor)
    {
        var depth = 0;
        for (var v = el.hierarchy.parent; v != null && depth++ < 64; v = v.hierarchy.parent)
            if (v.name == anchor) return true;
        return false;
    }

    private static void CollectShowPerson(VisualElement template, NationalNameScope.Identity ids)
    {
        const int maxNodes = 96;
        var pending = new Stack<(VisualElement Element, bool InShowPerson)>();
        pending.Push((template, false));
        var visited = 0;
        while (pending.Count > 0)
        {
            if (++visited > maxNodes) { ids.Incomplete = true; return; }
            var (el, inside) = pending.Pop();
            if (el.name is "NationLink" or "ClubLink" or "column-headers") continue;
            inside |= el.name == "ShowPerson";
            if (inside && UiControl.Shown(el)) CollectControl(el, ids);
            var hierarchy = el.hierarchy;
            if (hierarchy.childCount > maxNodes - visited - pending.Count) { ids.Incomplete = true; return; }
            for (int i = hierarchy.childCount - 1; i >= 0; i--)
                if (hierarchy.ElementAt(i) is { } child) pending.Push((child, inside));
        }
    }

    private static void CollectControl(VisualElement el, NationalNameScope.Identity ids)
    {
        // Both sources are part of the read-only UI binding interface already used by
        // ui_bindings. Only resolve typed person references, not other game properties.
        if (el.TryCast<BindingRoot>()?.m_core?.ValueProperties is { } props)
        {
            var it = props.GetEnumerator();
            var n = 0;
            while (it.MoveNext())
            {
                if (++n > 32) { ids.Incomplete = true; break; }
                Collect(it.Current?.Value?.TypedValue, ids);
            }
        }
        if (el.TryCast<SIButton>()?.Events is not { } events) return;
        var bindings = Inbox.BindingsInstance();
        if (bindings == null) { ids.Incomplete = true; return; }
        if (events.Count > 16) { ids.Incomplete = true; return; }
        for (var i = 0; i < events.Count; i++)
        {
            var ctx = events[i];
            if (ctx == null) continue;
            var key = ctx.SourceKey;
            if (bindings.TryGetNode(ref key, out var src))
                Collect(src?.TryCast<Bindings.Node>()?.Value, ids);
            var data = ctx.m_bindingData;
            if (data == null) continue;
            if (data.Count > 24) { ids.Incomplete = true; return; }
            for (var j = 0; j < data.Count; j++)
            {
                var boundKey = data[j].key;
                if (bindings.TryGetNode(ref boundKey, out var value))
                    Collect(value?.TryCast<Bindings.Node>()?.Value, ids);
            }
        }
    }

    private static void Collect(TypedValue value, NationalNameScope.Identity ids)
    {
        var remaining = 96;
        Read(value, 0);
        // Some controls wrap their typed payload in a record. Inspect only this rendered
        // name control's bindings; scalar link indices or names are never person identities.
        void Read(TypedValue cell, int depth)
        {
            if (cell == null || cell.IsNull) return;
            var raw = Inbox.Raw(cell);
            if (raw?.TryCast<FM.UI.PersonReference>() is { } direct)
            {
                ids.Add(direct.GetPersistentIdentity());
                return;
            }
            if (raw?.TryCast<Record>() is not { } record) return;
            if (depth >= 3) { ids.Incomplete = true; return; }
            var keys = record.Keys.GetEnumerator();
            while (keys.MoveNext())
            {
                if (remaining-- <= 0) { ids.Incomplete = true; break; }
                if (record.TryGetValue(keys.Current, out var entry)) Read(entry, depth + 1);
            }
        }
    }
}
