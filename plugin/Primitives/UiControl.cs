using System;
using System.Collections.Generic;
using System.Text.Json.Nodes;
using Il2CppInterop.Runtime.InteropTypes;
using SI.Bindable;
using SI.UI;
using UnityEngine;
using UnityEngine.UIElements;

namespace FmAgent;

/// <summary>
/// The UI bridge primitives (ADR 0011): find elements of the live UI Toolkit tree, press one, and
/// set a field's value. They know no screen by meaning; which element to press is the caller's
/// decision, made from what <c>ui_find</c> reported.
///
/// <list type="bullet">
/// <item><c>{"op":"ui_find","text":…,"name":…,"type":…,"under":…,"limit":N}</c>: every element
/// whose text contains <c>text</c> (case-insensitive), whose name or type equals <c>name</c> or
/// <c>type</c>, at any depth below <c>under</c> (default: every document), with its <c>path</c>,
/// its ancestors' names and whether it is shown.</item>
/// <item><c>{"op":"ui_press","path":…,"expect":…,"submit_event":bool,"toggle":bool}</c>: press the game's own
/// control for the element through the control's API (see <see cref="PressControl"/>).
/// <c>toggle</c> on a table row adds or removes the row from a multi-selection list's selection,
/// as a Ctrl+click does, instead of replacing the selection.
/// <c>submit_event</c> lets an element with no control take a <c>NavigationSubmitEvent</c>, the
/// controller's press. Never a pointer event: a synthetic <c>ClickEvent</c> on an
/// <c>SIButton</c> crashed the game natively. <c>expect</c>, when given, must be contained in the
/// element's text or name, so a stale path fails closed.</item>
/// <item><c>{"op":"ui_pointer","path":…,"action":"click"|"drag","to_path":…,"steps":N,"expect":…,
/// "click_event":bool}</c>: synthetic pointer events at the element's world-bound centre, for the
/// controls that answer only the pointer (see <see cref="Pointer"/>). Unproven live.</item>
/// <item><c>{"op":"ui_set_value","path":…,"value":…}</c>: set a text field, slider or toggle, or
/// scroll a scroll view (see <see cref="SetValue"/>).</item>
/// </list>
/// A path is <c>document/child/child/…</c> indices into the documents in the order this class
/// lists them, so it is good until the screen changes; the reply is the dispatch, and the caller
/// reads the effect back.
/// </summary>
internal static partial class UiControl
{
    private const int MaxNodes = 40000;
    private const int MaxDepth = 64;
    private const int MaxAncestors = 32;

    public static object Run(string op, string raw)
    {
        if (JsonNode.Parse(raw) is not JsonObject request)
        {
            throw new ArgumentException(op + " needs a JSON object");
        }
        string Str(string key) => request[key]?.GetValue<string>();
        switch (op)
        {
            case "ui_find":
                return Find(Str("text"), Str("name"), Str("type"), Str("under"), request["limit"]?.GetValue<int>() ?? 0);
            case "ui_press":
                return request["link"] is { } link
                    ? PressLink(Str("path"), Str("expect"), link.GetValue<int>())
                    : Press(Str("path"), Str("expect"), request["submit_event"]?.GetValue<bool>() ?? false,
                        request["toggle"]?.GetValue<bool>() ?? false, Str("exact_text"), Str("expect_type"), Str("under_named"));
            case "ui_press_copy_tactic_source":
                return PressCopyTacticSource(request);
            case "ui_hover":
                return Hover(Str("path"), Str("expect"));
            case "ui_pointer" when Str("action") is "down" or "move" or "up":
                return PointerStep(Str("path"), Str("expect"), Str("action"), Str("to_path"),
                    request["fraction"]?.GetValue<double>());
            case "ui_pointer":
                return Pointer(Str("path"), Str("expect"), Str("action"), Str("to_path"),
                    request["steps"]?.GetValue<int>() ?? 6, request["click_event"]?.GetValue<bool>() ?? false);
            case "ui_set_value":
                return SetValue(Str("path"), request["value"]);
            case "ui_bindings":
                return UiBindings.Run(request);
            default:
                throw new NotSupportedException("unknown ui op '" + op + "'");
        }
    }

    internal static List<UIDocument> Documents()
    {
        var documents = new List<UIDocument>();
        var seen = new HashSet<IntPtr>();
        void Add(IEnumerable<UIDocument> found)
        {
            foreach (var document in found)
            {
                if (document == null) continue;
                if (seen.Add(document.Pointer)) documents.Add(document);
            }
        }
        try { Add(UnityEngine.Object.FindObjectsOfType<UIDocument>()); } catch { }
        try { Add(Resources.FindObjectsOfTypeAll<UIDocument>()); } catch { }
        return documents;
    }

    private static string Text(VisualElement element) => SplitTranslationId(RawText(element)).Text;

    private static string RawText(VisualElement element)
    {
        try { return element.TryCast<TextElement>()?.text; } catch { return null; }
    }

