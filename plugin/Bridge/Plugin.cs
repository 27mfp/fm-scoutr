using System.IO;
using System;
using System.Collections.Concurrent;
using System.Diagnostics;
using System.Reflection;
using System.Threading;
using BepInEx;
using BepInEx.Logging;
using BepInEx.Unity.IL2CPP;
using Il2CppInterop.Runtime;
using Il2CppInterop.Runtime.InteropTypes;

namespace FmAgent;

/// <summary>
/// Minimal BepInEx 6 (IL2CPP) bridge for Football Manager 27.
///
/// There are no game types in this assembly: every UnityEngine/UIElements member is
/// resolved at runtime through reflection or Il2CppInterop. Requests arrive on a
/// background TCP thread and are executed by <see cref="Update"/>, i.e. on the game's
/// main thread, never on the socket thread.
/// </summary>
[BepInPlugin(Guid, "FmAgent", Version)]
public class Plugin : BasePlugin
{
    public const string Guid = "com.fmscoutr.fmagent";
    public const string Version = "0.1.0";

    public static Plugin Instance { get; private set; }

    /// <summary>Managed thread id that last ran the game's Update loop.</summary>
    internal static int MainThreadId;

    internal static bool IsMainThread => Environment.CurrentManagedThreadId == Volatile.Read(ref MainThreadId);

    private TcpBridge _bridge;
    private bool _stopped;

    public bool DriverInstalled { get; private set; }

    public override void Load()
    {
        Instance = this;
        MainThreadId = Environment.CurrentManagedThreadId;

        Log.LogInfo($"[FmAgent] loading v{Version}");

        // Safety switch: a file next to the plugin disables it without touching the game.
        var off = Path.Combine(
            Path.GetDirectoryName(typeof(Plugin).Assembly.Location) ?? ".", "off");
        if (File.Exists(off))
        {
            Log.LogWarning($"[FmAgent] {off} exists: the bridge stays off");
            return;
        }

        _bridge = new TcpBridge(Log);
        _bridge.Start();

        InstallDriver();
        SkipIntro.Install(Log);

        Log.LogInfo($"[FmAgent] ready (bridge port {_bridge.Port}, main-thread driver {(DriverInstalled ? "installed" : "unavailable")})");
    }

    /// <summary>Drains the bounded action queue. Called from the injected driver's Update.</summary>
    public void Update()
    {
        Volatile.Write(ref MainThreadId, Environment.CurrentManagedThreadId);
        try
        {
            MainThread.Drain();
            Inbox.Tick();
            Continue.Tick();
            LoadCareer.Tick();
            OpenTab.Tick();
            SkipIntro.Tick();
        }
        catch (Exception ex)
        {
            Log.LogError("[FmAgent] update loop: " + Describe(ex));
        }
    }

    public override bool Unload()
    {
        Shutdown();
        return true;
    }

    internal void Shutdown()
    {
        if (_stopped)
        {
            return;
        }
        _stopped = true;
        SkipIntro.Shutdown();
        try
        {
            _bridge?.Stop();
        }
        catch (Exception ex)
        {
            Log.LogError("[FmAgent] shutdown: " + Describe(ex));
        }
        Log.LogInfo("[FmAgent] stopped");
    }

    private void InstallDriver()
    {
        try
        {
            // BepInEx 6.0.0-be.793 ships no BaseUnityPlugin: the only plugin base is
            // BasePlugin, which is not a MonoBehaviour. Inject one whose native parent
            // is UnityEngine.MonoBehaviour. The parent type is found at runtime, so this
            // assembly still compiles without generated interop assemblies.
            var monoBehaviour = RuntimeTypes.FindClassPointer("UnityEngine.CoreModule", "UnityEngine", "MonoBehaviour");
            if (monoBehaviour == IntPtr.Zero)
            {
                Log.LogWarning("[FmAgent] UnityEngine.MonoBehaviour not found; main-thread driver disabled (is BepInEx/interop generated yet?)");
                return;
            }

            RuntimeTypes.BindShimBase(monoBehaviour);
            var driver = AddComponent<FmAgentBehaviour>();
            RuntimeTypes.MarkPersistent(driver);
            DriverInstalled = true;
            Log.LogInfo("[FmAgent] main-thread driver installed");
        }
        catch (Exception ex)
        {
            Log.LogError("[FmAgent] main-thread driver install failed: " + Describe(ex));
        }
    }

    internal static string Describe(Exception ex)
    {
        var current = ex;
        while ((current is TargetInvocationException || current is AggregateException) && current.InnerException != null)
        {
            current = current.InnerException;
        }
        return current.GetType().Name + ": " + current.Message;
    }
}

/// <summary>
/// Bounded action queue. Only the game's Update thread dequeues.
/// </summary>
internal static class MainThread
{
    private const int Capacity = 256;
    private const int MaxActionsPerTick = 64;
    private static readonly long DrainBudgetTicks = Stopwatch.Frequency * 4 / 1000;
    private static readonly ConcurrentQueue<Action> Queue = new();
    private static int _queued;

    public static int Pending => Volatile.Read(ref _queued);

    public static bool TryEnqueue(Action action)
    {
        if (action == null)
        {
            return false;
        }

        if (Interlocked.Increment(ref _queued) > Capacity)
        {
            Interlocked.Decrement(ref _queued);
            return false;
        }

        Queue.Enqueue(action);
        return true;
    }

    public static int Drain()
    {
        var handled = 0;
        var started = Stopwatch.GetTimestamp();
        while (handled < MaxActionsPerTick &&
               (handled == 0 || Stopwatch.GetTimestamp() - started < DrainBudgetTicks))
        {
            if (!Queue.TryDequeue(out var action))
            {
                break;
            }

            Interlocked.Decrement(ref _queued);
            handled++;
            try
            {
                action();
            }
            catch (Exception ex)
            {
                Plugin.Instance?.Log.LogError("[FmAgent] main-thread action failed: " + Plugin.Describe(ex));
            }
        }
        return handled;
    }
}

/// <summary>
/// Native base for the injected component. ClassInjector reads the native class pointer
/// of this type's base; <see cref="RuntimeTypes.BindShimBase"/> points it at MonoBehaviour.
/// </summary>
internal abstract class MonoBehaviourShim : Il2CppObjectBase
{
    protected MonoBehaviourShim(IntPtr pointer) : base(pointer)
    {
    }
}

/// <summary>Unity calls these messages on the game's main thread.</summary>
internal sealed class FmAgentBehaviour : MonoBehaviourShim
{
    public FmAgentBehaviour(IntPtr pointer) : base(pointer)
    {
    }

    private void Awake()
    {
        Plugin.Instance?.Log.LogInfo("[FmAgent] driver awake");
    }

    private void Update()
    {
        Plugin.Instance?.Update();
    }

    private void OnDestroy()
    {
        Plugin.Instance?.Shutdown();
    }
}
