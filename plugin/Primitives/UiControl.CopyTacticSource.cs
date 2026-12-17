using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text;
using System.Text.Json.Nodes;
using Il2CppInterop.Runtime.InteropTypes;
using SI.UI;
using UnityEngine.UIElements;

namespace FmAgent;

internal static partial class UiControl
{
    private const string CopySourceCapability = "copy-tactic-source-v1";

    // A distinct op is intentional: an older DLL must refuse before any menu
    // opens. An optional flag on ui_press could be silently ignored there.
    internal static object PressCopyTacticSource(JsonObject request)
    {
        if (request.ContainsKey("probe"))
        {
            if (request["probe"]?.GetValue<bool>() != true
                || request.Any(pair => pair.Key is not ("op" or "id" or "probe")))
                throw CopySourceBlocked("invalid capability probe");
            return new { supported = true, capability = CopySourceCapability };
        }

        string Read(string key, int limit)
        {
            var value = request[key]?.GetValue<string>();
            if (string.IsNullOrWhiteSpace(value) || value.Length > limit || value.Any(char.IsControl))
                throw CopySourceBlocked("invalid copy source proof");
            return value;
        }

        if (request.Any(pair => pair.Key is not
            ("op" or "id" or "picker_path" or "menu_path" or "view_path" or "source" or "active_slot" or "slots" or "rows")))
            throw CopySourceBlocked("unexpected copy source parameter");
        var pickerPath = Read("picker_path", 240);
        var menuPath = Read("menu_path", 240);
        var viewPath = Read("view_path", 240);
        var source = Read("source", 512);
        var active = request["active_slot"]?.GetValue<int>() ?? 0;
        var slots = request["slots"] as JsonArray;
        var rows = request["rows"] as JsonArray;
        if (slots?.Count != 2 || rows?.Count != 2
            || !viewPath.StartsWith(menuPath + "/1/", StringComparison.Ordinal))
            throw CopySourceBlocked("two occupied slots and their child menu are required");
        var expectedSlots = slots.Select(n => n?.GetValue<int>() ?? 0).ToHashSet();
        if (expectedSlots.Count != 2 || expectedSlots.Any(n => n is < 1 or > 3) || !expectedSlots.Contains(active))
            throw CopySourceBlocked("invalid occupied slots");

        var open = GameState.OpenPanels();
        if (open.Contains("GenericModalDialog") || open.Contains("DeleteTacticDialog"))
            throw CopySourceBlocked("a confirmation is in front of the copy menu");
        var picker = Resolve(pickerPath);
        var menu = Resolve(menuPath);
        var view = Resolve(viewPath);
        if (picker.name != "tactics-picker" || !Shown(picker)
            || menu.name != "FloatingElement" || !Shown(menu)
            || view.name != "View" || TypeName(view) != "DropTarget" || !Shown(view)
            || !CopySourceViewLineage(view, menu) || !CopySourceOnlyPicker(picker)
            || !CopySourceOnlyMenu(menu) || !CopySourceMainMenu(menu, menuPath))
            throw CopySourceBlocked("copy menu or picker lineage changed");

        var checkedRows = new HashSet<IntPtr>();
        NavigatableVisualElement selected = null;
        string selectedPath = null;
        foreach (var item in rows)
        {
            if (item is not JsonObject rowProof || rowProof.Count != 3)
                throw CopySourceBlocked("invalid copy row proof");
            var rowPath = rowProof["path"]?.GetValue<string>();
            var labelPath = rowProof["label_path"]?.GetValue<string>();
            var caption = rowProof["caption"]?.GetValue<string>();
            if (string.IsNullOrEmpty(rowPath) || rowPath.Length > 240
                || !rowPath.StartsWith(viewPath + "/", StringComparison.Ordinal)
                || rowPath.IndexOf('/', viewPath.Length + 1) >= 0
                || labelPath != rowPath + "/1/0/0/0/0/1"
                || string.IsNullOrWhiteSpace(caption) || caption.Length > 1024 || caption.Any(char.IsControl))
                throw CopySourceBlocked("copy caption is outside the captured row layout");

            var row = Resolve(rowPath);
            var label = Resolve(labelPath);
            if (TypeName(row) != "DropdownRow" || row.hierarchy.parent?.Pointer != view.Pointer
                || row.TryCast<NavigatableVisualElement>() is not { } native
                || !row.enabledInHierarchy || !Shown(row) || !checkedRows.Add(row.Pointer)
                || label.name != "text" || TypeName(label) != "SIText"
                || !label.enabledInHierarchy || !Shown(label) || !CopySourceUnder(label, row)
                || !string.Equals(Text(label), caption, StringComparison.Ordinal))
                throw CopySourceBlocked("a source row or its exact caption changed");
            if (CopySourcePlain(caption) != source) continue;
            if (selected != null) throw CopySourceBlocked("more than one source matches the active tactic");
            selected = native;
            selectedPath = rowPath;
        }

