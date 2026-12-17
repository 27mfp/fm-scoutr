global using Il2CppInterop.Runtime.InteropTypes;

using System;
using System.Collections.Generic;
using System.Linq;
using SI.UI;
using UnityEngine.UIElements;

namespace Il2CppInterop.Runtime.InteropTypes
{
    internal static class Cast
    {
        public static T TryCast<T>(this object value) where T : class => value as T;
    }
}

namespace UnityEngine.UIElements
{
    internal class VisualElement
    {
        private static int next;
        public IntPtr Pointer { get; } = new(++next);
        public string name, Kind, Caption;
        public bool Visible = true, enabledInHierarchy = true;
        public VisualElement parent { get; private set; }
        private readonly List<VisualElement> children = new();
        public VisualElement hierarchy => this;
        public int childCount => children.Count;
        public VisualElement ElementAt(int index) => children[index];
        public Panel panel;
        public Bounds worldBound = new();
        public VisualElement(string name = null, string kind = "VisualElement", string caption = null)
        { this.name = name; Kind = kind; Caption = caption; }
        public void Attach(VisualElement owner)
        {
            parent?.children.Remove(this);
            parent = owner;
            owner?.children.Add(this);
        }
    }

    internal sealed class Bounds { public object center = new(); }
    internal sealed class Panel { public VisualElement Hit; public VisualElement Pick(object _) => Hit; }
}

namespace SI.UI
{
    internal sealed class NavigatableVisualElement : VisualElement
    {
        public bool CanSubmit = true;
        public int Submits;
        public int ControllerSubmits;
        public NavigatableVisualElement(string kind = "DropdownRow") : base(kind: kind) { }
        public void Submit() => Submits++;
    }
}

namespace FmAgent
{
    internal static class GameState
    {
        public static List<string> Panels = new();
        public static List<string> OpenPanels() => Panels;
    }

    internal static partial class UiControl
    {
        public static readonly Dictionary<string, VisualElement> Elements = new();
        public static bool Complete = true;
        private static string Text(VisualElement element) => element.Caption;
        private static string TypeName(VisualElement element) => element.Kind;
        private static void SendSubmit(NavigatableVisualElement row) => row.ControllerSubmits++;
        internal static VisualElement Resolve(string path) => Elements.TryGetValue(path, out var value)
            ? value : throw new InvalidOperationException("test path not found");
        internal static bool Shown(VisualElement element)
        {
            for (var el = element; el != null; el = el.parent) if (!el.Visible) return false;
            return true;
        }
        internal static (int Visited, bool Complete) VisitMatches(string text, string name, string type,
            string under, int limit, Action<VisualElement, string> action)
        {
            var matches = Elements.Where(p =>
                (text == null || p.Value.Caption?.Contains(text) == true)
                && (name == null || p.Value.name == name)
                && (type == null || p.Value.Kind == type)
                && (under == null || p.Key == under || p.Key.StartsWith(under + "/", StringComparison.Ordinal)))
                .ToArray();
            foreach (var (path, node) in matches.Take(limit)) action(node, path);
            return (Elements.Count, Complete && matches.Length < limit);
        }
    }
}