    /// <summary>
    /// The translation id the game prefixes to a label (<c>"35664:Visão Geral"</c>) while
    /// <c>TranslationManager.ShowIDs</c> is on, a capture aid for mapping labels to ids. With it off,
    /// text is returned unchanged and no id is reported.
    /// </summary>
    private static (int? Id, string Text) SplitTranslationId(string text)
    {
        if (text == null || !Translations.ShowingIds) return (null, text);
        var colon = text.IndexOf(':');
        if (colon <= 0 || colon > 6) return (null, text);
        for (var i = 0; i < colon; i++)
        {
            if (!char.IsDigit(text[i])) return (null, text);
        }
        return (int.Parse(text.Substring(0, colon)), text.Substring(colon + 1));
    }

    private static string FieldValue(VisualElement element)
    {
        try
        {
            var field = element.TryCast<TextField>();
            if (field != null) return field.value;
            var radio = element.TryCast<SIRadioButton>();
            if (radio != null) return radio.value ? "true" : "false";
            var toggle = element.TryCast<Toggle>();
            if (toggle != null) return toggle.value ? "true" : "false";
            return null;
        }
        catch { return null; }
    }

    private static string TypeName(VisualElement element)
    {
        try { return element.GetIl2CppType().Name; } catch { return null; }
    }

    internal static bool Shown(VisualElement element)
    {
        try
        {
            for (var current = element; current != null; current = current.hierarchy.parent)
            {
                if (current.resolvedStyle.display == DisplayStyle.None) return false;
                if (current.resolvedStyle.visibility == Visibility.Hidden) return false;
            }
            var bound = element.worldBound;
            return bound.width > 0 && bound.height > 0;
        }
        catch
        {
            return false;
        }
    }

    public static object Find(string text, string name, string type, string under, int limit)
    {
        if (string.IsNullOrEmpty(text) && string.IsNullOrEmpty(name) && string.IsNullOrEmpty(type) && string.IsNullOrEmpty(under))
        {
            throw new ArgumentException("ui_find needs text, name, type or under");
        }
        limit = Math.Clamp(limit <= 0 ? 50 : limit, 1, 200);
        var matches = new List<object>();
        var result = VisitMatches(text, name, type, under, limit, (el, path) => matches.Add(Describe(el, path)));
        return new Dictionary<string, object>
        {
            ["matches"] = matches,
            ["visited"] = result.Visited,
            ["complete"] = result.Complete,
        };
    }

    // Visit the actual Unity control on the current game-thread call. Includes physical
    // hierarchy children, just like ui_find; never retain controls across bridge requests.
    internal static (int Visited, bool Complete) VisitMatches(string text, string name, string type,
        string under, int limit, Action<VisualElement, string> visit)
    {
        var countMatched = 0;
        var visited = 0;
        var roots = new List<(VisualElement Root, string Path)>();
        if (!string.IsNullOrEmpty(under))
        {
            roots.Add((Resolve(under), under));
        }
        else
        {
            var documents = Documents();
            for (var d = 0; d < documents.Count; d++)
            {
                try { roots.Add((documents[d].rootVisualElement, d.ToString())); } catch { }
            }
        }
        var seen = new HashSet<IntPtr>();
        foreach (var (root, rootPath) in roots)
        {
            if (countMatched >= limit) break;
            if (root == null) continue;
            var pending = new Stack<(VisualElement Element, string Path, int Depth)>();
            pending.Push((root, rootPath, 0));
            while (pending.Count > 0 && visited < MaxNodes && countMatched < limit)
            {
                var (element, path, depth) = pending.Pop();
                if (!seen.Add(element.Pointer)) continue;
                visited++;
                var elementName = element.name;
                var elementText = string.IsNullOrEmpty(text) ? null : Text(element) ?? FieldValue(element);
                var textHit = string.IsNullOrEmpty(text)
                    || (elementText != null && elementText.IndexOf(text, StringComparison.OrdinalIgnoreCase) >= 0);
                var nameHit = string.IsNullOrEmpty(name) || elementName == name;
                var typeHit = string.IsNullOrEmpty(type) || TypeName(element) == type;
                if (textHit && nameHit && typeHit)
                {
                    countMatched++;
                    visit(element, path);
                }
                if (depth >= MaxDepth) continue;
                int count = 0;
                try { count = element.childCount; } catch { count = 0; }
                HashSet<IntPtr> logicalPtrs = null;
                int hCount = 0;
                try { hCount = element.hierarchy.childCount; } catch { hCount = 0; }
                // Push shadow-DOM hierarchy children first (LIFO) so logical children 0..count-1
                // are always visited first with unchanged paths, while non-contentContainer
                // siblings (e.g. QuickChat / TeamTalk response drawers) are still discovered via
                // h<index> path segments.
                if (hCount > 0)
                {
                    if (count > 0)
                    {
                        logicalPtrs = new HashSet<IntPtr>();
                        for (var i = 0; i < count; i++)
                        {
                            try
                            {
                                var lc = element.ElementAt(i);
                                if (lc != null) logicalPtrs.Add(lc.Pointer);
                            }
                            catch { }
                        }
                    }
                    for (var j = hCount - 1; j >= 0; j--)
                    {
                        VisualElement hChild = null;
                        try { hChild = element.hierarchy.ElementAt(j); } catch { }
                        if (hChild == null) continue;
                        if (logicalPtrs != null && logicalPtrs.Contains(hChild.Pointer)) continue;
                        pending.Push((hChild, path + "/h" + j, depth + 1));
                    }
                }
                for (var i = count - 1; i >= 0; i--)
                {
                    VisualElement child = null;
                    try { child = element.ElementAt(i); } catch { }
                    if (child != null) pending.Push((child, path + "/" + i, depth + 1));
                }
            }
        }
        return (visited, visited < MaxNodes && countMatched < limit);
    }

