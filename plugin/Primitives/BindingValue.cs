using System;
using System.Collections.Generic;
using System.Text.Json.Nodes;
using Il2CppInterop.Runtime.InteropTypes;
using SI.Bindable;
using SI.Core;
using SI.Interop;

namespace FmAgent;

/// <summary>
/// The bridge's read-only <c>binding_value</c> primitive: resolve a path of binding node names
/// in the live bindings tree and report the value's public type/kind without exposing a person
/// identity. It carries no football meaning; callers choose the path.
/// </summary>
internal static class BindingValue
{
    private const int MaxNodes = 40000;
    private const int MaxSegments = 8;

    public static object Run(string raw)
    {
        if (JsonNode.Parse(raw) is not JsonObject request)
            throw new FormatException("binding_value takes a JSON object");
        var path = ParsePath(request["path"]);
        var (value, type, kind, candidates) = Resolve(path, requireReference: false);
        return new Dictionary<string, object>
        {
            ["found"] = value != null,
            ["type"] = type,
            ["kind"] = kind,
            ["candidates"] = candidates,
        };
    }

    internal static string[] ParsePath(JsonNode node)
    {
        if (node is not JsonArray array)
            throw new ArgumentException("path must be an array of binding node names");
        var path = new List<string>();
        foreach (var item in array)
        {
            var segment = item?.GetValue<string>()?.Trim();
            if (string.IsNullOrEmpty(segment) || segment.Length > 64)
                throw new ArgumentException("each path segment must be a non-empty binding node name");
            path.Add(segment);
            if (path.Count > MaxSegments)
                throw new ArgumentException("binding path nests deeper than " + MaxSegments);
        }
        if (path.Count == 0)
            throw new ArgumentException("path needs at least one binding node name");
        return path.ToArray();
    }

    internal static (TypedValue Value, string Type, string Kind, int Candidates) Resolve(
        string[] path, bool requireReference)
    {
        if (path == null || path.Length == 0) throw new ArgumentException("path is empty");
        var root = Inbox.BindingsInstance()?.RootNode;
        if (root?.FirstChild is not { } first)
            throw new InvalidOperationException("the bindings tree is unavailable");

        var found = new Dictionary<string, TypedValue>(StringComparer.Ordinal);
        var stack = new Stack<(IReadOnlyNode Node, int Segment)>();
        stack.Push((first, 0));
        var visited = 0;
        for (; stack.Count > 0 && visited < MaxNodes; visited++)
        {
            var (node, segment) = stack.Pop();
            try
            {
                if (node.NextSibling is { } sibling) stack.Push((sibling, segment));
            }
            catch { }

            string name;
            try { name = node.Name; } catch { continue; }
            if (name != null && name.StartsWith("FmAgent", StringComparison.Ordinal)) continue;

            var matched = name != null && string.Equals(name, path[segment], StringComparison.Ordinal);
            var next = matched ? segment + 1 : segment;
            if (matched && next == path.Length)
            {
                TypedValue value;
                try { value = node.Value; } catch { continue; }
                if (value == null || value.IsNull) continue;
                var raw = Inbox.Raw(value);
                if (requireReference && raw?.TryCast<InteropReference>() is not { m_idHash: not 0 })
                    continue;
                var key = KeyOf(value, raw);
                if (key != null && !found.ContainsKey(key)) found[key] = value;
                continue;
            }
            try
            {
                if (node.FirstChild is { } child) stack.Push((child, next));
            }
            catch { }
        }
        if (stack.Count > 0)
            throw new InvalidOperationException("the bindings scan is incomplete; refusing to guess a value");
        if (found.Count != 1)
        {
            TypedValue sample = null;
            foreach (var value in found.Values) { sample = value; break; }
            var firstType = sample?.DataType?.FullName;
            return (null, firstType, found.Count == 0 ? "none" : "ambiguous", found.Count);
        }
        TypedValue result = null;
        foreach (var value in found.Values) result = value;
        var dataType = result.DataType?.FullName ?? "?";
        var rawValue = Inbox.Raw(result);
        var isReference = rawValue?.TryCast<InteropReference>() is not null;
        return (result, dataType, isReference ? "reference" : "value", 1);
    }

    internal static (InteropReference Reference, int Candidates) ResolveType(string typeName)
    {
        var root = Inbox.BindingsInstance()?.RootNode
            ?? throw new InvalidOperationException("the bindings tree is unavailable");
        InteropReference found = null;
        var hashes = new HashSet<int>();
        var stack = new Stack<IReadOnlyNode>();
        if (root.FirstChild is { } first) stack.Push(first);
        var visited = 0;
        for (; stack.Count > 0 && visited < MaxNodes; visited++)
        {
            var node = stack.Pop();
            try
            {
                if (node.NextSibling is { } sibling) stack.Push(sibling);
                if (node.FirstChild is { } child) stack.Push(child);
            }
            catch { }
            string name;
            try { name = node.Name; } catch { continue; }
            if (name != null && name.StartsWith("FmAgent", StringComparison.Ordinal)) continue;
            try
            {
                var value = node.Value;
                if (value == null || value.IsNull) continue;
                var raw = Inbox.Raw(value);
                if (raw == null) continue;
                if (value.DataType?.FullName != typeName && raw.GetIl2CppType().FullName != typeName) continue;
                var reference = raw.TryCast<InteropReference>();
                if (reference == null || reference.m_idHash == 0) continue;
                hashes.Add(reference.m_idHash);
                found ??= reference;
            }
            catch { }
        }
        if (stack.Count != 0)
            throw new InvalidOperationException("the bindings scan is incomplete; refusing to choose a target");
        return (hashes.Count == 1 ? found : null, hashes.Count);
    }

    private static string KeyOf(TypedValue value, Il2CppSystem.Object raw)
    {
        try
        {
            if (raw?.TryCast<InteropReference>() is { m_idHash: not 0 } reference)
                return "ref:" + reference.m_idHash;
            if (raw != null) return "ptr:" + raw.Pointer;
            var text = value.AsString();
            return text == null ? null : "val:" + text;
        }
        catch
        {
            return null;
        }
    }
}
