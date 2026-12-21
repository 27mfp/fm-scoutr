global using Il2CppInterop.Runtime.InteropTypes;

using System;
using System.Collections.Generic;
using System.Linq;
using SI.Bindable;
using SI.Core;
using UnityEngine.UIElements;

// These test doubles model the small already-used public API surface only; never load the
// game, its private metadata, or real profiles. Passing is not proof of a game-version ABI.
namespace Il2CppInterop.Runtime.InteropTypes
{
    internal static class Cast
    {
        public static T TryCast<T>(this object value) where T : class => value as T;
    }
}

namespace Il2CppInterop.Runtime
{
    internal static class IL2CPP
    {
        public static string Il2CppStringToManaged(IntPtr pointer) =>
            Il2CppSystem.Object.Strings[pointer];
    }
}

namespace Il2CppSystem
{
    internal class Object
    {
        public static readonly Dictionary<IntPtr, string> Strings = new();
        private static int _next;
        private readonly object _value;
        private readonly string _name;
        public IntPtr Pointer { get; } = new IntPtr(++_next);

        public Object(object value, string name = null)
        {
            _value = value;
            _name = name ?? value?.GetType().FullName;
            if (value is string text) Strings[Pointer] = text;
        }

        public AbiType GetIl2CppType() => new(_name);
        public T Unbox<T>() => (T)_value;
    }

    internal sealed record AbiType(string FullName);
}

namespace FM.UI
{
    internal sealed class PersonReference : Il2CppSystem.Object
    {
        private readonly string _identity;
        public PersonReference(string id) : base(id, "FM.UI.PersonReference") => _identity = id;
        public string GetPersistentIdentity() => _identity;
    }
}

namespace SI.Core
{
    internal class TypedValue
    {
        public Il2CppSystem.Object Raw { get; }
        private readonly string _text;
        public bool IsNull => Raw == null && _text == null;
        public Il2CppSystem.AbiType DataType { get; }

        public TypedValue(object value, string declared = null, string text = null)
        {
            _text = text;
            Raw = value as Il2CppSystem.Object ?? (value == null ? null : new Il2CppSystem.Object(value));
            DataType = new(declared ?? Raw?.GetIl2CppType().FullName);
        }

        public string AsString() => _text;
    }

    internal class Record : Il2CppSystem.Object
    {
        private readonly Dictionary<uint, TypedValue> _items = new();
        public Dictionary<uint, TypedValue>.KeyCollection Keys => _items.Keys;
        public Record() : base(null, "SI.Core.Record") { }
        public void Add(uint id, TypedValue value) => _items.Add(id, value);
        public bool TryGetValue(uint id, out TypedValue value) => _items.TryGetValue(id, out value);
    }
}

namespace UnityEngine.UIElements
{
    internal class VisualElement
    {
        private static int _next;
        public IntPtr Pointer { get; } = new IntPtr(++_next);
        public string name;
        public bool Visible = true;
        public Hierarchy hierarchy { get; } = new();
        public Panel panel;
        public Bounds worldBound = new();
        public VisualElement(string name) => this.name = name;
    }

    internal sealed class Hierarchy
    {
        public VisualElement parent;
    }

    internal sealed class Bounds
    {
        public object center = new();
    }

    internal sealed class Panel
    {
        public VisualElement Hit;
        public VisualElement Pick(object position) => Hit;
    }
}

namespace SI.Bindable
{
    internal sealed class BindingRoot : VisualElement
    {
        public Core m_core { get; } = new();
        public BindingRoot(string name) : base(name) { }
    }

    internal sealed class Core
    {
        public List<Property> ValueProperties { get; } = new();
    }

    internal sealed record Property(string Name, ValueBox Value);
    internal sealed record ValueBox(TypedValue TypedValue);

    internal sealed class IReadOnlyNode
    {
        public string Name { get; set; }
        public TypedValue Value { get; set; }
        public IReadOnlyNode FirstChild { get; set; }
        public IReadOnlyNode NextSibling { get; set; }
    }

    internal sealed class BindingsTree
    {
        public IReadOnlyNode RootNode { get; set; }
    }
}

namespace FmAgent
{
    internal static class GameState
    {
        internal static List<string> Panels = new();
        internal static List<string> OpenPanels() => Panels;
    }

    internal static class Inbox
    {
        internal static Dictionary<uint, string> Names = new();
        internal static BindingsTree Tree = new();
        internal static BindingsTree BindingsInstance() => Tree;
        internal static string PropertyName(uint key) => Names.GetValueOrDefault(key);
        internal static Il2CppSystem.Object Raw(TypedValue cell) =>
            cell?.DataType?.FullName == "SI.Core.DynamicNumber" ? null : cell?.Raw;
    }

    internal static class UiControl
    {
        internal static Dictionary<string, VisualElement> Elements = new();
        internal static bool Complete = true;
        internal static bool Shown(VisualElement el)
        {
            for (; el != null; el = el.hierarchy.parent)
                if (!el.Visible) return false;
            return true;
        }

        internal static VisualElement Resolve(string path) => Elements.TryGetValue(path, out var element)
            ? element : throw new ArgumentException("bad path");

        internal static (int Visited, bool Complete) VisitMatches(string text, string name, string type,
            string under, int limit, Action<VisualElement, string> visitor)
        {
            var matches = Elements.Where(kv => kv.Value.name == name
                && (under == null || kv.Key.StartsWith(under + "/", StringComparison.Ordinal))).ToList();
            foreach (var kv in matches.Take(limit)) visitor(kv.Value, kv.Key);
            return (matches.Count, Complete && matches.Count < limit);
        }
    }
}