    /// <summary>
    /// What the event log says of the element a sent context was set up on: the same fields as a
    /// ui_find match, without a path, which only the tree walk knows.
    /// </summary>
    internal static Dictionary<string, object> DescribeTarget(VisualElement element)
    {
        var described = Describe(element, null);
        described.Remove("path");
        return described;
    }

    private static Dictionary<string, object> Describe(VisualElement element, string path)
    {
        var ancestors = new List<string>();
        for (var current = element.hierarchy.parent; current != null && ancestors.Count < MaxAncestors; current = current.hierarchy.parent)
        {
            if (!string.IsNullOrEmpty(current.name)) ancestors.Add(current.name);
        }
        return new Dictionary<string, object>
        {
            ["path"] = path,
            ["name"] = string.IsNullOrEmpty(element.name) ? null : element.name,
            ["type"] = TypeName(element),
            ["button"] = element.TryCast<SIButton>() != null,
            ["text"] = Text(element),
            ["tid"] = SplitTranslationId(RawText(element)).Id,
            ["value"] = FieldValue(element),
            ["enabled"] = element.enabledInHierarchy,
            ["shown"] = Shown(element),
            ["children"] = element.childCount,
            ["ancestors"] = ancestors,
            ["classes"] = Classes(element),
        };
    }

    /// <summary>
    /// The element's USS classes. A segmented button's template name stays the same whichever
    /// segment is chosen; the chosen state lives in a class its style setter adds (live
    /// 2026-12-02, a corner's delivery).
    /// </summary>
    private static List<string> Classes(VisualElement element)
    {
        var classes = new List<string>();
        // By index over the element's own list: casting GetClasses()'s enumerator to drive it
        // crashed the game natively (live 2026-12-03).
        var list = element.GetClassesForIteration();
        if (list == null) return classes;
        for (var i = 0; i < list.Count && i < 24; i++) classes.Add(list[i]);
        return classes;
    }

    internal static VisualElement Resolve(string path)
    {
        if (string.IsNullOrWhiteSpace(path))
        {
            throw new ArgumentException("path is required: a path ui_find reported");
        }
        var parts = path.Split('/');
        var documents = Documents();
        if (!int.TryParse(parts[0], out var d) || d < 0 || d >= documents.Count)
        {
            throw new ArgumentException("path " + path + " names document " + parts[0] + " of " + documents.Count + "; call ui_find again");
        }
        var element = documents[d].rootVisualElement;
        for (var i = 1; i < parts.Length; i++)
        {
            if (element == null)
            {
                throw new ArgumentException("path " + path + " no longer resolves at step " + i + "; call ui_find again");
            }
            var seg = parts[i];
            if (seg.Length > 1 && seg[0] == 'h')
            {
                if (!int.TryParse(seg.Substring(1), out var hIndex) || hIndex < 0 || hIndex >= element.hierarchy.childCount)
                {
                    throw new ArgumentException("path " + path + " no longer resolves at step " + i + "; call ui_find again");
                }
                element = element.hierarchy.ElementAt(hIndex);
            }
            else
            {
                if (!int.TryParse(seg, out var index) || index < 0 || index >= element.childCount)
                {
                    throw new ArgumentException("path " + path + " no longer resolves at step " + i + "; call ui_find again");
                }
                element = element.ElementAt(index);
            }
        }
        return element ?? throw new ArgumentException("path " + path + " resolves to nothing; call ui_find again");
    }

    private static void Expect(VisualElement element, string path, string expect)
    {
        if (string.IsNullOrEmpty(expect)) return;
        var text = Text(element) ?? "";
        var name = element.name ?? "";
        if (text.IndexOf(expect, StringComparison.OrdinalIgnoreCase) < 0 && name.IndexOf(expect, StringComparison.OrdinalIgnoreCase) < 0)
        {
            throw new InvalidOperationException(
                "the element at " + path + " is '" + name + "' / '" + text + "', not '" + expect + "'; call ui_find again");
        }
    }

