global using Il2CppInterop.Runtime.InteropTypes;
// Minimal public-shape stand-ins for the adapter's touched interfaces. These tests are not
// an ABI check against the build-specific game assemblies.
using System;
using System.Collections.Generic;
using System.Linq;
using SI.Bindable;
using SI.Core;
using UnityEngine.UIElements;
namespace Il2CppInterop.Runtime.InteropTypes { internal static class Ex { public static T TryCast<T>(this object o) where T : class => o as T; } }
namespace Il2CppSystem.Collections.Generic
{
    internal sealed class List<T> : System.Collections.Generic.List<T> { }
}
namespace SI.Bindable.Events { internal sealed class Unused { } }
namespace UnityEngine.UIElements
{
    internal class VisualElement
    {
        private static int nextPointer;
        public IntPtr Pointer { get; } = new(++nextPointer);
        public string name, type;
        public Type GetIl2CppType() => type switch
        {
            "broken" => throw new InvalidOperationException("stale ancestry"),
            "StreamedTable" => typeof(StreamedTable),
            "NavigableLink" => typeof(NavigableLink),
            _ => GetType()
        };
        private class StreamedTable { }
        private class NavigableLink { }
        public bool visible = true;
        private VisualElement owner;
        private readonly List<VisualElement> children = new();
        public VisualElement parent { get => owner; set { owner?.children.Remove(this); owner=value; value?.children.Add(this); } }
        public int childCount => children.Count;
        public VisualElement ElementAt(int index) => children[index];
        public VisualElement hierarchy => this;
    }
}
namespace UnityEngine
{
    internal class SIButton : VisualElement { public List<Context> Events = new(); }
    internal class Context { public int SourceKey; public List<(int key, object field)> m_bindingData = new(); }
}
namespace SI.Core
{
    internal sealed record TypedValue(object Value, Type DeclaredType = null)
    {
        public int RawReads;
        public bool ThrowOnRawRead;
        public Action OnRawRead;
        public bool HideDeclaredType;
        public bool IsNull => Value == null;
        public Type DataType => HideDeclaredType ? null : DeclaredType ?? Value?.GetType();
        public string AsString() => Value?.ToString();
    }
    internal class Record : Dictionary<uint, TypedValue>
    {
        private static int nextPointer;
        public IntPtr Pointer { get; } = new(++nextPointer);
    }
}
namespace FM.UI { internal sealed record PersonReference(string Id) { public string GetPersistentIdentity() => Id; } }
namespace SI.Bindable
{
    internal sealed class SIText : VisualElement
    {
        public SIText() { type = "SIText"; name = "primary-text"; }
        public List<TypedValue> Values = new();
        public int Reads;
        public int EmbeddedLinkCount = 1;
        public bool ThrowOnRead;
        public string text;
        public List<Record> EmbeddedRecords = new();
        public bool ThrowOnEmbeddedData;
        public Action<SIText> OnEmbeddedRead;
        public int EmbeddedReads;
        public List<Record> EmbeddedData
        {
            get
            {
                EmbeddedReads++;
                if (ThrowOnEmbeddedData) throw new InvalidOperationException("private-fixture-embedded");
                OnEmbeddedRead?.Invoke(this);
                return EmbeddedRecords;
            }
        }
        public void GetEmbeddedDataContextValues(Il2CppSystem.Collections.Generic.List<TypedValue> values)
        {
            Reads++;
            if (ThrowOnRead) throw new InvalidOperationException("private-fixture-data");
            values.AddRange(Values);
        }
    }
    internal class BindingRoot : VisualElement
    {
        public CoreValues m_core = new();
        internal class CoreValues { public List<Property> ValueProperties = new(); }
        internal sealed record Property(CellValue Value);
        internal sealed record CellValue(TypedValue TypedValue);
    }
    internal class IReadOnlyNode
    {
        public IReadOnlyNode FirstChild { get; set; }
        public IReadOnlyNode NextSibling { get; set; }
        public string Name { get; set; }
        public TypedValue Value { get; set; }
    }
    internal class Bindings
    {
        public IReadOnlyNode RootNode { get; set; }
        public class Node { public TypedValue Value; }
        public Dictionary<int,Node> Nodes = new();
        public bool TryGetNode(ref int key, out object node)
        {
            node = Nodes.GetValueOrDefault(key);
            return node != null;
        }
    }
}
namespace FmAgent
{
    internal static class Inbox
    {
        public static Bindings Tree = new();
        public static Bindings BindingsInstance() => Tree;
        public static object Raw(TypedValue v)
        {
            if (v == null) return null;
            v.RawReads++;
            v.OnRawRead?.Invoke();
            if (v.ThrowOnRawRead) throw new InvalidOperationException("private-fixture-raw");
            return v.Value;
        }
        public static string PropertyName(uint key) => key.ToString();
    }
    internal static class GameState
    {
        public static List<string> Panels = new();
        public static List<string> OpenPanels() => Panels;
    }
    internal static class UiControl
    {
        public static Dictionary<string,VisualElement> Elements = new();
        public static bool Shown(VisualElement el)
        {
            for (; el != null; el = el.parent) if (!el.visible) return false;
            return true;
        }
        public static (int Visited,bool Complete) VisitMatches(string text,string name,string type,string under,int limit,Action<VisualElement,string> visit)
        {
            // Match the optional name/type filters in Primitives/UiControl.cs.
            var matches = Elements.Where(kv => (name == null || kv.Value.name == name)
                && (type == null || kv.Value.type == type)
                && (under == null || kv.Key.StartsWith(under + "/",StringComparison.Ordinal))).ToArray();
            foreach (var kv in matches.Take(limit)) visit(kv.Value,kv.Key);
            return (Elements.Count,matches.Length < limit);
        }
    }
}
