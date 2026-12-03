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
    // ------------------------------------------------------------ plumbing

    public static Il2CppSystem.ReadOnlySpan<char> MakeSpan(string text)
    {
        text ??= string.Empty;
        var array = new Il2CppInterop.Runtime.InteropTypes.Arrays.Il2CppStructArray<char>(text.Length);
        for (var i = 0; i < text.Length; i++)
        {
            array[i] = text[i];
        }
        return new Il2CppSystem.ReadOnlySpan<char>(array);
    }

    internal static TypedValue MakeObjectTypedValue(object value)
    {
        var baseValue = (Il2CppObjectBase)value;
        try
        {
            return TypedValue.Create<Il2CppSystem.Object>(baseValue.TryCast<Il2CppSystem.Object>());
        }
        catch
        {
            var referenceValue = TypedValue.GetReferenceTypedValue();
            referenceValue.SetValue(baseValue.TryCast<Il2CppSystem.Object>());
            return referenceValue;
        }
    }

    // Values whose managed box is not a reference (numbers/dates) must not be cast.
    internal static Il2CppSystem.Object Raw(TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        var type = value.DataType?.FullName;
        if (type == "SI.Core.DynamicNumber" || type == "FM.GamePlugin.GameDate")
        {
            return null;
        }
        return value.Get();
    }

    private static InteropReference ReferenceOf(Channel channel)
    {
        if (channel == null || !channel.Ready || channel.Value == null || channel.Value.IsNull)
        {
            return null;
        }
        try
        {
            return Raw(channel.Value)?.TryCast<InteropReference>();
        }
        catch
        {
            return null;
        }
    }

    // ---------------------------------------------------- property registry

    private static PropertyIdentifierSet Registry()
    {
        if (_registry != null)
        {
            return _registry;
        }
        _registry = PropertyIdentifierSet.Instance;
        if (_registry == null)
        {
            throw new InvalidOperationException("the game property registry is unavailable");
        }
        return _registry;
    }

    /// <summary>
    /// Name -> id through the game's registry hash lookup (one native call). The old
    /// upstream-style enumeration of every registered property is only a fallback: it reads
    /// the name of every entry and is far too much work to do at request start.
    /// </summary>
    internal static uint PropertyId(string name)
    {
        if (PropertyIdCache.TryGetValue(name, out var cached))
        {
            return cached;
        }

        try
        {
            var id = Registry().GetID(MakeSpan(name));
            if (id.id != 0 && !(id == PropertyID.Invalid))
            {
                if (PropertyIdCache.Count < 512)
                {
                    PropertyIdCache[name] = id.id;
                }
                return id.id;
            }
        }
        catch
        {
            // Fall through to the registry table.
        }

        EnsurePropertyMap();
        if (PropertyIdsByName.TryGetValue(name, out var known))
        {
            return known;
        }
        throw new ArgumentException("unknown game property: " + name);
    }

    internal static string PropertyName(uint id)
    {
        try
        {
            var info = Registry().GetInfo(id);
            var name = info?.Name;
            if (!string.IsNullOrEmpty(name))
            {
                return name.Split(':')[0];
            }
        }
        catch
        {
            // Fall through to the map / PropertyID.
        }

        if (PropertyNamesById.TryGetValue(id, out var known) && !string.IsNullOrEmpty(known))
        {
            return known.Split(':')[0];
        }
        try
        {
            return new PropertyID(id).ToString().Split(':')[0];
        }
        catch
        {
            return "0x" + id.ToString("x8");
        }
    }

    private static void EnsurePropertyMap()
    {
        if (PropertyIdsByName.Count > 0)
        {
            return;
        }
        var registry = Registry();
        foreach (var pair in registry.m_idToInfo)
        {
            var name = pair.Value?.Name;
            if (string.IsNullOrEmpty(name))
            {
                continue;
            }
            PropertyIdsByName.TryAdd(name, pair.Key);
            PropertyNamesById.TryAdd(pair.Key, name);
        }
    }
}