    /// <summary>
    /// Press the game's own control for <paramref name="element"/>, through the control's own API
    /// and never a synthetic pointer event (a synthetic <c>ClickEvent</c> crashed the game natively
    /// on a button). The control is the element or its nearest ancestor that is a table row's
    /// <c>SelectionCell</c> (the row is selected), an <c>SIRadioButton</c>, an <c>SICheckBox</c>, an <c>SIButton</c>,
    /// an <c>SIDropdown</c>, a context menu's <c>EntryElement</c> (a folder opens, an item runs its action),
    /// an "Acções" <c>PluginContextMenuBindings</c> (its menu opens) or a submittable <c>NavigatableVisualElement</c>
    /// (dropdown rows, menu tiles); failing that, the element's only <c>SIButton</c> descendant.
    /// Returns how it pressed, or null when there is no such control.
    /// </summary>
    private static (string Via, string Control) PressControl(VisualElement element, bool toggle = false)
    {
        var depth = 0;
        for (var current = element; current != null && depth < 16; current = current.hierarchy.parent, depth++)
        {
            var where = depth == 0 ? "self" : "ancestor";
            var cell = current.TryCast<StreamedTable.SelectionCell>();
            if (cell != null)
            {
                // A table row's selection cell (the save list's radio mark): neither its toggle
                // nor a submit event selects the row; its table's SetListSelection with the cell's
                // own SelectionIndex does, as a click would (live 2026-12-01, the load list).
                var table = Ancestor<StreamedListView>(cell);
                if (table != null && toggle)
                {
                    // Ctrl+click: the list's controller adds the row to, or drops it from, a
                    // multi-selection (the focus editor's scout picker), and the list writes its
                    // selected-items binding as a click would.
                    var controller = table.ListElement?.Controller
                        ?? throw new InvalidOperationException("the row's list has no selection controller");
                    controller.UpdateSelection(true, false, cell.SelectionIndex);
                    return ("VirtualisationController.UpdateSelection(toggle)", where);
                }
                if (table != null)
                {
                    table.SetListSelection(cell.SelectionIndex);
                    return ("StreamedListView.SetListSelection", where);
                }
            }
            if (toggle)
            {
                // A toggle presses a table row or nothing: never another control on the way up.
                continue;
            }
            var radio = current.TryCast<SIRadioButton>();
            if (radio != null)
            {
                radio.OnClickedOrSubmitted();
                return ("SIRadioButton.OnClickedOrSubmitted", where);
            }
            var checkBox = current.TryCast<SICheckBox>();
            if (checkBox != null && checkBox.CanSubmit)
            {
                checkBox.Submit();
                return ("SICheckBox.Submit", where);
            }
            var button = current.TryCast<SIButton>();
            if (button != null)
            {
                return (PressButton(button), where);
            }
            var dropdown = current.TryCast<SIDropdown>();
            if (dropdown != null)
            {
                // A nested dropdown (a row's ChildDropdown) opens on hover only; ShowDropdown is
                // what the hover calls, and neither Submit nor a submit event reaches it.
                // A press on an open dropdown closes it, as a click does; nothing else does
                // (live 2026-12-03: a second ShowDropdown left the set-piece routine menu open).
                // IsOpen can stay true after its menu went away (live 2026-12-03, the routine
                // "+" and the tactics bar's Adversário), so it closes only a menu on screen.
                if (dropdown.IsOpen && FloatingMenuShown(dropdown))
                {
                    dropdown.HideDropdown();
                    return ("SIDropdown.HideDropdown", where);
                }
                if (dropdown.IsOpen) dropdown.HideDropdown();
                dropdown.ShowDropdown();
                return ("SIDropdown.ShowDropdown", where);
            }
            var entry = current.TryCast<CascadingMenu.EntryElement>();
            if (entry != null)
            {
                // A disabled entry is an action the game does not allow now; running its
                // HandleInteraction directly would bypass that.
                if (!entry.enabledInHierarchy)
                {
                    throw new InvalidOperationException("the menu entry is disabled");
                }
                // A context menu's entry. HandleSelection opens a folder but only highlights an
                // item (live 2026-12-02), so an item runs its own HandleInteraction, the action
                // a click would run, and the menu hears of the click so it closes.
                var menu = entry.m_controller;
                var data = menu?.Description?.GetEntry(entry.Target);
                if (data != null && data.FirstChild == null && data.HandleInteraction != null)
                {
                    data.HandleInteraction.Invoke();
                    menu.m_itemClicked?.Invoke();
                    return ("MenuEntry.HandleInteraction", where);
                }
                entry.HandleSelection();
                return ("EntryElement.HandleSelection", where);
            }
            var contextMenu = current.TryCast<FM.UI.PluginContextMenuBindings>();
            if (contextMenu != null && contextMenu.m_manipulator != null)
            {
                // An "Acções" button: a context menu its ContextMenuDescriptionManipulator opens on
                // a pointer press or a shortcut, and a submit event does not reach. The shortcut
                // path opens the same menu without a pointer event (live 2026-12-02).
                var shortcut = NavigationSubmitEvent.GetPooled();
                shortcut.target = contextMenu.Cast<IEventHandler>();
                contextMenu.m_manipulator.OpenOnShortcutEvent(shortcut);
                return ("ContextMenuDescriptionManipulator.OpenOnShortcutEvent", where);
            }
            var navigatable = current.TryCast<NavigatableVisualElement>();
            if (navigatable != null && navigatable.CanSubmit)
            {
                navigatable.Submit();
                return ("NavigatableVisualElement.Submit", where);
            }
            if (navigatable != null && navigatable.enabledInHierarchy)
            {
                // A dropdown row is navigatable but not submittable; it takes the controller's
                // press, a NavigationSubmitEvent, which its list handles.
                SendSubmit(navigatable);
                return ("NavigationSubmitEvent", where);
            }
        }
        if (toggle)
        {
            return (null, null);
        }
        var found = new List<SIButton>();
        var pending = new Stack<VisualElement>();
        pending.Push(element);
        var visited = 0;
        while (pending.Count > 0 && visited < 2000 && found.Count < 2)
        {
            var current = pending.Pop();
            visited++;
            for (var i = 0; i < current.childCount; i++)
            {
                var child = current.ElementAt(i);
                var button = child.TryCast<SIButton>();
                if (button != null) found.Add(button);
                else pending.Push(child);
            }
        }
        if (found.Count > 1)
        {
            throw new InvalidOperationException("the element holds more than one button; ui_find a narrower path");
        }
        return found.Count == 1 ? (PressButton(found[0]), "descendant") : (null, null);
    }

