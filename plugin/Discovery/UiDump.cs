using System;
using System.Collections.Generic;
using UnityEngine.UIElements;

namespace FmAgent;

/// <summary>
/// Reads the live UI Toolkit tree with real interop types. The plugin compiles against the
/// assemblies BepInEx generated for this game build, which is why a game update needs a rebuild.
/// One malformed element must never abort the walk; what fails is reported, not swallowed.
/// </summary>
internal static class UiDump
{
    private const int MaxErrors = 12;
    private const int MaxMatchedSubtrees = 16;
    private const int MaxLocateNodes = 40000;
    private const int MaxLocateDepth = 64;

    public static object Capture() => Capture(null);

    public static object Capture(string raw)
    {
        var options = DiscoveryOptions.DumpUi.Parse(raw);
        var documents = UiControl.Documents();

        var roots = new List<object>();
        var errors = new List<string>();
        var nodes = 0;
        var truncated = false;
        var found = documents.Count;

        if (string.IsNullOrEmpty(options.Under))
        {
            foreach (var document in documents)
            {
                try
                {
                    var root = document != null ? document.rootVisualElement : null;
                    if (root == null)
                    {
                        Note(errors, "root", new InvalidOperationException("rootVisualElement is null"));
                        continue;
                    }
                    var node = Build(root, 0, options.MaxDepth, options.MaxNodes, ref nodes, ref truncated, errors);
                    if (node != null)
                    {
                        roots.Add(RootEnvelope(root, null, node, errors));
                    }
                }
                catch (Exception error)
                {
                    Note(errors, "document", error);
                }
            }
        }
        else if (DiscoveryOptions.DumpUi.IsElementPath(options.Under))
        {
            var target = UiControl.Resolve(options.Under);
            found = 1;
            var node = Build(target, 0, options.MaxDepth, options.MaxNodes, ref nodes, ref truncated, errors);
            if (node != null)
            {
                roots.Add(RootEnvelope(target, options.Under, node, errors));
            }
        }
        else
        {
            var matched = LocateByNameOrPrefix(documents, options.Under, errors);
            found = matched.Count;
            foreach (var (element, path) in matched)
            {
                if (nodes >= options.MaxNodes)
                {
                    truncated = true;
                    break;
                }
                try
                {
                    var node = Build(element, 0, options.MaxDepth, options.MaxNodes, ref nodes, ref truncated, errors);
                    if (node != null)
                    {
                        roots.Add(RootEnvelope(element, path, node, errors));
                    }
                }
                catch (Exception error)
                {
                    Note(errors, "under:" + path, error);
                }
            }
        }

        var reply = new Dictionary<string, object>
        {
            ["documents"] = roots,
            ["nodes"] = nodes,
            ["found"] = found,
            ["max_depth"] = options.MaxDepth,
            ["max_nodes"] = options.MaxNodes,
            ["truncated"] = truncated,
            ["errors"] = errors,
        };
        if (!string.IsNullOrEmpty(options.Under))
        {
            reply["under"] = options.Under;
            if (roots.Count == 0)
            {
                reply["note"] = "no UI element matched under '" + options.Under + "'";
            }
        }
        return reply;
    }

    private static Dictionary<string, object> RootEnvelope(
        VisualElement root, string path, object node, List<string> errors)
    {
        var envelope = new Dictionary<string, object>
        {
            ["name"] = SafeName(root, errors),
            ["children"] = node is Dictionary<string, object> d && d["children"] is List<object> c
                ? c.Count
                : 0,
            ["root"] = node,
        };
        if (!string.IsNullOrEmpty(path))
        {
            envelope["path"] = path;
        }
        return envelope;
    }

    /// <summary>
    /// Find elements whose name matches <paramref name="under"/> (exact case-insensitive preferred;
    /// otherwise case-insensitive prefix). Descendants of already-matched elements are skipped so
    /// subtrees are not duplicated.
    /// </summary>
    private static List<(VisualElement Element, string Path)> LocateByNameOrPrefix(
        List<UIDocument> documents, string under, List<string> errors)
    {
        var exact = new List<(VisualElement Element, string Path)>();
        var prefix = new List<(VisualElement Element, string Path)>();
        var seen = new HashSet<IntPtr>();
        var visited = 0;

        for (var d = 0; d < documents.Count && visited < MaxLocateNodes; d++)
        {
            VisualElement docRoot;
            try { docRoot = documents[d]?.rootVisualElement; }
            catch (Exception error) { Note(errors, "document:" + d, error); continue; }
            if (docRoot == null) continue;

            var pending = new Stack<(VisualElement Element, string Path, int Depth)>();
            pending.Push((docRoot, d.ToString(), 0));
            while (pending.Count > 0 && visited < MaxLocateNodes)
            {
                var (element, path, depth) = pending.Pop();
                if (!seen.Add(element.Pointer)) continue;
                visited++;

                var name = SafeName(element, errors);
                if (!string.IsNullOrEmpty(name))
                {
                    if (string.Equals(name, under, StringComparison.OrdinalIgnoreCase))
                    {
                        if (exact.Count < MaxMatchedSubtrees)
                        {
                            exact.Add((element, path));
                        }
                        continue;
                    }
                    if (exact.Count == 0 &&
                        name.StartsWith(under, StringComparison.OrdinalIgnoreCase))
                    {
                        if (prefix.Count < MaxMatchedSubtrees)
                        {
                            prefix.Add((element, path));
                        }
                        continue;
                    }
                }

                if (depth >= MaxLocateDepth) continue;
                PushChildren(element, path, depth, pending);
            }
        }

        return exact.Count > 0 ? exact : prefix;
    }

