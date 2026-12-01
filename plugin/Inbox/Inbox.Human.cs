// A partial of the Inbox class, whose inbox reader is ported from MadDogFG/fm27-assistant-mcp (MIT); see THIRD_PARTY_NOTICES.md.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Reflection;
using System.Text;
using System.Threading.Tasks;
using Il2CppInterop.Runtime;
using Il2CppInterop.Runtime.InteropTypes;
using SI.Bindable;
using SI.Bindable.Reference.Core;
using SI.Core;
using SI.Interop;

namespace FmAgent;

internal static partial class Inbox
{
    // ----------------------------------------------------------- find human

    /// <summary>
    /// Finds the active manager without a big scan on every request: a cached node key,
    /// then the "Human" binding path, then a one-time bounded breadth-first walk.
    /// </summary>
    private static InteropReference FindHuman()
    {
        var bindings = BindingsInstance();

        if (_humanKey != 0)
        {
            try
            {
                var key = new Bindings.Key(_humanKey);
                if (bindings.Exists(ref key))
                {
                    var value = bindings.Get(ref key);
                    var reference = Raw(value)?.TryCast<FM.UI.PersonReference>();
                    if (reference != null)
                    {
                        return reference;
                    }
                }
            }
            catch { }
            _humanKey = 0;
        }

        try
        {
            var value = bindings.Get(MakeSpan("Human"));
            var reference = Raw(value)?.TryCast<FM.UI.PersonReference>();
            if (reference != null)
            {
                return reference;
            }
        }
        catch { }

        return WalkForHuman(bindings);
    }

    private static InteropReference WalkForHuman(Bindings bindings)
    {
        var root = bindings.RootNode;
        if (root == null)
        {
            throw new InvalidOperationException("the binding tree is unavailable");
        }

        var queue = new Queue<(IReadOnlyNode Node, int Depth)>();
        queue.Enqueue((root, 0));
        var visited = 0;
        while (queue.Count > 0 && visited < MaxWalkNodes)
        {
            var (node, depth) = queue.Dequeue();
            visited++;
            if (node == null)
            {
                continue;
            }

            string name;
            try { name = node.Name; } catch { continue; }

            if (!string.IsNullOrEmpty(name) && name.StartsWith("FmAgentInbox", StringComparison.Ordinal))
            {
                continue; // never treat our own subscription roots as the manager
            }
            if (name == "Human")
            {
                var reference = Raw(node.Value)?.TryCast<FM.UI.PersonReference>();
                if (reference != null)
                {
                    try { _humanKey = node.Key.m_key; } catch { }
                    return reference;
                }
            }
            if (depth >= MaxWalkDepth)
            {
                continue;
            }

            IReadOnlyNode child;
            try { child = node.FirstChild; } catch { continue; }
            while (child != null && queue.Count < MaxWalkNodes * 2)
            {
                queue.Enqueue((child, depth + 1));
                try { child = child.NextSibling; } catch { break; }
            }
        }

        throw new InvalidOperationException("no active manager reference (no 'Human' binding node; load a save)");
    }

    // ---------------------------------------------------------- fields setup

    /// <summary>
    /// The cheap triage set is the default; the rest of the row is only read when the
    /// request asks for it (<c>"detail": true</c>).
    /// </summary>
    private static void BuildListFields(Job job)
    {
        AddField(job.Fields, "ManagerTaskTitle");
        AddField(job.Fields, "DynamicTitle");
        AddField(job.Fields, "NewsTitleString");
        AddField(job.Fields, "NewsFirstBubbleSpeechString");
        AddField(job.Fields, "NewsBodyString");
        AddField(job.Fields, "NewsItemHasBeenRead");
        AddField(job.Fields, "CanRespond");
        AddField(job.Fields, "NewsHasResponded");

        if (job.IncludeDetail)
        {
            AddField(job.Fields, "NewsItemIsImportant");
            AddField(job.Fields, "NewsItemIsPriority");
            AddField(job.Fields, "NewsItemTimeSent");
            AddField(job.Fields, "NewsItemAgeString");
            AddField(job.Fields, "ManagerTaskDeadlineDateText");
            AddField(job.Fields, "NewsItemAction");
            AddField(job.Fields, "AttachmentsNewsItem");
            AddField(job.Fields, "SpeakTo");
        }

        if (job.IncludeSender)
        {
            AddField(job.Fields, "NewsPersonSender");
        }
    }

    private static void AddField(List<Field> fields, string name)
    {
        var field = new Field { Key = name, Kind = FieldKind.Value };
        if (TryProperty(field))
        {
            fields.Add(field);
        }
    }

    private static bool TryProperty(Field field)
    {
        try
        {
            field.Id = PropertyId(field.Key);
            return true;
        }
        catch
        {
            return false;
        }
    }

    /// <summary>
    /// Resolves a chain link's property id from the source's own property list, matching the
    /// name the upstream client matches. A <c>DynamicReference</c> accepts only its actual
    /// record keys, so the global registry id is not necessarily accepted by the source.
    /// </summary>
    private static uint? SourcePropertyId(Il2CppSystem.Object source, string name)
    {
        if (source == null || string.IsNullOrEmpty(name))
        {
            return null;
        }
        try
        {
            var data = source.TryCast<SI.Bindable.Reference.Core.IDataReference>();
            if (data == null)
            {
                return null;
            }
            var properties = new Il2CppSystem.Collections.Generic.List<PropertyID>();
            data.GetProperties(properties);
            for (var i = 0; i < properties.Count; i++)
            {
                var id = properties[i].id;
                if (PropertyName(id) == name)
                {
                    return id;
                }
            }
        }
        catch
        {
            // The source did not list its properties: fall back to the global registry.
        }
        return null;
    }

    internal static List<KeyValuePair<uint, string>> EnumerateProperties(InteropReference reference, int cap)
    {
        var result = new List<KeyValuePair<uint, string>>();
        var properties = new Il2CppSystem.Collections.Generic.List<PropertyID>();
        reference.GetProperties(properties);
        for (var i = 0; i < properties.Count && result.Count < cap; i++)
        {
            var id = properties[i].id;
            var name = PropertyName(id);
            if (string.IsNullOrEmpty(name))
            {
                continue;
            }
            result.Add(new KeyValuePair<uint, string>(id, name));
        }
        return result;
    }

    private static void EnumerateFields(Job job, InteropReference row)
    {
        var seen = new Dictionary<string, int>(StringComparer.Ordinal);
        foreach (var property in EnumerateProperties(row, 256))
        {
            if (job.Fields.Count >= MaxProperties)
            {
                break;
            }
            var name = property.Value;
            if (seen.TryGetValue(name, out var count))
            {
                seen[name] = count + 1;
                name = name + "#" + (count + 1);
            }
            else
            {
                seen[name] = 1;
            }
            job.Fields.Add(new Field { Key = name, Id = property.Key, Kind = FieldKind.Value });
        }
    }
}
