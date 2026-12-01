using System;
using System.Collections.Generic;
using UnityEngine;
using UnityEngine.UIElements;

namespace FmAgent;

/// <summary>
/// Reads the live UI Toolkit tree with real interop types. The plugin compiles against the
/// assemblies BepInEx generated for this game build, which is why a game update needs a rebuild.
/// One malformed element must never abort the walk; what fails is reported, not swallowed.
/// </summary>
internal static class UiDump
{
    private const int MaxNodes = 2500;
    private const int MaxDepth = 16;
    private const int MaxErrors = 12;

    public static object Capture()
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

        var roots = new List<object>();
        var errors = new List<string>();
        var nodes = 0;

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
                var node = Build(root, 0, ref nodes, errors);
                if (node != null)
                {
                    roots.Add(new Dictionary<string, object>
                    {
                        ["name"] = SafeName(root, errors),
                        ["children"] = node is Dictionary<string, object> d && d["children"] is List<object> c
                            ? c.Count
                            : 0,
                        ["root"] = node,
                    });
                }
            }
            catch (Exception error)
            {
                Note(errors, "document", error);
            }
        }

        return new Dictionary<string, object>
        {
            ["documents"] = roots,
            ["nodes"] = nodes,
            ["found"] = documents.Count,
            ["errors"] = errors,
        };
    }

    private static object Build(VisualElement element, int depth, ref int count, List<string> errors)
    {
        if (element == null || depth > MaxDepth || count >= MaxNodes) return null;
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

        for (var i = 0; i < childCount && count < MaxNodes; i++)
        {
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
            var childNode = Build(child, depth + 1, ref count, errors);
            if (childNode != null) children.Add(childNode);
        }

        var type = "?";
        try { type = element.GetType().Name; } catch (Exception error) { Note(errors, "GetType", error); }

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
