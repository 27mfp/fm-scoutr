using System;
using System.Collections.Generic;
using System.Text.Json.Nodes;
using Il2CppInterop.Runtime.InteropTypes;
using SI.Bindable;
using SI.Bindable.Events;
using SI.Core;
using UnityEngine;
using UnityEngine.UIElements;

namespace FmAgent;

/// <summary>
/// The bridge's <c>ui_bindings</c> primitive (ADR 0011 / ADR 0012): inspect the live bound
/// events and binding roots attached to one or more UI Toolkit elements, plus optionally the
/// current screen's built subtab action entries (<c>GameWorldTabsAndBookmarksModule</c>).
///
/// Carries no football meaning of its own: it reads what the game already bound to each control
/// (<c>SIButton.Events</c>, <c>BindingRoot</c> parameters/properties, and <c>FMSubtabActionEntry</c>
/// action ids) so Rust flows can locate buttons and menu rows by identity instead of display text
/// (#93, #96).
/// </summary>
internal static class UiBindings
{
    private const int MaxPaths = 64;
    private const int MaxRecordKeys = 96;

    public static object Run(JsonObject request)
    {
        var paths = new List<string>();
        if (request["path"] is { } single)
        {
            var s = single.GetValue<string>();
            if (!string.IsNullOrWhiteSpace(s)) paths.Add(s);
        }
        if (request["paths"] is JsonArray array)
        {
            foreach (var item in array)
            {
                if (paths.Count >= MaxPaths) break;
                var s = item?.GetValue<string>();
                if (!string.IsNullOrWhiteSpace(s)) paths.Add(s);
            }
        }
        var includeSubtabs = request["subtabs"]?.GetValue<bool>() ?? false;
        var filter = request["filter"]?.GetValue<string>();
        var recordHas = new List<string>();
        if (request["record_has"] is JsonArray hasArr)
        {
            foreach (var item in hasArr)
            {
                var s = item?.GetValue<string>();
                if (!string.IsNullOrWhiteSpace(s)) recordHas.Add(s);
            }
        }
        var includeRecords = !string.IsNullOrEmpty(filter) || recordHas.Count > 0;
        var limit = Math.Clamp(request["limit"]?.GetValue<int>() ?? MaxBoundRecords, 1, 500);
        if (paths.Count == 0 && !includeSubtabs && !includeRecords)
        {
            throw new ArgumentException("ui_bindings needs path, paths, subtabs=true, filter, or record_has");
        }

        var items = new List<object>();
        foreach (var path in paths)
        {
            items.Add(InspectPath(path));
        }

        var reply = new Dictionary<string, object>
        {
            ["items"] = items,
        };
        if (includeSubtabs)
        {
            reply["subtabs"] = ReadSubtabActions();
        }
        if (includeRecords)
        {
            reply["records"] = ReadBoundRecords(filter, recordHas, limit);
        }
        return reply;
    }

    private static Dictionary<string, object> InspectPath(string path)
    {
        var element = UiControl.Resolve(path);
        var events = new List<object>();
        var bindings = new List<object>();

        // 1. Find the controlling SIButton (self, nearest ancestor up to 8 levels, or descendant).
        SIButton button = FindButton(element);
        if (button != null)
        {
            ReadButtonEvents(button, events);
        }

        // 2. Inspect any BindingRoot on the element, its ancestors up to DropdownRow / Panel,
        //    or direct children of the enclosing DropdownRow.
        var seenRoots = new HashSet<IntPtr>();
        var current = element;
        VisualElement rowContainer = null;
        for (var depth = 0; current != null && depth < 8; depth++, current = current.hierarchy.parent)
        {
            TryAddBindingRoot(current, seenRoots, bindings);
            if (current.name == "DropdownRow" || current.name == "SpeakToOptionalActionButton")
            {
                rowContainer = current;
                break;
            }
        }
        if (rowContainer != null)
        {
            CollectBindingRoots(rowContainer, seenRoots, bindings, 0, 4);
            if (events.Count == 0)
            {
                var rowButton = FindDescendantButton(rowContainer);
                if (rowButton != null) ReadButtonEvents(rowButton, events);
            }
        }

        return new Dictionary<string, object>
        {
            ["path"] = path,
            ["name"] = string.IsNullOrEmpty(element.name) ? null : element.name,
            ["events"] = events,
            ["bindings"] = bindings,
        };
    }

