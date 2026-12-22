using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Text.RegularExpressions;
using Il2CppInterop.Runtime.InteropTypes;
using SI.Bindable;
using SI.Bindable.Reference.Core;
using SI.Core;
using SI.Interop;
using UnityEngine.UIElements;

namespace FmAgent;

/// <summary>
/// The bridge's <c>reference_fields</c> and <c>bound_reference_fields</c> discovery ops: inspect
/// what properties and contexts <c>FM.UI.*Reference</c> types expose in the live game without
/// opening property channels or mutating bindings.
/// </summary>
internal static class ReferenceFields
{
    private const int MaxProperties = 200;
    private const int MaxBindingNodes = 40000;
    private const int MaxUiSubtreeNodes = 5000;
    private const int MaxDiscoveredTypes = 200;
    private const int MaxSamplePaths = 5;
    private const int MaxListItemsInspected = 32;
    private const int MaxRecordKeysInspected = 96;
    private const int MaxErrors = 16;

    /// <summary>Only FM.UI reference types, so a caller cannot name an arbitrary class.</summary>
    private static readonly Regex AllowedName = new(@"^(FM\.UI\.)?[A-Za-z0-9_]{2,64}$", RegexOptions.Compiled);

    public static object Capture(string typeName)
    {
        var trimmed = (typeName ?? string.Empty).Trim();
        if (!AllowedName.IsMatch(trimmed))
        {
            throw new ArgumentException(
                "reference_fields takes one FM.UI reference type name, for example BoardRequestReference");
        }
        var fullName = trimmed.StartsWith("FM.UI.", StringComparison.Ordinal) ? trimmed : "FM.UI." + trimmed;

        var instance = LiveInstance(fullName);
        if (instance == null)
        {
            throw new InvalidOperationException(
                "the game holds no live instance of " + fullName +
                ": GetInstance() returned null — is the screen or system this reference belongs to loaded?");
        }

        var names = new List<string>();
        var reference = instance.TryCast<InteropReference>();
        if (reference != null)
        {
            foreach (var property in Inbox.EnumerateProperties(reference, MaxProperties))
            {
                names.Add(property.Value);
            }
        }
        else
        {
            // The reference bags do not all subclass SI.Interop.InteropReference; every one of
            // them exposes GetPropertyCountInternal/GetProperties(List<PropertyID>) though, so
            // the enumeration goes through the object's own methods.
            try
            {
                names = EnumerateByReflection(fullName, instance);
            }
            catch (Exception error)
            {
                throw new InvalidOperationException(
                    fullName + " resolved (clr type " + instance.GetType().FullName +
                    ") but its properties could not be enumerated: " + error.Message);
            }
        }

        return new Dictionary<string, object>
        {
            ["type"] = fullName,
            ["count"] = names.Count,
            ["properties"] = names,
            ["values"] = false,
            ["note"] = "names only: reading values needs the property channels, which is the " +
                       "next increment once these names are known",
        };
    }

    /// <summary>
    /// The bridge's read-only <c>bound_reference_fields</c> op: walk live bound
    /// <c>FM.UI.*Reference</c> instances in the active bindings tree (optionally filtered by
    /// <c>type</c> substring/name and <c>under</c> panel or path), deduplicate by runtime type,
    /// and return each type's <c>GetProperties()</c> names/types, <c>GetContexts()</c> names, and
    /// bound instance count.
    /// </summary>
    public static object CaptureBound(string raw)
    {
        var options = DiscoveryOptions.BoundReferences.Parse(raw);
        var errors = new List<string>();
        var discovered = new Dictionary<string, BoundRefAggregate>(StringComparer.Ordinal);
        var visited = 0;
        var complete = true;

        if (!string.IsNullOrEmpty(options.Under) && DiscoveryOptions.DumpUi.IsElementPath(options.Under))
        {
            var element = UiControl.Resolve(options.Under);
            CollectFromUiSubtree(element, options.Under, options.TypeFilter, discovered, ref visited, ref complete, errors);
        }
        else
        {
            var bindings = Inbox.BindingsInstance();
            var walkedPanelKey = false;

            if (!string.IsNullOrEmpty(options.Under) && Safe(() => PanelManager.Exists()))
            {
                walkedPanelKey = TryCollectFromNamedPanels(bindings, options.Under, options.TypeFilter, discovered, ref visited, ref complete, errors);
            }

            var root = bindings?.RootNode;
            if (root != null)
            {
                // When an explicit panel matched its BindingKey subtree, still scan RootNode
                // filtered by path in case the panel binds additional global/named subtrees.
                WalkBindingsNode(
                    root,
                    initialPath: "",
                    pathFilter: options.Under,
                    typeFilter: options.TypeFilter,
                    discovered: discovered,
                    visited: ref visited,
                    complete: ref complete,
                    errors: errors);
            }
            else if (!walkedPanelKey)
            {
                NoteError(errors, "bindings", new InvalidOperationException("the bindings tree is unavailable"));
            }
        }