        var children = view.hierarchy;
        if (children.childCount > 32) throw CopySourceBlocked("source list inspection is incomplete");
        var rendered = 0;
        for (var i = 0; i < children.childCount; i++)
        {
            var child = children.ElementAt(i);
            if (child == null || !Shown(child)) continue;
            if (TypeName(child) != "DropdownRow" || !checkedRows.Contains(child.Pointer))
                throw CopySourceBlocked("the child menu has a competing rendered control");
            rendered++;
        }
        if (rendered != 2 || selected == null
            || !CopySourcePickerMatches(picker, pickerPath, active, expectedSlots, source))
            throw CopySourceBlocked("the active tactic or the two source rows changed");
        // Verify the actual target is unobscured. Do not start a search for
        // a different controller if the row is behind another floating UI.
        var hit = selected.panel?.Pick(selected.worldBound.center);
        if (hit == null || (hit.Pointer != selected.Pointer && !CopySourceUnder(hit, selected))
            || !selected.enabledInHierarchy || !Shown(selected))
            throw CopySourceBlocked("the checked copy row is covered or disabled");

        // Direct native row only. Never climb from the caption, press a
        // child, dispatch an arbitrary event, or try a second control.
        string via;
        if (selected.CanSubmit)
        {
            selected.Submit();
            via = "NavigatableVisualElement.Submit";
        }
        else
        {
            SendSubmit(selected);
            via = "NavigationSubmitEvent";
        }
        return new { capability = CopySourceCapability, row_path = selectedPath, control = "self", via };
    }

    private static InvalidOperationException CopySourceBlocked(string why) =>
        new("guarded Copy Tactic: " + why + "; no source row pressed");

    private static bool CopySourceUnder(VisualElement child, VisualElement owner)
    {
        var depth = 0;
        for (var el = child.hierarchy.parent; el != null && depth++ < 64; el = el.hierarchy.parent)
            if (el.Pointer == owner.Pointer) return true;
        return false;
    }

    private static bool CopySourceViewLineage(VisualElement view, VisualElement menu)
    {
        string[] names = { "unity-content-container", "unity-content-viewport",
            "unity-content-and-vertical-scroll-container", "floating-element-root" };
        var at = 0;
        var depth = 0;
        for (var el = view.hierarchy.parent; el != null && depth++ < 64; el = el.hierarchy.parent)
        {
            if (el.Pointer == menu.Pointer) return at == names.Length;
            if (string.IsNullOrEmpty(el.name)) continue;
            if (at == names.Length || el.name != names[at++]) return false;
        }
        return false;
    }

    private static bool CopySourceOnlyPicker(VisualElement picker)
    {
        var count = 0;
        var same = false;
        var scan = VisitMatches(null, "tactics-picker", null, null, 8, (el, _) =>
        {
            if (!Shown(el)) return;
            count++;
            same |= el.Pointer == picker.Pointer;
        });
        return scan.Complete && count == 1 && same;
    }