    private static SIButton FindButton(VisualElement element)
    {
        var current = element;
        for (var depth = 0; current != null && depth < 8; depth++, current = current.hierarchy.parent)
        {
            var btn = current.TryCast<SIButton>();
            if (btn != null) return btn;
        }
        return FindDescendantButton(element);
    }

    private static SIButton FindDescendantButton(VisualElement root)
    {
        var stack = new Stack<(VisualElement El, int Depth)>();
        stack.Push((root, 0));
        var visited = 0;
        while (stack.Count > 0 && visited < 64)
        {
            var (el, depth) = stack.Pop();
            visited++;
            var btn = el.TryCast<SIButton>();
            if (btn != null) return btn;
            if (depth >= 4) continue;
            var count = 0;
            try { count = el.childCount; } catch { }
            for (var i = count - 1; i >= 0; i--)
            {
                try
                {
                    var child = el.ElementAt(i);
                    if (child != null) stack.Push((child, depth + 1));
                }
                catch { }
            }
        }
        return null;
    }

    private static void ReadButtonEvents(SIButton button, List<object> output)
    {
        try
        {
            var list = button.Events;
            if (list == null) return;
            for (var i = 0; i < Math.Min(list.Count, 16); i++)
            {
                var ctx = list[i];
                if (ctx == null) continue;
                output.Add(DescribeEventContext(ctx));
            }
        }
        catch { }
    }

    private static Dictionary<string, object> DescribeEventContext(EventContextBase ctx)
    {
        var info = new Dictionary<string, object>
        {
            ["type"] = Safe(() => ctx.GetIl2CppType().Name),
        };

        // Read the live bound source node and binding-data entries directly from SI.Bindable.Bindings:
        // EventContextBase subclasses (such as SpeakToActionEventContext) keep their live values in
        // the bindings tree until PrepareToSend(), so reading SourceKey and m_bindingData surfaces
        // every bound action/response id without dispatching the event (#96).
        try
        {
            var bindings = Inbox.BindingsInstance();
            if (bindings != null)
            {
                var sourceKey = ctx.SourceKey;
                if (bindings.TryGetNode(ref sourceKey, out var srcObj)
                    && srcObj?.TryCast<Bindings.Node>() is { } srcNode)
                {
                    var val = DescribeTypedValue(srcNode.Value);
                    if (val != null) info["source"] = val;
                }
                var dataList = ctx.m_bindingData;
                if (dataList != null && dataList.Count > 0)
                {
                    var bound = new Dictionary<string, object>();
                    for (var i = 0; i < Math.Min(dataList.Count, 24); i++)
                    {
                        var bd = dataList[i];
                        var bk = bd.key;
                        if (bindings.TryGetNode(ref bk, out var bnObj)
                            && bnObj?.TryCast<Bindings.Node>() is { } bn)
                        {
                            var keyName = !string.IsNullOrEmpty(bd.path) ? bd.path : (bn.Name ?? i.ToString());
                            bound[keyName] = DescribeTypedValue(bn.Value);
                        }
                    }
                    if (bound.Count > 0) info["bound"] = bound;
                }
            }
        }
        catch { }

        if (ctx.TryCast<FM.UI.SpeakToActionEventContext>() is { } st)
        {
            info["event"] = Safe(() => Convert.ToInt32(st.m_event));
            info["event_name"] = Safe(() => st.m_event.ToString());
            info["response_id"] = Safe(() => (object)st.m_responseId);
            info["response_value"] = Safe(() => (object)st.m_responseValue);
            info["action_id"] = Safe(() => (object)st.m_actionId);
            info["response_action_id"] = Safe(() => (object)st.m_responseActionId);
            info["dynamic_card_id"] = Safe(() => (object)st.m_dynamicCardId);
            info["is_exit"] = Safe(() => (object)st.m_isExitButton);
            return info;
        }

        if (ctx.TryCast<FM.UI.SelectSubtabEventContext>() is { } sub)
        {
            info["panel"] = Safe(() => sub.m_subtabPanelIDLoaded?.name);
            info["object_id"] = Safe(() => (object)sub.m_objectUniqueID);
            if (sub.m_actionEntry != null && !sub.m_actionEntry.IsNull)
            {
                info["action_entry"] = DescribeTypedValue(sub.m_actionEntry);
            }
            return info;
        }

        if (ctx.TryCast<FM.UI.GenericActionEventContext>() is { } ga)
        {
            info["action_id"] = Safe(() => (object)ga.m_id);
            info["event"] = Safe(() => Convert.ToInt32(ga.m_event));
            info["event_name"] = Safe(() => ga.m_event.ToString());
            return info;
        }

        if (ctx.TryCast<FM.UI.NewsResponseActionEventContext>() is { } nr)
        {
            info["response_id"] = Safe(() => (object)nr.m_responseId);
            info["response_value"] = Safe(() => (object)nr.m_responseValue);
            info["response_action_id"] = Safe(() => (object)nr.m_responseActionId);
            return info;
        }

        if (ctx.TryCast<FM.UI.RunNewsActionEventContext>() is { } rn)
        {
            info["news_action_id"] = Safe(() => (object)rn.m_newsActionId);
            info["dynamic_card_id"] = Safe(() => (object)rn.m_dynamicCardId);
            return info;
        }

        if (ctx.TryCast<FM.GamePlugin.EventToPluginContext>() is { } ep)
        {
            info["event_id"] = Safe(() => Convert.ToInt32(ep.m_id));
            info["event_name"] = Safe(() => ep.m_id.ToString());
            return info;
        }

        return info;
    }