    /// <summary>Whether the shared menu host (<c>FloatingElement</c>) shows a menu now.</summary>
    private static bool FloatingMenuShown(VisualElement element)
    {
        var root = element.panel?.visualTree;
        if (root == null) return false;
        var pending = new Stack<VisualElement>();
        pending.Push(root);
        var visited = 0;
        while (pending.Count > 0 && visited < 4000)
        {
            var current = pending.Pop();
            visited++;
            if (current.name == "FloatingElement") return current.childCount > 0 && Shown(current);
            for (var i = 0; i < current.hierarchy.childCount; i++) pending.Push(current.hierarchy[i]);
        }
        return false;
    }

    private static T Ancestor<T>(VisualElement element) where T : VisualElement
    {
        for (var current = element.parent; current != null; current = current.parent)
        {
            var found = current.TryCast<T>();
            if (found != null) return found;
        }
        return null;
    }

    private static void SendSubmit(VisualElement element)
    {
        var submit = NavigationSubmitEvent.GetPooled();
        submit.target = element.Cast<IEventHandler>();
        element.SendEvent(submit);
    }

    private static string PressButton(SIButton button)
    {
        if (!button.enabledInHierarchy)
        {
            throw new InvalidOperationException("the button is disabled");
        }
        if (button.CanSubmit)
        {
            button.Submit();
            return "SIButton.Submit";
        }
        button.SimulateButtonClick(false);
        return "SIButton.SimulateButtonClick";
    }

    /// <summary>
    /// Follow the embedded link <paramref name="link"/> (the <c>&lt;link="n"&gt;</c> tag's id) of
    /// the <c>SIText</c> at <paramref name="path"/> through <c>SIText.InvokeLink</c>, what a click
    /// on the link's characters calls. A name in a list ("Oliver Larraz" in the recruitment
    /// screen's scout reports) is such a text: its <c>NavigableLink</c> parent submits nothing.
    /// </summary>
    public static object PressLink(string path, string expect, int link)
    {
        var element = Resolve(path);
        Expect(element, path, expect);
        if (element.panel == null)
        {
            throw new InvalidOperationException("the element at " + path + " is not on a panel");
        }
        if (!element.enabledInHierarchy)
        {
            throw new InvalidOperationException("the element at " + path + " is disabled");
        }
        var text = element.TryCast<SIText>()
            ?? throw new InvalidOperationException("the element at " + path + " is not an SIText; links live on texts");
        if (link < 0)
        {
            throw new ArgumentException("link is the id of a <link=\"n\"> tag, 0 or more");
        }
        text.InvokeLink(link);
        var reply = Describe(element, path);
        reply["via"] = "SIText.InvokeLink";
        reply["control"] = "link";
        reply["link"] = link;
        return reply;
    }

    public static object Press(string path, string expect, bool submitEvent, bool toggle = false,
        string exactText = null, string expectType = null, string underNamed = null)
    {
        var element = Resolve(path);
        if (exactText != null || expectType != null || underNamed != null)
        {
            var ancestor = element.hierarchy.parent;
            while (ancestor != null && ancestor.name != underNamed) ancestor = ancestor.hierarchy.parent;
            if (!Shown(element) || !element.enabledInHierarchy ||
                (exactText != null && Text(element) != exactText) ||
                (expectType != null && TypeName(element) != expectType) ||
                (underNamed != null && ancestor == null))
                throw new InvalidOperationException("the visible control or its context changed; nothing was pressed");
        }
        Expect(element, path, expect);
        if (element.panel == null)
        {
            throw new InvalidOperationException("the element at " + path + " is not on a panel");
        }
        var (via, how) = PressControl(element, toggle);
        if (toggle && via == null)
        {
            throw new InvalidOperationException(
                "toggle needs a table row (a SelectionCell in a list) at or above " + path
                + "; nothing was pressed");
        }
        if (via == null && submitEvent)
        {
            if (!element.enabledInHierarchy)
            {
                throw new InvalidOperationException("the element at " + path + " is disabled");
            }
            SendSubmit(element);
            via = "NavigationSubmitEvent";
            how = "event";
        }
        if (via == null)
        {
            throw new InvalidOperationException(
                "no game control (SIButton, SIRadioButton, submittable element) at, above or below " + path
                + "; pass submit_event=true to send the element a NavigationSubmitEvent instead");
        }
        var reply = Describe(element, path);
        reply["via"] = via;
        reply["control"] = how;
        return reply;
    }