    private static void PushChildren(
        VisualElement element, string path, int depth, Stack<(VisualElement Element, string Path, int Depth)> pending)
    {
        var count = 0;
        try { count = element.childCount; } catch { count = 0; }
        HashSet<IntPtr> logicalPtrs = null;
        var hCount = 0;
        try { hCount = element.hierarchy.childCount; } catch { hCount = 0; }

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

    private static object Build(
        VisualElement element,
        int depth,
        int maxDepth,
        int maxNodes,
        ref int count,
        ref bool truncated,
        List<string> errors)
    {
        if (element == null || depth > maxDepth) return null;
        if (count >= maxNodes)
        {
            truncated = true;
            return null;
        }
        count++;

        var children = new List<object>();
        var childCount = 0;
        try
        {
            childCount = element.childCount;
        }
        catch (Exception error)
        {
            Note(errors, "childCount", error);
        }

        HashSet<IntPtr> logicalPtrs = null;
        if (depth < maxDepth)
        {
            for (var i = 0; i < childCount; i++)
            {
                if (count >= maxNodes)
                {
                    truncated = true;
                    break;
                }
                VisualElement child = null;
                try
                {
                    child = element.ElementAt(i);
                }
                catch (Exception error)
                {
                    Note(errors, "ElementAt(" + i + ")", error);
                }
                if (child == null) continue;
                logicalPtrs ??= new HashSet<IntPtr>();
                logicalPtrs.Add(child.Pointer);
                var childNode = Build(child, depth + 1, maxDepth, maxNodes, ref count, ref truncated, errors);
                if (childNode != null) children.Add(childNode);
            }

            // Include non-contentContainer physical hierarchy children (e.g. shadow-DOM drawers
            // and detached overlays) that ElementAt() does not enumerate.
            var hCount = 0;
            try { hCount = element.hierarchy.childCount; } catch { hCount = 0; }
            for (var j = 0; j < hCount; j++)
            {
                if (count >= maxNodes)
                {
                    truncated = true;
                    break;
                }
                VisualElement hChild = null;
                try { hChild = element.hierarchy.ElementAt(j); } catch { }
                if (hChild == null) continue;
                if (logicalPtrs != null && logicalPtrs.Contains(hChild.Pointer)) continue;
                var childNode = Build(hChild, depth + 1, maxDepth, maxNodes, ref count, ref truncated, errors);
                if (childNode != null) children.Add(childNode);
            }
        }
        else if (childCount > 0)
        {
            truncated = true;
        }
        else
        {
            var hCount = 0;
            try { hCount = element.hierarchy.childCount; } catch { hCount = 0; }
            if (hCount > 0) truncated = true;
        }

        var type = "?";
        try { type = element.GetIl2CppType()?.Name ?? element.GetType().Name; }
        catch
        {
            try { type = element.GetType().Name; } catch (Exception error) { Note(errors, "GetType", error); }
        }

        var name = SafeName(element, errors);

        var enabled = false;
        try { enabled = element.enabledSelf; } catch (Exception error) { Note(errors, "enabledSelf", error); }

        string text = null;
        try
        {
            /* `as` compares CLR proxy types, which for a walked child is VisualElement; TryCast
             * asks the IL2CPP class hierarchy, so a Label or Button reports as a TextElement. */
            var textElement = element.TryCast<TextElement>();
            if (textElement != null) text = textElement.text;
        }
        catch (Exception error)
        {
            Note(errors, "text", error);
        }

        var node = new Dictionary<string, object>
        {
            ["type"] = type,
            ["name"] = string.IsNullOrEmpty(name) ? null : name,
            ["enabled"] = enabled,
            ["children"] = children,
        };
        if (!string.IsNullOrEmpty(text)) node["text"] = text;
        return node;
    }

    private static string SafeName(VisualElement element, List<string> errors)
    {
        try { return element.name; }
        catch (Exception error) { Note(errors, "name", error); return null; }
    }

    private static void Note(List<string> errors, string where, Exception error)
    {
        if (errors.Count >= MaxErrors) return;
        errors.Add(where + ": " + error.GetType().Name + ": " + error.Message);
    }
}
