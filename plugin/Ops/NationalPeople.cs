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
    private const string ShortlistOwner = "NationalShortlistTool";
    private readonly record struct Surface(string Path, string Kind, VisualElement Element)
    {
        internal bool Inside(Surface parent)
        {
            if (!Path.StartsWith(parent.Path + "/", StringComparison.Ordinal)) return false;
            var depth = 0;
            for (var v = Element.hierarchy.parent; v != null && depth++ < 64; v = v.hierarchy.parent)
                if (v.Pointer == parent.Element.Pointer) return true;
            return false;
        }
    }

    internal static bool IsActive(List<string> open) =>
        open.Contains(ShortlistOwner) || Array.Exists(NationalNameScope.Layouts, layout => open.Contains(layout.Panel));

    internal static (bool Complete, int Observed, int Unresolved) Read(string filter, Action<string, string> add,
        List<string> open = null, Action<string> unresolvedPath = null, List<object> samples = null,
        IDictionary<string, int> embeddedDiagnostics = null)
    {
        var complete = true;
        var observed = 0;
        var unresolved = 0;
        open ??= GameState.OpenPanels();
        // An orphan shortlist or overlapping reports cannot authorise the global
        // binding walk or determine which national list is currently on top.
        if (Array.TrueForAll(NationalNameScope.Layouts, layout => open.Contains(layout.Panel))
            || (open.Contains(ShortlistOwner) && !open.Contains("NationalPoolScreen"))
            || (IsActive(open) && (open.Contains("PlayerSearchReport") || open.Contains("GenericModalDialog"))))
            return (false, 0, 0);
        foreach (var layout in NationalNameScope.Layouts)
        {
            if (!open.Contains(layout.Panel)) continue;
            var tables = new List<Surface>();
            var tableScan = UiControl.VisitMatches(null, layout.Table, "StreamedTable", null, 128, (table, path) =>
            {
                // A generic ListViewFrame is shared with other reports; the table must
                // belong to the national owner before its player bindings are evidence.
                if (UiControl.Shown(table) && Under(table, layout.Anchor))
                    tables.Add(new(path, layout.Table, table));
            });
            if (!tableScan.Complete || tables.Count > 1) { complete = false; continue; }
            var list = tables.Count == 1 ? tables[0] : default;
            var owner = layout.Anchor;
            if (layout.Panel == "NationalPoolScreen")
            {
                var shortlist = Shortlist();
                if (!shortlist.Complete || (open.Contains(ShortlistOwner) && shortlist.List.Path == null))
                { complete = false; continue; }
                if (shortlist.List.Path != null)
                {
                    // The ReportBody overlay leaves the pool mounted. Only the exact
                    // national shortlist in the same document can supersede it.
                    if (list.Path != null && list.Element.Pointer != shortlist.List.Element.Pointer
                        && !shortlist.List.Inside(list)
                        && !(shortlist.Overlay && SameDocument(list.Path, shortlist.List.Path)))
                    { complete = false; continue; }
                    list = shortlist.List;
                    owner = ShortlistOwner;
                }
            }
            if (list.Path == null) { complete = false; continue; }
            var matched = false;
            var cells = new List<(NationalNameScope.Identity Candidate, string Path, string Source)>();
            var labels = new Dictionary<IntPtr, NationalNameScope.Identity>();
            var people = new Dictionary<string, NationalNameScope.Identity>(StringComparer.Ordinal);
            var scan = UiControl.VisitMatches(null, "primary-text", "SIText", list.Path, 1024, (cell, path) =>
            {
                if (!UiControl.Shown(cell)) return;
                var chain = NameChain(cell, list.Element.Pointer);
                if (chain == null) { complete = false; return; }
                var names = chain.ConvertAll(v => v.name);
                if (names.FindIndex(IsPlayerTemplate) != names.FindLastIndex(IsPlayerTemplate))
                { complete = false; return; }
                var cellLayout = layout;
                // #289/#299: only the national shortlist may reuse the squad name template.
                if (owner == ShortlistOwner && names.Contains("player-name-button-template"))
                    cellLayout = layout with { Template = "player-name-button-template" };
                var scope = cellLayout.CellScope(names);
                if (scope < 0 || names.Contains("ClubLink")) return;
                matched = true;
                var source = layout.Panel + "." + owner + "." + list.Kind + "." + cellLayout.Template;
                if (!string.IsNullOrEmpty(filter) && source.IndexOf(filter, StringComparison.OrdinalIgnoreCase) < 0)
                    return;
                observed++;
                var candidates = new NationalNameScope.Identity(samples != null && samples.Count < 3);
                try
                {
                    // Register the template before interop: even a broken duplicate
                    // label invalidates the first candidate for this control.
                    var template = chain[names.IndexOf(cellLayout.Template)];
                    if (!labels.TryAdd(template.Pointer, candidates))
                    {
                        labels[template.Pointer].Reject("duplicate_label");
                        candidates.Reject("duplicate_label");
                    }
                    // Only this name control and its wrappers, never a row sibling, the
                    // entire table's source, or a cache of people from other screens.
                    CollectEmbedded(cell, list.Element.Pointer, template.Pointer, cellLayout.Template, candidates, embeddedDiagnostics);
                    for (var k = 0; k <= scope; k++) CollectControl(chain[k], candidates);
                    // The title and its ShowPerson binding can be sibling children of the
                    // same player template. Never leave that template to inspect a neighbour.
                    CollectShowPerson(template, candidates);
                    // Recycled virtual rows can temporarily bind the same person twice.
                    // Do not let deduplication make a mixed render look complete.
                    if (candidates.Value is { } id && !people.TryAdd(id, candidates))
                    {
                        people[id].Reject("duplicate_person");
                        candidates.Reject("duplicate_person");
                    }
                }
                catch { candidates.Reject("binding_read_failed"); }
                cells.Add((candidates, path, source));
            });
            foreach (var (candidates, path, source) in cells)
            {
                if (candidates.Value is { } id) add(id, source);
                else
                {
                    unresolved++;
                    complete = false;
                    unresolvedPath?.Invoke(path);
                    if (samples != null && samples.Count < 3) samples.Add(candidates.Sample(path));
                }
            }
            complete &= scan.Complete && matched;
        }
        return (complete, observed, unresolved);
    }

    private static bool IsPlayerTemplate(string name) =>
        name is "player-name-button-template" or "player-name-nation-shortlisted-button-template";

    // VisitMatches resolves the path again. A recycled list, broken ancestry or
    // unrelated nested table must not confer ownership on a rendered name.
    private static List<VisualElement> NameChain(VisualElement cell, IntPtr list)
    {
        var chain = new List<VisualElement>();
        try
        {
            for (var v = cell; v != null && chain.Count < 64; v = v.hierarchy.parent)
            {
                if (v.Pointer == list) return chain;
                if (v.GetIl2CppType()?.Name is null or "StreamedTable") return null;
                chain.Add(v);
            }
        }
        catch { return null; }
        return null;
    }

    private static bool SameDocument(string a, string b)
    {
        var slash = a.IndexOf('/');
        return slash > 0 && b.StartsWith(a[..(slash + 1)], StringComparison.Ordinal);
    }

    // Mirror the ownership rule of game_national_pool_read. Nested legacy lists
    // are supported; a separate ReportBody needs the observed table identity.
    private static (bool Complete, Surface List, bool Overlay) Shortlist()
    {
        var roots = new List<(string Path, IntPtr Pointer, bool Overlay)>();
        var scan = UiControl.VisitMatches(null, ShortlistOwner, null, null, 8, (node, path) =>
        {
            if (UiControl.Shown(node)) roots.Add((path, node.Pointer, Under(node, "ReportBody")));
        });
        if (!scan.Complete || roots.Count > 1) return default;
        if (roots.Count == 0) return (true, default, false);

        var root = roots[0];
        var lists = new List<Surface>();
        var streamed = 0;
        var named = false;
        foreach (var kind in new[] { "ListView", "MultiColumnListView", "StreamedTable" })
        {
            var found = UiControl.VisitMatches(null, null, kind, root.Path, 32, (table, path) =>
            {
                if (!UiControl.Shown(table) || !Under(table, ShortlistOwner, root.Pointer)) return;
                lists.Add(new(path, kind, table));
                if (kind == "StreamedTable")
                {
                    streamed++;
                    named = table.name == "playertableshortlist";
                }
            });
            if (!found.Complete) return default;
        }
        // A StreamedTable may wrap its own ListView. An independent sibling
        // is ambiguous: do not merge two lists, even if they share a player.
        if (lists.Count == 0 || (root.Overlay && (streamed != 1 || !named))) return default;
        lists.Sort((a, b) => b.Path.Length.CompareTo(a.Path.Length));
        // A stale path alone does not prove that the rendered list is still
        // inside the streamed table. Check every nested owner by pointer too.
        for (var i = 1; i < lists.Count; i++)
            if (!lists[i - 1].Inside(lists[i])) return default;
        return (true, lists[0], root.Overlay);
    }

    private static bool Under(VisualElement el, string anchor, IntPtr? owner = null)
    {
        var depth = 0;
        for (var v = el.hierarchy.parent; v != null && depth++ < 64; v = v.hierarchy.parent)
            if (v.name == anchor) return owner == null || owner == v.Pointer;
        return false;
    }

    // FM 27.2.1: NavigableLink is not an SIButton. Ask only the rendered
    // primary label for its own link context, never a sibling (e.g. portrait).
    private static void CollectEmbedded(VisualElement cell, IntPtr list, IntPtr template,
        string templateName, NationalNameScope.Identity ids, IDictionary<string, int> diagnostics)
    {
        var link = cell.hierarchy.parent;
        if (link?.GetIl2CppType()?.Name != "NavigableLink") return;

        var reported = diagnostics == null ? null : new HashSet<string>(StringComparer.Ordinal);
        void Note(string code)
        {
            ids.Note(code);
            if (reported?.Add(code) != true) return;
            diagnostics.TryGetValue(code, out var count);
            diagnostics[code] = count + 1;
        }

        void Reject(string code)
        {
            Note(code);
            ids.Reject(code);
        }

        try
        {
            var label = cell.TryCast<SI.Bindable.SIText>();
            if (label == null) { Reject("embedded_label_unavailable"); return; }
            Note("embedded_context");
            if (label.EmbeddedLinkCount != 1) { Reject("embedded_link_count"); return; }
            var values = new Il2CppSystem.Collections.Generic.List<TypedValue>();
            label.GetEmbeddedDataContextValues(values);
            var count = values.Count;
            if (count > 32)
            {
                Note("embedded_budget_exceeded");
                ids.Reject("budget_exceeded");
                return;
            }
            if (count == 0)
            {
                Note("embedded_empty");
                CollectEmbeddedData(label, link.Pointer, list, template, templateName, ids, Note, Reject);
                return;
            }
            for (var i = 0; i < count; i++)
            {
                var value = values[i];
                var type = value?.DataType?.FullName;
                // Diagnose the declared shape only. Get/Raw is not known to be safe on
                // opaque slots, and a record may contain references to other people.
                if (type != "FM.UI.PersonReference")
                {
                    Note("embedded_other_value");
                    switch (type)
                    {
                        case null or "":
                            Note("embedded_no_type");
                            break;
                        case "SI.Core.Record":
                            Note("embedded_declared_record");
                            break;
                        case "System.Object" or "Il2CppSystem.Object":
                            Note("embedded_declared_object");
                            break;
                    }
                    continue;
                }
                Note("embedded_declared_person");
                if (value.IsNull || Inbox.Raw(value)?.TryCast<FM.UI.PersonReference>() is not { } person)
                { Reject("embedded_person_unavailable"); return; }
                Note("embedded_person");
                ids.Add(person.GetPersistentIdentity());
            }
        }
        catch
        {
            Note("embedded_read_failed");
            throw;
        }
    }

    // FM 27.2.1: the context getter can be empty, while EmbeddedData has one
    // Record for the label's own <link="0">. Never inspect a sibling or a nested
    // record; verify the entire declared shape before accessing any slot value.
    private static void CollectEmbeddedData(SI.Bindable.SIText label, IntPtr link,
        IntPtr list, IntPtr template, string templateName, NationalNameScope.Identity ids,
        Action<string> note, Action<string> reject)
    {
        const int maxEntries = 64;
        note("embedded_data_attempted");
        try
        {
            var markup = label.text;
            if (!SingleLocalLink(markup) || !SameLink())
            { reject("embedded_data_link_shape"); return; }
            var records = label.EmbeddedData;
            if (records == null || records.Count != 1 || records[0] is not { } record
                || record.Pointer == IntPtr.Zero)
            { reject("embedded_data_record_shape"); return; }
            var pointer = record.Pointer;
            TypedValue slot = null;
            var keys = record.Keys.GetEnumerator();
            for (var entries = 0; keys.MoveNext(); entries++)
            {
                if (entries >= maxEntries) { reject("embedded_data_budget_exceeded"); return; }
                if (!record.TryGetValue(keys.Current, out var value) || value == null || value.IsNull)
                { reject("embedded_data_unavailable_slot"); return; }
                switch (value.DataType?.FullName)
                {
                    case "FM.UI.PersonReference":
                        if (slot != null) { reject("embedded_data_multiple_person"); return; }
                        slot = value;
                        break;
                    case "SI.Core.Record":
                        reject("embedded_data_nested_record");
                        return;
                    default:
                        note("embedded_data_opaque_slot");
                        break;
                }
            }
            if (slot == null) { reject("embedded_data_no_direct_person"); return; }
            if (!SameRecord()) { reject("embedded_data_changed"); return; }
            // The one exact declared reference is the only slot that can be unboxed.
            if (slot.IsNull || slot.DataType?.FullName != "FM.UI.PersonReference"
                || Inbox.Raw(slot)?.TryCast<FM.UI.PersonReference>() is not { } person)
            { reject("embedded_data_person_unavailable"); return; }
            var id = person.GetPersistentIdentity();
            if (string.IsNullOrWhiteSpace(id) || id.Length > 160 || Array.Exists(id.ToCharArray(), char.IsControl))
            { reject("embedded_data_invalid_identity"); return; }
            if (!SameRecord()) { reject("embedded_data_changed"); return; }
            note("embedded_data_person");
            ids.Add(id);

            bool SameLink()
            {
                if (link == IntPtr.Zero || !UiControl.Shown(label) || label.hierarchy.parent?.Pointer != link
                    || label.name != "primary-text" || label.EmbeddedLinkCount != 1
                    || !string.Equals(label.text, markup, StringComparison.Ordinal))
                    return false;
                var chain = NameChain(label, list);
                return chain != null && chain.Exists(v => v.Pointer == template && v.name == templateName);
            }

            bool SameRecord()
            {
                if (!SameLink()) return false;
                var current = label.EmbeddedData;
                return current != null && current.Count == 1 && current[0]?.Pointer == pointer && SameLink();
            }
        }
        catch { reject("embedded_data_read_failed"); }
    }

    private static bool SingleLocalLink(string label)
    {
        if (string.IsNullOrEmpty(label) || label.Length > 1024) return false;
        const string opening = "<link=\"0\">", closing = "</link>";
        var start = label.IndexOf("<link", StringComparison.OrdinalIgnoreCase);
        if (start < 0 || !label.AsSpan(start).StartsWith(opening.AsSpan(), StringComparison.Ordinal)) return false;
        var afterOpen = start + opening.Length;
        var end = label.IndexOf("</link", StringComparison.OrdinalIgnoreCase);
        return end > afterOpen && label.AsSpan(end).StartsWith(closing.AsSpan(), StringComparison.Ordinal)
            && label.IndexOf("<link", afterOpen, StringComparison.OrdinalIgnoreCase) < 0
            && label.IndexOf("</link", end + closing.Length, StringComparison.OrdinalIgnoreCase) < 0;
    }

    private static void CollectShowPerson(VisualElement template, NationalNameScope.Identity ids)
    {
        const int maxNodes = 96;
        var pending = new Stack<(VisualElement Element, bool InShowPerson)>();
        pending.Push((template, false));
        var visited = 0;
        while (pending.Count > 0)
        {
            if (++visited > maxNodes) { ids.Reject("budget_exceeded"); return; }
            var (el, inside) = pending.Pop();
            if (el.name is "NationLink" or "ClubLink" or "column-headers") continue;
            inside |= el.name == "ShowPerson";
            if (inside && UiControl.Shown(el)) CollectControl(el, ids);
            var hierarchy = el.hierarchy;
            if (hierarchy.childCount > maxNodes - visited - pending.Count) { ids.Reject("budget_exceeded"); return; }
            for (int i = hierarchy.childCount - 1; i >= 0; i--)
                if (hierarchy.ElementAt(i) is { } child) pending.Push((child, inside));
        }
    }

    private static void CollectControl(VisualElement el, NationalNameScope.Identity ids)
    {
        // Both sources are part of the read-only UI binding interface already used by
        // ui_bindings. Only resolve typed person references, not other game properties.
        var wrapper = el.name switch
        {
            "ShowPerson" => "show_person",
            "BindingExpect" => "binding_expect",
            _ => null
        };
        if (wrapper != null) ids.Note(wrapper);
        if (el.TryCast<BindingRoot>()?.m_core?.ValueProperties is { } props)
        {
            ids.Note("binding_root");
            if (wrapper != null) ids.Note(wrapper + "_root");
            var it = props.GetEnumerator();
            var n = 0;
            while (it.MoveNext())
            {
                if (++n > 32) { ids.Reject("budget_exceeded"); break; }
                ids.Note("value_property");
                Collect(it.Current?.Value?.TypedValue, ids);
            }
        }
        if (el.TryCast<SIButton>() is not { } button) return;
        ids.Note("button");
        if (wrapper != null) ids.Note(wrapper + "_button");
        if (button.Events is not { } events) return;
        var bindings = Inbox.BindingsInstance();
        if (bindings == null) { ids.Reject("bindings_unavailable"); return; }
        if (events.Count > 16) { ids.Reject("budget_exceeded"); return; }
        for (var i = 0; i < events.Count; i++)
        {
            var ctx = events[i];
            if (ctx == null) continue;
            ids.Note("event");
            var key = ctx.SourceKey;
            if (bindings.TryGetNode(ref key, out var src))
                Collect(src?.TryCast<Bindings.Node>()?.Value, ids);
            else ids.Note("missing_source");
            var data = ctx.m_bindingData;
            if (data == null) continue;
            if (data.Count > 24) { ids.Reject("budget_exceeded"); return; }
            for (var j = 0; j < data.Count; j++)
            {
                ids.Note("bound_key");
                var boundKey = data[j].key;
                if (bindings.TryGetNode(ref boundKey, out var value))
                    Collect(value?.TryCast<Bindings.Node>()?.Value, ids);
                else ids.Note("missing_bound_node");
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
            if (cell == null || cell.IsNull) { ids.Note("null_value"); return; }
            var raw = Inbox.Raw(cell);
            if (raw?.TryCast<FM.UI.PersonReference>() is { } direct)
            {
                ids.Note("typed_person");
                ids.Add(direct.GetPersistentIdentity());
                return;
            }
            if (raw?.TryCast<Record>() is not { } record)
            {
                ids.Note(raw == null ? "no_raw_value" : "other_value");
                return;
            }
            ids.Note("record");
            if (depth >= 3) { ids.Reject("budget_exceeded"); return; }
            var keys = record.Keys.GetEnumerator();
            while (keys.MoveNext())
            {
                if (remaining-- <= 0) { ids.Reject("budget_exceeded"); break; }
                if (record.TryGetValue(keys.Current, out var entry)) Read(entry, depth + 1);
            }
        }
    }
}