        var types = new List<object>();
        foreach (var entry in discovered.Values.OrderBy(e => e.FullName, StringComparer.Ordinal))
        {
            types.Add(DescribeBoundType(entry, options.Limit, errors));
        }

        return new Dictionary<string, object>
        {
            ["types"] = types,
            ["type_count"] = types.Count,
            ["visited_nodes"] = visited,
            ["complete"] = complete,
            ["type_filter"] = options.TypeFilter,
            ["under"] = options.Under,
            ["limit"] = options.Limit,
            ["values"] = false,
            ["errors"] = errors,
        };
    }

    private sealed class BoundRefAggregate
    {
        public string FullName;
        public Il2CppSystem.Object Sample;
        public readonly HashSet<IntPtr> DistinctPointers = new();
        public readonly List<string> SamplePaths = new();
        public int Occurrences;
    }

    private static bool TryCollectFromNamedPanels(
        Bindings bindings,
        string under,
        string typeFilter,
        Dictionary<string, BoundRefAggregate> discovered,
        ref int visited,
        ref bool complete,
        List<string> errors)
    {
        var matchedAny = false;
        try
        {
            var manager = PanelManager.Instance;
            var openPanels = new Il2CppSystem.Collections.Generic.List<SI.Bindable.Panel>();
            manager.GetAllOpenPanels(openPanels);
            for (var i = 0; i < openPanels.Count; i++)
            {
                var panel = openPanels[i];
                if (panel == null) continue;
                var panelName = Safe(() => panel.PanelID?.name);
                var instanceName = Safe(() => panel.InstanceName);
                var matches = (!string.IsNullOrEmpty(panelName) &&
                               panelName.StartsWith(under, StringComparison.OrdinalIgnoreCase))
                           || (!string.IsNullOrEmpty(instanceName) &&
                               instanceName.StartsWith(under, StringComparison.OrdinalIgnoreCase));
                if (!matches) continue;
                matchedAny = true;

                if (bindings != null)
                {
                    try
                    {
                        var key = panel.Key;
                        if (bindings.TryGetNode(ref key, out var nodeObj)
                            && nodeObj?.TryCast<IReadOnlyNode>() is { } panelNode)
                        {
                            WalkBindingsNode(
                                panelNode,
                                initialPath: panelName ?? instanceName ?? under,
                                pathFilter: null,
                                typeFilter: typeFilter,
                                discovered: discovered,
                                visited: ref visited,
                                complete: ref complete,
                                errors: errors);
                        }
                    }
                    catch (Exception error)
                    {
                        NoteError(errors, "panel:" + (panelName ?? under), error);
                    }
                }
            }
        }
        catch (Exception error)
        {
            NoteError(errors, "PanelManager", error);
        }
        return matchedAny;
    }

