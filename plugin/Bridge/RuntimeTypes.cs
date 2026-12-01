using System;
using System.Collections.Concurrent;
using System.Reflection;
using Il2CppInterop.Runtime;

namespace FmAgent;

/// <summary>
/// Runtime lookups for types this assembly deliberately does not reference. Nothing here
/// runs on the socket thread; all callers execute from the game's main thread.
/// </summary>
internal static class RuntimeTypes
{
    private static readonly ConcurrentDictionary<string, Type> TypeCache = new();
    private static readonly ConcurrentDictionary<string, IntPtr> ClassCache = new();
    private static readonly object Gate = new();

    /// <summary>Find a loaded managed type (usually a generated interop proxy).</summary>
    public static Type FindType(string fullName)
    {
        if (TypeCache.TryGetValue(fullName, out var cached))
        {
            return cached;
        }

        foreach (var assembly in AppDomain.CurrentDomain.GetAssemblies())
        {
            try
            {
                var type = assembly.GetType(fullName, false);
                if (type != null)
                {
                    TypeCache[fullName] = type;
                    return type;
                }
            }
            catch
            {
                // A broken interop assembly must not stop the scan.
            }
        }

        return null;
    }

    /// <summary>
    /// Resolve an IL2CPP class pointer without needing a compile-time type. The image name
    /// is matched by substring because BepInEx stores images as "UnityEngine.CoreModule.dll".
    /// </summary>
    public static IntPtr FindClassPointer(string imagePart, string namespaze, string name)
    {
        var key = imagePart + "|" + namespaze + "|" + name;
        if (ClassCache.TryGetValue(key, out var cached))
        {
            return cached;
        }

        lock (Gate)
        {
            if (ClassCache.TryGetValue(key, out cached))
            {
                return cached;
            }

            var pointer = IntPtr.Zero;
            try
            {
                var image = FindImage(imagePart);
                if (image != IntPtr.Zero)
                {
                    pointer = IL2CPP.il2cpp_class_from_name(image, namespaze, name);
                }
            }
            catch
            {
                // fall through to the named lookup
            }

            if (pointer == IntPtr.Zero)
            {
                foreach (var assemblyName in new[] { imagePart + ".dll", imagePart })
                {
                    try
                    {
                        pointer = IL2CPP.GetIl2CppClass(assemblyName, namespaze, name);
                        if (pointer != IntPtr.Zero)
                        {
                            break;
                        }
                    }
                    catch
                    {
                        // try next candidate
                    }
                }
            }

            if (pointer != IntPtr.Zero)
            {
                ClassCache[key] = pointer;
            }
            return pointer;
        }
    }

    private static IntPtr FindImage(string part)
    {
        try
        {
            var method = typeof(IL2CPP).GetMethod("GetIl2CppImages", BindingFlags.NonPublic | BindingFlags.Static);
            if (method == null)
            {
                return IntPtr.Zero;
            }

            if (method.Invoke(null, null) is not IntPtr[] images)
            {
                return IntPtr.Zero;
            }

            foreach (var image in images)
            {
                if (image == IntPtr.Zero)
                {
                    continue;
                }
                var name = IL2CPP.il2cpp_image_get_name_(image);
                if (!string.IsNullOrEmpty(name) && name.IndexOf(part, StringComparison.OrdinalIgnoreCase) >= 0)
                {
                    return image;
                }
            }
        }
        catch
        {
            // ignore and let the caller try IL2CPP.GetIl2CppClass
        }
        return IntPtr.Zero;
    }

    /// <summary>Build an Il2CppSystem.Type from a native class pointer (kept as object).</summary>
    public static object Il2CppTypeObject(IntPtr classPointer, string label)
    {
        var method = typeof(Il2CppType).GetMethod(
            "TypeFromPointer",
            BindingFlags.Public | BindingFlags.Static,
            null,
            new[] { typeof(IntPtr), typeof(string) },
            null);
        if (method == null)
        {
            throw new MissingMethodException("Il2CppInterop.Runtime.Il2CppType.TypeFromPointer(IntPtr, string) is missing");
        }
        return method.Invoke(null, new object[] { classPointer, label });
    }

    /// <summary>
    /// Point the managed shim's native base at UnityEngine.MonoBehaviour so ClassInjector
    /// creates a real Component subclass (see Plugin.InstallDriver).
    /// </summary>
    public static void BindShimBase(IntPtr monoBehaviourClass)
    {
        var field = typeof(Il2CppClassPointerStore<MonoBehaviourShim>).GetField(
            "NativeClassPtr",
            BindingFlags.Public | BindingFlags.Static);
        if (field == null)
        {
            throw new MissingFieldException("Il2CppClassPointerStore<T>.NativeClassPtr");
        }
        field.SetValue(null, monoBehaviourClass);
    }

    /// <summary>
    /// Keep the injected component alive across scene loads. BepInEx's AddComponent puts
    /// it on a manager GameObject in the active scene; DontDestroyOnLoad is resolved at
    /// runtime because UnityEngine.Object is not referenced at compile time.
    /// </summary>
    public static void MarkPersistent(object component)
    {
        try
        {
            var gameObject = ReadMember(component, "gameObject");
            if (gameObject == null)
            {
                return;
            }

            var objectType = FindType("UnityEngine.Object");
            if (objectType == null)
            {
                return;
            }

            foreach (var method in objectType.GetMethods(BindingFlags.Public | BindingFlags.Static))
            {
                if (method.Name == "DontDestroyOnLoad" && method.GetParameters().Length == 1)
                {
                    method.Invoke(null, new[] { gameObject });
                    return;
                }
            }
        }
        catch
        {
            // The driver still runs for the current scene.
        }
    }

    private static object ReadMember(object target, string member)
    {
        try
        {
            var type = target.GetType();
            var property = type.GetProperty(member, BindingFlags.Public | BindingFlags.Instance | BindingFlags.FlattenHierarchy);
            if (property != null && property.CanRead && property.GetIndexParameters().Length == 0)
            {
                return property.GetValue(target);
            }

            var field = type.GetField(member, BindingFlags.Public | BindingFlags.Instance | BindingFlags.FlattenHierarchy);
            if (field != null)
            {
                return field.GetValue(target);
            }
        }
        catch
        {
            // guarded
        }
        return null;
    }

    public static string UnityVersion()
    {
        try
        {
            var application = FindType("UnityEngine.Application");
            var property = application?.GetProperty("unityVersion", BindingFlags.Public | BindingFlags.Static);
            var version = property?.GetValue(null) as string;
            return string.IsNullOrEmpty(version) ? "unknown" : version;
        }
        catch
        {
            return "unknown";
        }
    }
}