    private static void TryAddBindingRoot(VisualElement el, HashSet<IntPtr> seen, List<object> output)
    {
        var root = el.TryCast<BindingRoot>();
        if (root == null || !seen.Add(root.Pointer)) return;
        var entry = new Dictionary<string, object>
        {
            ["name"] = string.IsNullOrEmpty(el.name) ? null : el.name,
        };
        var values = new Dictionary<string, object>();
        try
        {
            var vp = root.m_core?.ValueProperties;
            if (vp != null)
            {
                var it = vp.GetEnumerator();
                var count = 0;
                while (it.MoveNext() && count < 16)
                {
                    count++;
                    var item = it.Current;
                    if (item == null) continue;
                    values[item.Name ?? "?"] = DescribeTypedValue(item.Value?.TypedValue);
                }
            }
        }
        catch { }
        if (values.Count > 0) entry["values"] = values;

        var refs = new Dictionary<string, object>();
        try
        {
            var rp = root.m_core?.ReferenceProperties;
            if (rp != null)
            {
                var it = rp.GetEnumerator();
                var count = 0;
                while (it.MoveNext() && count < 16)
                {
                    count++;
                    var item = it.Current;
                    if (item == null) continue;
                    refs[item.Name ?? "?"] = Safe(() => item.Type.ToString());
                }
            }
        }
        catch { }
        if (refs.Count > 0) entry["refs"] = refs;

        if (values.Count > 0 || refs.Count > 0)
        {
            output.Add(entry);
        }
    }

    private static void CollectBindingRoots(
        VisualElement el, HashSet<IntPtr> seen, List<object> output, int depth, int maxDepth)
    {
        TryAddBindingRoot(el, seen, output);
        if (depth >= maxDepth) return;
        var count = 0;
        try { count = el.childCount; } catch { }
        for (var i = 0; i < count; i++)
        {
            try
            {
                var child = el.ElementAt(i);
                if (child != null) CollectBindingRoots(child, seen, output, depth + 1, maxDepth);
            }
            catch { }
        }
    }

    private static object DescribeTypedValue(TypedValue tv)
    {
        if (tv == null || tv.IsNull) return null;
        var raw = Inbox.Raw(tv);
        if (raw == null) return Safe(() => tv.DataType?.FullName);