    private static void CollectFromUiSubtree(
        VisualElement root,
        string rootPath,
        string typeFilter,
        Dictionary<string, BoundRefAggregate> discovered,
        ref int visited,
        ref bool complete,
        List<string> errors)
    {
        var bindings = Safe(() => Inbox.BindingsInstance());
        var seenRoots = new HashSet<IntPtr>();
        var seenElements = new HashSet<IntPtr>();
        var walkedKeys = new HashSet<ulong>();

        void InspectElement(VisualElement el, string path, ref int currentVisited, ref bool currentComplete)
        {
            if (el == null) return;
            var panel = Safe(() => el.TryCast<SI.Bindable.Panel>());
            if (panel != null && bindings != null)
            {
                try
                {
                    var key = panel.Key;
                    if (walkedKeys.Add(key.m_key)
                        && bindings.TryGetNode(ref key, out var nodeObj)
                        && nodeObj?.TryCast<IReadOnlyNode>() is { } panelNode)
                    {
                        WalkBindingsNode(
                            panelNode,
                            initialPath: Safe(() => panel.PanelID?.name) ?? path,
                            pathFilter: null,
                            typeFilter: typeFilter,
                            discovered: discovered,
                            visited: ref currentVisited,
                            complete: ref currentComplete,
                            errors: errors);
                    }
                }
                catch { }
            }

            var br = Safe(() => el.TryCast<BindingRoot>());
            if (br == null || !seenRoots.Add(br.Pointer)) return;
            try
            {
                var vp = br.m_core?.ValueProperties;
                if (vp != null)
                {
                    var it = vp.GetEnumerator();
                    var count = 0;
                    while (it.MoveNext() && count < 64)
                    {
                        count++;
                        var item = it.Current;
                        if (item == null) continue;
                        InspectTypedValue(
                            item.Value?.TypedValue,
                            path + "." + (item.Name ?? "?"),
                            typeFilter,
                            discovered,
                            ref currentComplete,
                            depth: 0);
                    }
                }
            }
            catch { }
        }

        // Check enclosing ancestors up to 8 levels for a Panel or BindingRoot.
        var ancestor = root?.hierarchy.parent;
        for (var d = 0; ancestor != null && d < 8; d++, ancestor = ancestor.hierarchy.parent)
        {
            InspectElement(ancestor, rootPath, ref visited, ref complete);
        }

        var stack = new Stack<(VisualElement El, string Path)>();
        if (root != null) stack.Push((root, rootPath));
        var uiVisited = 0;
        while (stack.Count > 0 && uiVisited < MaxUiSubtreeNodes)
        {
            var (el, path) = stack.Pop();
            if (!seenElements.Add(el.Pointer)) continue;
            uiVisited++;
            InspectElement(el, path, ref visited, ref complete);

            var childCount = 0;
            try { childCount = el.childCount; } catch { }
            for (var i = childCount - 1; i >= 0; i--)
            {
                try
                {
                    var child = el.ElementAt(i);
                    if (child != null) stack.Push((child, path + "/" + i));
                }
                catch { }
            }
        }
        if (stack.Count > 0) complete = false;
    }

    private static void WalkBindingsNode(
        IReadOnlyNode root,
        string initialPath,
        string pathFilter,
        string typeFilter,
        Dictionary<string, BoundRefAggregate> discovered,
        ref int visited,
        ref bool complete,
        List<string> errors)
    {
        var pending = new Stack<(IReadOnlyNode Node, string Path)>();
        if (root.FirstChild is { } first)
        {
            pending.Push((first, initialPath));
        }

        // Also inspect the starting node itself when walking a targeted panel node.
        if (!string.IsNullOrEmpty(initialPath) &&
            DiscoveryOptions.BoundReferences.MatchesBindingPath(initialPath, pathFilter))
        {
            try
            {
                InspectTypedValue(root.Value, initialPath, typeFilter, discovered, ref complete, depth: 0);
            }
            catch { }
        }

        for (; pending.Count > 0 && visited < MaxBindingNodes; visited++)
        {
            var (node, parentPath) = pending.Pop();
            if (node.NextSibling is { } sibling) pending.Push((sibling, parentPath));

            var name = Safe(() => node.Name);
            if (name?.StartsWith("FmAgent", StringComparison.Ordinal) == true) continue;

            var path = string.IsNullOrEmpty(name)
                ? parentPath
                : string.IsNullOrEmpty(parentPath) ? name : parentPath + "." + name;

            if (node.FirstChild is { } child) pending.Push((child, path));

            if (!DiscoveryOptions.BoundReferences.MatchesBindingPath(path, pathFilter))
            {
                continue;
            }

            try
            {
                InspectTypedValue(node.Value, path, typeFilter, discovered, ref complete, depth: 0);
            }
            catch (Exception error)
            {
                NoteError(errors, "node:" + path, error);
            }
        }

        if (pending.Count > 0) complete = false;
    }