    private static bool CopySourceOnlyMenu(VisualElement menu)
    {
        var seen = 0;
        var competing = false;
        var scan = VisitMatches(null, "FloatingElement", null, null, 24, (host, path) =>
        {
            if (!Shown(host)) return;
            if (host.Pointer == menu.Pointer) { seen++; return; }
            var occupants = new List<VisualElement>();
            var contents = VisitMatches(null, null, null, path, 64, (el, _) =>
            {
                if (el.Pointer != host.Pointer && Shown(el)) occupants.Add(el);
            });
            var tips = occupants.Where(el => el.name == "TooltipLabel").ToArray();
            if (!contents.Complete || occupants.Any(el => el.TryCast<NavigatableVisualElement>() != null
                || TypeName(el) is "DropdownRow" or "EntryElement" or "SIButton"
                || !tips.Any(tip => tip.Pointer == el.Pointer || CopySourceUnder(tip, el))))
                competing = true;
        });
        return scan.Complete && seen == 1 && !competing;
    }

    private static bool CopySourceMainMenu(VisualElement menu, string path)
    {
        var counts = new int[3];
        var rows = new HashSet<IntPtr>();
        var valid = true;
        var scan = VisitMatches(null, "text", "SIText", path, 32, (el, found) =>
        {
            if (!Shown(el) || !found.StartsWith(path + "/0/", StringComparison.Ordinal)) return;
            VisualElement row = null;
            var depth = 0;
            for (var parent = el.hierarchy.parent; parent != null && depth++ < 16; parent = parent.hierarchy.parent)
            {
                if (parent.Pointer == menu.Pointer) break;
                if (TypeName(parent) == "DropdownRow") { row = parent; break; }
            }
            if (row == null || !CopySourceUnder(row, menu) || !rows.Add(row.Pointer))
            { valid = false; return; }
            var key = CopySourcePlain(Text(el)) switch
            {
                "Create New Tactic" or "Criar Nova Táctica" or "Criar Nova Tática" => 0,
                "Load Tactic" or "Carregar Táctica" or "Carregar Tática" => 1,
                "Copy Tactic" or "Copiar Táctica" or "Copiar Tática" => 2,
                _ => -1,
            };
            if (key < 0) valid = false;
            else counts[key]++;
        });
        return scan.Complete && valid && counts.All(n => n == 1);
    }

    private static bool CopySourcePickerMatches(VisualElement picker, string path, int active,
        HashSet<int> expectedSlots, string source)
    {
        var slots = new HashSet<int>();
        var activeNumbers = 0;
        var activeNames = 0;
        var valid = true;
        var scan = VisitMatches(null, null, "SIText", path, 64, (el, _) =>
        {
            if (!Shown(el)) return;
            var inActive = false;
            var inNumber = false;
            var inTextIcon = false;
            var underPicker = false;
            var depth = 0;
            for (var parent = el.hierarchy.parent; parent != null && depth++ < 64; parent = parent.hierarchy.parent)
            {
                if (parent.Pointer == picker.Pointer) { underPicker = true; break; }
                inActive |= parent.name == "active";
                inNumber |= parent.name == "number";
                inTextIcon |= parent.name == "text-icon";
            }
            if (!underPicker) { valid = false; return; }
            var caption = CopySourcePlain(Text(el));
            if (inActive && inNumber)
            {
                activeNumbers++;
                if (caption != active.ToString(CultureInfo.InvariantCulture) || !slots.Add(active))
                    valid = false;
            }
            else if (inActive && inTextIcon && el.name == "text")
            {
                activeNames++;
                if (caption != source) valid = false;
            }
            else if (!inActive && int.TryParse(caption, NumberStyles.None, CultureInfo.InvariantCulture, out var slot)
                && slot is >= 1 and <= 3 && !slots.Add(slot))
                valid = false;
        });
        return scan.Complete && valid && activeNumbers == 1 && activeNames == 1
            && slots.SetEquals(expectedSlots);
    }

    // Same visible caption normalisation as the Rust picker, not case folding
    // or a fuzzy match. Raw caption proof is checked separately above.
    private static string CopySourcePlain(string text)
    {
        if (string.IsNullOrEmpty(text)) return "";
        var builder = new StringBuilder(text.Length);
        var tag = false;
        foreach (var c in text)
        {
            if (c == '<') tag = true;
            else if (c == '>' && tag) tag = false;
            else if (!tag) builder.Append(c);
        }
        return builder.ToString().Trim();
    }
}