    /// <summary>
    /// Send hover events (<c>PointerEnterEvent</c>, <c>PointerOverEvent</c>,
    /// <c>MouseEnterEvent</c>) to the element at <paramref name="path"/> and its ancestors up to
    /// the enclosing <c>ActionEntry</c> / <c>SIButton</c>, to open hover-triggered submenus such
    /// as "Juntar à Lista Preferencial" and "Fazer Pedido à Direcção" categories.
    /// </summary>
    public static object Hover(string path, string expect)
    {
        var element = Resolve(path);
        Expect(element, path, expect);
        if (element.panel == null)
        {
            throw new InvalidOperationException("the element at " + path + " is not on a panel");
        }
        var sent = new List<string>();
        var target = element;
        for (int depth = 0; target != null && depth < 6; depth++, target = target.parent)
        {
            var handler = target.Cast<IEventHandler>();
            try
            {
                var pe = PointerEnterEvent.GetPooled();
                pe.target = handler;
                target.SendEvent(pe);
                if (depth == 0) sent.Add("PointerEnterEvent");
            }
            catch { }
            try
            {
                var po = PointerOverEvent.GetPooled();
                po.target = handler;
                target.SendEvent(po);
                if (depth == 0) sent.Add("PointerOverEvent");
            }
            catch { }
            try
            {
                var me = MouseEnterEvent.GetPooled();
                me.target = handler;
                target.SendEvent(me);
                if (depth == 0) sent.Add("MouseEnterEvent");
            }
            catch { }
            if (target.name == "ActionEntry" || target.TryCast<SIButton>() != null)
            {
                break;
            }
        }
        var reply = Describe(element, path);
        reply["via"] = string.Join(",", sent);
        return reply;
    }

    /// <summary>
    /// Synthetic pointer gestures for the few controls that answer only the pointer: a bare
    /// <c>VisualElement</c> with a <c>Clickable</c>-style manipulator (the set-piece routine toggles)
    /// and an <c>FMDraggableObject</c>. <c>action: "click"</c> sends a press and a release at the
    /// centre of the element's <c>worldBound</c>; <c>action: "drag"</c> presses at the centre of
    /// the element, moves <paramref name="steps"/> times to the centre of the element at
    /// <paramref name="toPath"/> and releases there. Each step is sent as the UI Toolkit pointer
    /// event and as its legacy mouse twin (<c>PointerDown/Move/Up</c>, <c>MouseDown/Move/Up</c>),
    /// built from a <c>UnityEngine.Event</c> via <c>GetPooled(Event)</c>, which fills position,
    /// button and pointer id the way a real mouse does; the target is set to the element, as
    /// <see cref="Hover"/> does. A <c>ClickEvent</c> is sent only with <paramref name="clickEvent"/>:
    /// the pointer release makes the panel's own one, and a synthetic <c>ClickEvent</c> on an
    /// <c>SIButton</c> crashed the game natively. The reply carries the events sent, those that
    /// threw, and the world bounds and points used, so a gesture that did nothing can be told
    /// from one that never left. The caller reads the effect back.
    /// </summary>
    public static object Pointer(string path, string expect, string action, string toPath, int steps, bool clickEvent)
    {
        if (action != "click" && action != "drag")
        {
            throw new ArgumentException("action is click or drag");
        }
        var element = Resolve(path);
        Expect(element, path, expect);
        var (source, sourceBound) = PointerTarget(element, path);
        var drag = action == "drag";
        VisualElement target = null;
        Rect targetBound = default;
        if (drag)
        {
            if (string.IsNullOrEmpty(toPath))
            {
                throw new ArgumentException("to_path is required to drag");
            }
            var destination = Resolve(toPath);
            (target, targetBound) = PointerTarget(destination, toPath);
        }
        else if (!string.IsNullOrEmpty(toPath))
        {
            throw new ArgumentException("to_path is for action drag");
        }
        var start = PointerPath.Centre(sourceBound.x, sourceBound.y, sourceBound.width, sourceBound.height);
        var end = drag
            ? PointerPath.Centre(targetBound.x, targetBound.y, targetBound.width, targetBound.height)
            : start;
        var moves = drag ? PointerPath.Moves(start, end, steps) : new List<(float X, float Y)>();

        var sent = new List<string>();
        var failed = new List<string>();
        var pressed = Send(source, "Down", start, sent, failed);
        if (!pressed)
        {
            throw new InvalidOperationException(
                "no pointer press reached the element at " + path + ": " + string.Join("; ", failed));
        }
        try
        {
            foreach (var move in moves)
            {
                Send(source, "Move", move, sent, failed);
            }
        }
        finally
        {
            Send(drag ? target : source, "Up", end, sent, failed);
        }
        if (clickEvent && !drag)
        {
            try
            {
                var click = ClickEvent.GetPooled();
                click.target = source.Cast<IEventHandler>();
                source.SendEvent(click);
                sent.Add("ClickEvent");
            }
            catch (Exception e) { failed.Add("ClickEvent: " + e.GetType().Name); }
        }
        var reply = Describe(element, path);
        reply["action"] = action;
        reply["sent"] = Summarise(sent);
        reply["failed"] = Summarise(failed);
        reply["world_bound"] = Bound(sourceBound);
        reply["point"] = Point(start);
        if (drag)
        {
            reply["to_path"] = toPath;
            reply["to_world_bound"] = Bound(targetBound);
            reply["to_point"] = Point(end);
            reply["steps"] = moves.Count;
        }
        reply["via"] = "pointer events (" + string.Join(",", Summarise(sent)) + ")";
        return reply;
    }