    private static void InspectTypedValue(
        TypedValue tv,
        string bindingPath,
        string typeFilter,
        Dictionary<string, BoundRefAggregate> discovered,
        ref bool complete,
        int depth)
    {
        if (tv == null || tv.IsNull || depth > 2) return;
        var raw = Inbox.Raw(tv);
        if (raw == null) return;

        if (TryRecordReference(raw, bindingPath, typeFilter, discovered, ref complete))
        {
            return;
        }

        if (depth >= 2) return;

        if (raw.TryCast<Record>() is { } record)
        {
            var keys = record.Keys.GetEnumerator();
            for (var i = 0; i < MaxRecordKeysInspected && keys.MoveNext(); i++)
            {
                var key = keys.Current;
                if (!record.TryGetValue(key, out var val) || val == null || val.IsNull) continue;
                var keyType = Safe(() => val.DataType?.FullName);
                if (keyType is "SI.Core.DynamicNumber" or "FM.GamePlugin.GameDate"
                    or "System.String" or "System.Int32" or "System.Boolean" or "System.Single" or "System.Double")
                {
                    continue;
                }
                var keyName = Safe(() => Inbox.PropertyName(key)) ?? key.ToString();
                InspectTypedValue(val, bindingPath + "." + keyName, typeFilter, discovered, ref complete, depth + 1);
            }
            return;
        }

        if (raw.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>() is { } list)
        {
            var cap = Math.Min(list.Count, MaxListItemsInspected);
            for (var i = 0; i < cap; i++)
            {
                InspectTypedValue(list[i], bindingPath + "[" + i + "]", typeFilter, discovered, ref complete, depth + 1);
            }
        }
    }

    private static bool TryRecordReference(
        Il2CppSystem.Object raw,
        string bindingPath,
        string typeFilter,
        Dictionary<string, BoundRefAggregate> discovered,
        ref bool complete)
    {
        var fullName = Safe(() => raw.GetIl2CppType()?.FullName);
        if (string.IsNullOrEmpty(fullName) || !fullName.StartsWith("FM.UI.", StringComparison.Ordinal))
        {
            return false;
        }
        var isRef = fullName.EndsWith("Reference", StringComparison.Ordinal)
            || Safe(() => raw.TryCast<InteropReference>()) != null;
        if (!isRef)
        {
            return false;
        }
        if (!DiscoveryOptions.BoundReferences.MatchesType(fullName, typeFilter))
        {
            return true;
        }

        if (!discovered.TryGetValue(fullName, out var agg))
        {
            if (discovered.Count >= MaxDiscoveredTypes)
            {
                complete = false;
                return true;
            }
            agg = new BoundRefAggregate
            {
                FullName = fullName,
                Sample = raw,
            };
            discovered[fullName] = agg;
        }
        agg.Occurrences++;
        if (raw.Pointer != IntPtr.Zero) agg.DistinctPointers.Add(raw.Pointer);
        if (!string.IsNullOrEmpty(bindingPath) &&
            agg.SamplePaths.Count < MaxSamplePaths &&
            !agg.SamplePaths.Contains(bindingPath))
        {
            agg.SamplePaths.Add(bindingPath);
        }
        return true;
    }

    private static Dictionary<string, object> DescribeBoundType(
        BoundRefAggregate agg, int propertyLimit, List<string> errors)
    {
        var clrType = RuntimeTypes.FindType(agg.FullName);
        var typedProxy = WrapProxy(clrType, agg.Sample);
        var interop = Safe(() => agg.Sample.TryCast<InteropReference>());

        var propIds = EnumeratePropertyIds(agg.FullName, clrType, typedProxy, interop, errors);
        var totalProperties = propIds.Count;
        var cap = Math.Min(totalProperties, propertyLimit);

        var propTypeMethod = FindPropertyTypeMethod(clrType);
        var contextsMethod = FindContextsMethod(clrType);
        var allContexts = new SortedSet<string>(StringComparer.Ordinal);
        var properties = new List<object>(cap);

        for (var i = 0; i < cap; i++)
        {
            var propId = propIds[i];
            var propName = Inbox.PropertyName(propId);
            var propEntry = new Dictionary<string, object>
            {
                ["name"] = propName,
            };

            if (TryReadBindingKind(propTypeMethod, typedProxy, propId, out var kindName, out var valueType, out var isList))
            {
                propEntry["type"] = valueType;
                propEntry["kind"] = kindName;
                propEntry["is_list"] = isList;
            }

            var ctxNames = ReadContexts(contextsMethod, typedProxy, interop, propId);
            if (ctxNames.Count > 0)
            {
                propEntry["contexts"] = ctxNames;
                foreach (var ctx in ctxNames) allContexts.Add(ctx);
            }

            properties.Add(propEntry);
        }

        return new Dictionary<string, object>
        {
            ["type"] = agg.FullName,
            ["count"] = agg.DistinctPointers.Count > 0 ? agg.DistinctPointers.Count : agg.Occurrences,
            ["occurrences"] = agg.Occurrences,
            ["sample_paths"] = agg.SamplePaths,
            ["property_count"] = properties.Count,
            ["total_properties"] = totalProperties,
            ["truncated"] = totalProperties > properties.Count,
            ["contexts"] = allContexts.ToList(),
            ["properties"] = properties,
        };
    }

