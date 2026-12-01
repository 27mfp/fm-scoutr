using System;
using System.Collections.Generic;
using System.Reflection;
using System.Text.RegularExpressions;
using Il2CppInterop.Runtime.InteropTypes;
using SI.Bindable.Reference.Core;
using SI.Interop;

namespace FmAgent;

/// <summary>
/// The bridge's <c>reference_fields</c> op: the discovery instrument that finds what the game
/// exposes before a named tool can read it. Given one <c>FM.UI</c> reference type's name, it
/// resolves the live instance (<c>GetInstance</c>), enumerates <c>GetProperties</c> and returns
/// the property NAMES — <c>game_debug_inbox_fields</c> for any reference.
///
/// Synchronous and bounded like <see cref="UiDump.Capture"/>: one instance fetch plus at most
/// <see cref="MaxProperties"/> name resolutions, all in one tick. No property channels are
/// opened, so there is nothing to sweep and no job to watchdog; values come later, by channel,
/// once the names are known.
/// </summary>
internal static class ReferenceFields
{
    private const int MaxProperties = 200;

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
}