    private static (VisualElement Element, Rect Bound) PointerTarget(VisualElement element, string path)
    {
        if (element.panel == null)
        {
            throw new InvalidOperationException("the element at " + path + " is not on a panel");
        }
        if (!element.enabledInHierarchy)
        {
            throw new InvalidOperationException("the element at " + path + " is disabled");
        }
        if (!Shown(element))
        {
            throw new InvalidOperationException(
                "the element at " + path + " is not shown (hidden, or no size); its world bound is "
                + Bound(element.worldBound)["width"] + " wide");
        }
        return (element, element.worldBound);
    }

    /// <summary>
    /// Send one pointer step, <paramref name="kind"/> Down, Move or Up, as the UI Toolkit pointer
    /// event and then as the mouse event. Returns whether the pointer event, the one a
    /// <c>Clickable</c> listens to, went; each failure is noted rather than thrown, since the
    /// mouse twin may be all a manipulator wants.
    /// </summary>
    private static bool Send(VisualElement element, string kind, (float X, float Y) at, List<string> sent, List<string> failed)
    {
        var legacy = new Event
        {
            type = kind == "Down" ? EventType.MouseDown : kind == "Up" ? EventType.MouseUp : EventType.MouseDrag,
            mousePosition = new Vector2(at.X, at.Y),
            button = 0,
            clickCount = kind == "Move" ? 0 : 1,
        };
        var handler = element.Cast<IEventHandler>();
        var pointerSent = false;
        try
        {
            switch (kind)
            {
                case "Down":
                    var down = PointerDownEvent.GetPooled(legacy);
                    down.target = handler;
                    element.SendEvent(down);
                    break;
                case "Move":
                    var move = PointerMoveEvent.GetPooled(legacy);
                    move.target = handler;
                    element.SendEvent(move);
                    break;
                default:
                    var up = PointerUpEvent.GetPooled(legacy);
                    up.target = handler;
                    element.SendEvent(up);
                    break;
            }
            sent.Add("Pointer" + kind + "Event");
            pointerSent = true;
        }
        catch (Exception e) { failed.Add("Pointer" + kind + "Event: " + e.GetType().Name + " " + e.Message); }
        try
        {
            switch (kind)
            {
                case "Down":
                    var down = MouseDownEvent.GetPooled(legacy);
                    down.target = handler;
                    element.SendEvent(down);
                    break;
                case "Move":
                    var move = MouseMoveEvent.GetPooled(legacy);
                    move.target = handler;
                    element.SendEvent(move);
                    break;
                default:
                    var up = MouseUpEvent.GetPooled(legacy);
                    up.target = handler;
                    element.SendEvent(up);
                    break;
            }
            sent.Add("Mouse" + kind + "Event");
        }
        catch (Exception e) { failed.Add("Mouse" + kind + "Event: " + e.GetType().Name + " " + e.Message); }
        return pointerSent;
    }

    /// <summary>
    /// One step of a pointer gesture, for a gesture spread over frames: <c>action</c> down, move
    /// or up, at the centre of the element at <paramref name="path"/>, or, with
    /// <paramref name="toPath"/>, at <paramref name="fraction"/> of the way from that centre to the
    /// centre of the element at <paramref name="toPath"/> (default all the way). Unlike
    /// <see cref="Pointer"/> the event has no target: the panel's dispatcher sends it to the element
    /// that captured the pointer, or else to the element under the point, as it does for a real
    /// mouse, so a drag manager that tracks the element under the pointer sees it move. Only the
    /// pointer event is sent; the panel derives the mouse twin itself. Each call is answered after
    /// one Update tick, so a caller that sends down, moves and up as separate calls gives a drag
    /// manager the frames it updates on. The reply names the element under the point.
    /// </summary>
    public static object PointerStep(string path, string expect, string action, string toPath, double? fraction)
    {
        var element = Resolve(path);
        Expect(element, path, expect);
        var (source, sourceBound) = PointerTarget(element, path);
        var at = PointerPath.Centre(sourceBound.x, sourceBound.y, sourceBound.width, sourceBound.height);
        if (!string.IsNullOrEmpty(toPath))
        {
            var (_, targetBound) = PointerTarget(Resolve(toPath), toPath);
            var end = PointerPath.Centre(targetBound.x, targetBound.y, targetBound.width, targetBound.height);
            var t = (float)Math.Clamp(fraction ?? 1.0, 0.0, 1.0);
            at = (at.X + (end.X - at.X) * t, at.Y + (end.Y - at.Y) * t);
        }
        var legacy = new Event
        {
            type = action == "down" ? EventType.MouseDown : action == "up" ? EventType.MouseUp : EventType.MouseDrag,
            mousePosition = new Vector2(at.X, at.Y),
            button = 0,
            clickCount = action == "move" ? 0 : 1,
        };
        EventBase evt = action switch
        {
            "down" => PointerDownEvent.GetPooled(legacy),
            "up" => PointerUpEvent.GetPooled(legacy),
            _ => PointerMoveEvent.GetPooled(legacy),
        };
        source.panel.visualTree.SendEvent(evt);
        var reply = new Dictionary<string, object>
        {
            ["action"] = action,
            ["point"] = Point(at),
            ["sent"] = evt.GetType().Name,
        };
        var picked = source.panel.Pick(new Vector2(at.X, at.Y));
        if (picked != null)
        {
            var under = Describe(picked, null);
            under.Remove("path");
            reply["under"] = under;
        }
        return reply;
    }