    private static object WrapProxy(Type clrType, Il2CppSystem.Object sample)
    {
        if (clrType == null || sample == null || sample.Pointer == IntPtr.Zero) return null;
        if (clrType.IsInstanceOfType(sample)) return sample;
        try
        {
            return Activator.CreateInstance(clrType, new object[] { sample.Pointer });
        }
        catch
        {
            return null;
        }
    }

    private static List<uint> EnumeratePropertyIds(
        string fullName,
        Type clrType,
        object typedProxy,
        InteropReference interop,
        List<string> errors)
    {
        var ids = new List<uint>();
        var seen = new HashSet<uint>();
        var list = new Il2CppSystem.Collections.Generic.List<PropertyID>();
        var invoked = false;

        if (interop != null)
        {
            try
            {
                interop.GetProperties(list);
                invoked = true;
            }
            catch { }
        }

        if (!invoked && clrType != null)
        {
            var listType = typeof(Il2CppSystem.Collections.Generic.List<PropertyID>);
            const BindingFlags staticFlags = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Static;
            const BindingFlags instanceFlags = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance;

            var method = clrType.GetMethod("GetPropertiesInternal", staticFlags, null, new[] { listType }, null)
                ?? clrType.GetMethod("GetProperties", staticFlags, null, new[] { listType }, null)
                ?? clrType.GetMethod("GetProperties", instanceFlags, null, new[] { listType }, null)
                ?? clrType.GetMethod("GetPropertiesInternal", instanceFlags, null, new[] { listType }, null);

            if (method != null)
            {
                try
                {
                    var receiver = method.IsStatic ? null : typedProxy;
                    if (method.IsStatic || receiver != null)
                    {
                        method.Invoke(receiver, new object[] { list });
                        invoked = true;
                    }
                }
                catch (Exception error)
                {
                    NoteError(errors, fullName + ".GetProperties", error);
                }
            }
        }

        if (!invoked) return ids;

        for (var i = 0; i < list.Count; i++)
        {
            var id = list[i].id;
            if (seen.Add(id)) ids.Add(id);
        }
        return ids;
    }

    private static MethodInfo FindPropertyTypeMethod(Type clrType)
    {
        if (clrType == null) return null;
        var uintParam = new[] { typeof(uint) };
        const BindingFlags staticFlags = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Static;
        const BindingFlags instanceFlags = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance;
        return clrType.GetMethod("GetPropertyTypeInternal", staticFlags, null, uintParam, null)
            ?? clrType.GetMethod("GetPropertyType", staticFlags, null, uintParam, null)
            ?? clrType.GetMethod("GetPropertyType", instanceFlags, null, uintParam, null)
            ?? clrType.GetMethod("GetPropertyTypeInternal", instanceFlags, null, uintParam, null);
    }

    private static bool TryReadBindingKind(
        MethodInfo method,
        object typedProxy,
        uint propId,
        out string kindName,
        out string valueType,
        out bool isList)
    {
        kindName = null;
        valueType = null;
        isList = false;
        if (method == null || (!method.IsStatic && typedProxy == null)) return false;
        try
        {
            var result = method.Invoke(method.IsStatic ? null : typedProxy, new object[] { propId });
            if (result is not BindingKind bk) return false;
            kindName = bk.Kind.ToString();
            isList = bk.IsList;
            if (bk.Kind == Kind.Reference)
            {
                valueType = Safe(() => bk.Reference.GetInfo()?.Name)
                    ?? Safe(() => bk.Reference.ToString()?.Split(':')[0]);
            }
            if (string.IsNullOrEmpty(valueType))
            {
                valueType = Safe(() => bk.Type?.FullName) ?? Safe(() => bk.Type?.Name);
            }
            if (string.IsNullOrEmpty(valueType))
            {
                valueType = kindName;
            }
            return true;
        }
        catch
        {
            return false;
        }
    }

    private static MethodInfo FindContextsMethod(Type clrType)
    {
        if (clrType == null) return null;
        var ctxParams = new[] { typeof(uint), typeof(Il2CppSystem.Collections.Generic.List<ContextID>) };
        const BindingFlags staticFlags = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Static;
        const BindingFlags instanceFlags = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance;
        return clrType.GetMethod("GetContextsInternal", staticFlags, null, ctxParams, null)
            ?? clrType.GetMethod("GetContexts", staticFlags, null, ctxParams, null)
            ?? clrType.GetMethod("GetContexts", instanceFlags, null, ctxParams, null)
            ?? clrType.GetMethod("GetContextsInternal", instanceFlags, null, ctxParams, null);
    }