        if (raw.TryCast<SI.Core.Record>() is { } rec)
        {
            return DescribeRecord(rec, 0);
        }

        var typeName = Safe(() => raw.GetIl2CppType().FullName) ?? "";
        var scalar = ScalarOf(raw, typeName);
        if (scalar != null) return scalar;
        return new Dictionary<string, object>
        {
            ["type"] = typeName,
            ["text"] = Safe(() => raw.ToString()),
        };
    }

    private static Dictionary<string, object> DescribeRecord(SI.Core.Record record, int depth)
    {
        var map = new Dictionary<string, object>();
        if (record == null || depth > 3) return map;
        try
        {
            var keys = new List<uint>();
            var it = record.Keys.GetEnumerator();
            while (it.MoveNext() && keys.Count < MaxRecordKeys)
            {
                keys.Add(it.Current);
            }
            foreach (var key in keys)
            {
                TypedValue val = null;
                try { record.TryGetValue(key, out val); } catch { }
                if (val == null || val.IsNull) continue;
                var name = Inbox.PropertyName(key) ?? key.ToString();
                var raw = Inbox.Raw(val);
                if (raw == null)
                {
                    var text = Safe(() => val.AsString());
                    if (text != null)
                    {
                        if (long.TryParse(text, System.Globalization.NumberStyles.Integer,
                                System.Globalization.CultureInfo.InvariantCulture, out var num))
                            map[name] = num;
                        else if (bool.TryParse(text, out var flag))
                            map[name] = flag;
                        else
                            map[name] = text;
                    }
                    continue;
                }
                if (raw.TryCast<SI.Core.Record>() is { } nested && depth < 3)
                {
                    map[name] = DescribeRecord(nested, depth + 1);
                }
                else
                {
                    var t = Safe(() => raw.GetIl2CppType().FullName) ?? "";
                    map[name] = ScalarOf(raw, t) ?? Safe(() => val.AsString()) ?? Safe(() => raw.ToString());
                }
            }
        }
        catch { }
        return map;
    }

    private static object ScalarOf(Il2CppSystem.Object raw, string typeName)
    {
        try
        {
            if (typeName == "System.String") return Il2CppInterop.Runtime.IL2CPP.Il2CppStringToManaged(raw.Pointer);
            if (typeName == "System.Int32") return raw.Unbox<int>();
            if (typeName == "System.UInt32") return raw.Unbox<uint>();
            if (typeName == "System.Int64") return raw.Unbox<long>();
            if (typeName == "System.Boolean") return raw.Unbox<bool>();
        }
        catch { }
        return null;
    }

    private static List<object> ReadSubtabActions()
    {
        var results = new List<object>();
        foreach (var module in Resources.FindObjectsOfTypeAll<GameWorldTabsAndBookmarksModule>())
        {
            if (module == null) continue;
            var rows = module.m_currentSubtabsList?.m_builtSubmenus;
            if (rows == null) continue;
            for (var i = 0; i < Math.Min(rows.Count, 100); i++)
            {
                var row = rows[i];
                AddSubtabRow(row, null, results);
                var children = row?.ChildList;
                if (children == null) continue;
                var parentLabel = Safe(() => row.PropertyValue?.m_translationValue);
                for (var j = 0; j < Math.Min(children.Count, 100); j++)
                {
                    AddSubtabRow(children[j], parentLabel, results);
                }
            }
        }
        return results;
    }