    /// <summary>Each distinct entry with a count, in first-seen order ("PointerMoveEvent x6").</summary>
    private static List<string> Summarise(List<string> entries)
    {
        var counts = new Dictionary<string, int>();
        var order = new List<string>();
        foreach (var entry in entries)
        {
            if (!counts.ContainsKey(entry)) { counts[entry] = 0; order.Add(entry); }
            counts[entry]++;
        }
        return order.ConvertAll(entry => counts[entry] > 1 ? entry + " x" + counts[entry] : entry);
    }

    private static Dictionary<string, object> Bound(Rect bound) => new()
    {
        ["x"] = bound.x,
        ["y"] = bound.y,
        ["width"] = bound.width,
        ["height"] = bound.height,
    };

    private static Dictionary<string, object> Point((float X, float Y) at) => new() { ["x"] = at.X, ["y"] = at.Y };

    /// <summary>
    /// Set the value of the field at <paramref name="path"/> (or its only field descendant) through
    /// the field's own <c>value</c> setter, which notifies its bindings: a <c>TextField</c> takes a
    /// string, a <c>Slider</c> or <c>SliderInt</c> a number, a <c>Toggle</c> a bool. A
    /// <c>ScrollView</c> (the element itself) takes its vertical offset, and the reply carries
    /// <c>max</c>, the largest offset.
    /// </summary>
    public static object SetValue(string path, JsonNode value)
    {
        if (value == null)
        {
            throw new ArgumentException("value is required");
        }
        var element = Resolve(path);
        // First, and on the element only: a ScrollView holds Sliders (its scrollers), and a
        // virtualised list binds the rows of whatever its scroll view shows.
        var scroll = element.TryCast<ScrollView>();
        if (scroll != null)
        {
            var offset = (float)value.GetValue<double>();
            scroll.scrollOffset = new Vector2(scroll.scrollOffset.x, offset);
            var reply = Field(path, "ScrollView", scroll.scrollOffset.y);
            reply["max"] = scroll.verticalScroller.highValue;
            return reply;
        }
        var text = element.TryCast<TextField>() ?? element.Q<TextField>();
        if (text != null)
        {
            text.value = value.GetValue<string>();
            return Field(path, "TextField", text.value);
        }
        // A money or count field (a transfer fee: SILongField, a LongField) takes a number.
        var longField = element.TryCast<LongField>() ?? element.Q<LongField>();
        if (longField != null)
        {
            longField.value = value.GetValue<long>();
            // A combobox's number (a transfer fee) is hidden behind its display button and reaches
            // the offer only when the input loses focus: FMCombobox.OnLostFocusInput sends the
            // field's value as the validation value, queues the validate events and hides the
            // input. It never reads its event argument.
            var combobox = Combobox(longField);
            if (combobox != null)
            {
                combobox.OnLostFocusInput(null);
                return Field(path, "FMCombobox", longField.value);
            }
            return Field(path, "LongField", longField.value);
        }
        var intField = element.TryCast<IntegerField>() ?? element.Q<IntegerField>();
        if (intField != null)
        {
            intField.value = value.GetValue<int>();
            return Field(path, "IntegerField", intField.value);
        }
        var slider = element.TryCast<Slider>() ?? element.Q<Slider>();
        if (slider != null)
        {
            slider.value = (float)value.GetValue<double>();
            return Field(path, "Slider", slider.value);
        }
        var sliderInt = element.TryCast<SliderInt>() ?? element.Q<SliderInt>();
        if (sliderInt != null)
        {
            sliderInt.value = value.GetValue<int>();
            return Field(path, "SliderInt", sliderInt.value);
        }
        var toggle = element.TryCast<Toggle>() ?? element.Q<Toggle>();
        if (toggle != null)
        {
            toggle.value = value.GetValue<bool>();
            return Field(path, "Toggle", toggle.value);
        }
        throw new InvalidOperationException("the element at " + path + " is not and holds no TextField, LongField, IntegerField, Slider, SliderInt or Toggle");
    }

    private static FM.UI.Widgets.FMCombobox Combobox(VisualElement element)
    {
        for (var parent = element.parent; parent != null; parent = parent.parent)
        {
            var combobox = parent.TryCast<FM.UI.Widgets.FMCombobox>();
            if (combobox != null)
                return combobox;
        }
        return null;
    }

    private static Dictionary<string, object> Field(string path, string kind, object value) =>
        new()
        {
            ["path"] = path,
            ["field"] = kind,
            ["value"] = value,
        };
}