    private static List<string> ReadContexts(
        MethodInfo method, object typedProxy, InteropReference interop, uint propId)
    {
        var contexts = new Il2CppSystem.Collections.Generic.List<ContextID>();
        var invoked = false;
        if (method != null && (method.IsStatic || typedProxy != null))
        {
            try
            {
                method.Invoke(method.IsStatic ? null : typedProxy, new object[] { propId, contexts });
                invoked = true;
            }
            catch
            {
                invoked = false;
            }
        }
        if (!invoked && interop != null)
        {
            try { interop.GetContexts(propId, contexts); } catch { }
        }

        var names = new List<string>(contexts.Count);
        for (var i = 0; i < contexts.Count; i++)
        {
            var label = Safe(() => contexts[i].ToString()?.Split(':')[0]);
            if (!string.IsNullOrEmpty(label) && !names.Contains(label))
            {
                names.Add(label);
            }
        }
        return names;
    }

    /// <summary>
    /// The live instance the native registry holds for this reference type, via the generated
    /// proxy's static GetInstance — the shape the 31 well-known roots use. An instance-shaped
    /// GetInstance would need a live receiver this op cannot conjure, so it fails closed
    /// instead of invoking on an empty pointer.
    /// </summary>
    private static Il2CppObjectBase LiveInstance(string fullName)
    {
        var proxy = RuntimeTypes.FindType(fullName);
        if (proxy == null)
        {
            throw new ArgumentException(fullName + " has no generated proxy in this install; is the type name exact?");
        }

        const BindingFlags flags = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Static;
        foreach (var method in proxy.GetMethods(flags))
        {
            if (method.Name != "GetInstance" || !method.IsStatic || method.GetParameters().Length != 0)
            {
                continue;
            }
            try
            {
                return method.Invoke(null, null) as Il2CppObjectBase;
            }
            catch (Exception error)
            {
                throw new InvalidOperationException("GetInstance() on " + fullName + " failed: " + Plugin.Describe(error));
            }
        }
        throw new InvalidOperationException(
            fullName + " exposes no static GetInstance() this build can call; the instance-shaped " +
            "form is not supported because it needs a live receiver");
    }

    /// <summary>
    /// The property names through the object's own GetProperties, for the bags that are not
    /// SI.Interop.InteropReference subclasses.
    /// </summary>
    internal static List<string> EnumerateNames(Il2CppObjectBase instance, int cap)
    {
        var names = EnumerateByReflection(instance.GetType().FullName ?? "?", instance);
        if (names.Count > cap)
        {
            names = names.GetRange(0, cap);
        }
        return names;
    }

    private static List<string> EnumerateByReflection(string fullName, Il2CppObjectBase instance)
    {
        var count = 0;
        var countMethod = instance.GetType().GetMethod(
            "GetPropertyCountInternal",
            BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance,
            null,
            Type.EmptyTypes,
            null);
        if (countMethod != null)
        {
            count = Convert.ToInt32(countMethod.Invoke(instance, null));
        }

        var list = new Il2CppSystem.Collections.Generic.List<PropertyID>();
        var listType = typeof(Il2CppSystem.Collections.Generic.List<PropertyID>);
        var getMethod = instance.GetType().GetMethod(
            "GetProperties",
            BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance,
            null,
            new[] { listType },
            null) ?? instance.GetType().GetMethod("GetProperties", new[] { listType });
        if (getMethod == null)
        {
            throw new InvalidOperationException("the type exposes no GetProperties(List<PropertyID>)");
        }
        getMethod.Invoke(instance, new object[] { list });

        var names = new List<string>();
        var cap = Math.Min(count == 0 ? MaxProperties : count, MaxProperties);
        for (var i = 0; i < list.Count && i < cap; i++)
        {
            names.Add(Inbox.PropertyName(list[i].id));
        }
        return names;
    }

    private static void NoteError(List<string> errors, string where, Exception error)
    {
        if (errors.Count < MaxErrors)
        {
            errors.Add(where + ": " + error.GetType().Name + ": " + error.Message);
        }
    }

    private static T Safe<T>(Func<T> read)
    {
        try { return read(); } catch { return default; }
    }
}