    private static void AddSubtabRow(SIDropdownElement<PanelSubtabInfo> row, string parentLabel, List<object> output)
    {
        if (row == null) return;
        var tab = row.PropertyValue;
        if (tab == null) return;
        var entry = new Dictionary<string, object>
        {
            ["parent"] = parentLabel,
            ["label"] = Safe(() => tab.m_translationValue),
            ["disabled"] = row.Disable,
            ["panel"] = Safe(() => tab.PanelIDRef?.AssetGUID),
            ["is_action"] = Safe(() => tab.IsActionEntry),
        };
        var actionEntry = Safe(() => tab.ActionEntry);
        if (actionEntry != null)
        {
            entry["action_type"] = Safe(() => actionEntry.GetIl2CppType().Name);
            entry["is_valid"] = Safe(() => actionEntry.IsValid);
            if (actionEntry.TryCast<FM.UI.FMSubtabActionEntry>() is { } fm)
            {
                entry["action"] = Safe(() => fm.m_action.ToString());
                var rec = Safe(() => fm.m_actionRecord);
                if (rec != null && !rec.IsNull) entry["record"] = DescribeTypedValue(rec);
                var projected = Safe(() => fm.m_items);
                if (projected != null)
                {
                    var items = new List<object>();
                    for (var i = 0; i < Math.Min(projected.Count, 16); i++)
                    {
                        items.Add(DescribeTypedValue(projected[i]));
                    }
                    entry["items"] = items;
                }
            }
        }
        output.Add(entry);
    }

    private const int MaxBindingNodes = 40000;
    private const int MaxBoundRecords = 80;

    /// <summary>
    /// Synchronously walk <c>SI.Bindable.Bindings.RootNode</c> (same mechanism as <see cref="SquadRead"/>)
    /// and return every bound <see cref="SI.Core.Record"/> (directly on a node or inside a
    /// <c>List&lt;TypedValue&gt;</c>) whose binding path matches <paramref name="filter"/> and whose
    /// property names contain every entry in <paramref name="recordHas"/>.
    /// </summary>
    private static List<object> ReadBoundRecords(string filter, List<string> recordHas, int limit)
    {
        var results = new List<object>();
        var root = Inbox.BindingsInstance()?.RootNode;
        if (root == null) return results;

        var pending = new Stack<(IReadOnlyNode Node, string Path)>();
        if (root.FirstChild is { } first) pending.Push((first, ""));
        var visited = 0;
        for (; pending.Count > 0 && visited < MaxBindingNodes && results.Count < limit; visited++)
        {
            var (node, parentPath) = pending.Pop();
            if (node.NextSibling is { } sibling) pending.Push((sibling, parentPath));
            var name = node.Name;
            if (name?.StartsWith("FmAgent", StringComparison.Ordinal) == true) continue;
            var path = string.IsNullOrEmpty(name)
                ? parentPath
                : parentPath.Length == 0 ? name : parentPath + "." + name;
            if (node.FirstChild is { } child) pending.Push((child, path));
            if (!string.IsNullOrEmpty(filter) &&
                path.IndexOf(filter, StringComparison.OrdinalIgnoreCase) < 0)
            {
                continue;
            }

            Il2CppSystem.Object raw;
            try { raw = Inbox.Raw(node.Value); } catch { continue; }
            if (raw == null) continue;

            if (raw.TryCast<Record>() is { } rec)
            {
                TryCollectRecord(path, -1, rec, recordHas, results);
            }
            else if (raw.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>() is { } list)
            {
                for (var i = 0; i < Math.Min(list.Count, 32) && results.Count < limit; i++)
                {
                    try
                    {
                        var itemRaw = Inbox.Raw(list[i]);
                        if (itemRaw?.TryCast<Record>() is { } itemRec)
                        {
                            TryCollectRecord(path, i, itemRec, recordHas, results);
                        }
                    }
                    catch { }
                }
            }
        }
        return results;
    }

    private static void TryCollectRecord(
        string path, int index, Record rec, List<string> recordHas, List<object> output)
    {
        var map = DescribeRecord(rec, 0);
        if (map.Count == 0) return;
        foreach (var need in recordHas)
        {
            var found = false;
            foreach (var k in map.Keys)
            {
                if (string.Equals(k, need, StringComparison.OrdinalIgnoreCase))
                {
                    found = true;
                    break;
                }
            }
            if (!found) return;
        }
        var row = new Dictionary<string, object>
        {
            ["path"] = path,
            ["record"] = map,
        };
        if (index >= 0) row["index"] = index;
        output.Add(row);
    }

    private static T Safe<T>(Func<T> read)
    {
        try { return read(); } catch { return default; }
    }
}
