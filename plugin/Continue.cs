using System;
using System.Collections.Generic;
using System.Reflection;
using System.Threading.Tasks;
using FM.UI;
using Il2CppInterop.Runtime.InteropTypes;
using UnityEngine;

namespace FmAgent;

/// <summary>
/// The bridge's <c>continue_game</c> op: press the game's own Continue button, then wait for the
/// game's flow to settle and report the state it stopped in.
///
/// The dispatch is <see cref="ContinueManagerModule.ContinueGame"/> with <c>TimerType.None</c>,
/// the plain Continue-button entry; the stoppage vocabulary is the module's
/// <c>ContinueFlowState</c> field (CanContinue, NeedAction, Processing, Match, SubmitTeam, …).
/// Signatures were resolved from this install's IL2CPP metadata (REA, 2026-11-29); the TSV dumps
/// carry no parameter types.
///
/// Like the inbox reader this is a budgeted state machine, but a much smaller one: it opens no
/// property channels, so teardown is empty by construction. One counted action per tick (one
/// property read, or the single dispatch), a 10 s / 600-frame watchdog, and every failure path
/// completes the request with an error. Nothing here can leave a channel behind, and nothing
/// runs on a foreign thread.
/// </summary>
internal static class Continue
{
    private const int MaxFrames = 600;           // slow-tick log only; the watchdog is the wall deadline
    private const int JobTimeoutMs = 10000;      // watchdog: fail closed, never a partial success
    private const long StaleJobMilliseconds = 15000;
    private const int MaxTimes = 20;             // bridge clamps the schema's 100 to what a reply can wait for

    private static Job _job;

    private enum Step
    {
        Preflight,   // find the module, check it is ready to continue
        Dispatch,    // call ContinueGame once
        Wait,        // poll IsProcessing one read per tick
        Build,       // assemble the reply from what was observed
    }

    private sealed class Job
    {
        public int Requested;
        public TaskCompletionSource<object> Completion;
        public long Deadline;
        public long StartedAt;
        public int Frames;
        public Step Step = Step.Preflight;

        public ContinueManagerModule Module;
        public string FlowStateBefore;
        public int FlowStateValueBefore;
        public string FlowState;
        public int FlowStateValue;
        public int Cycles;
        public bool Processing;          // last observed IsProcessing
        public string StoppedReason;     // requested_cycles | flow_state | watchdog
        public Exception Error;
    }

    /// <summary>Start one continue request. Runs on the main thread and does no game work;
    /// the first slice runs in <see cref="Tick"/> later in the same Update.</summary>
    public static Task<object> Begin(int times)
    {
        if (_job != null)
        {
            var age = Environment.TickCount64 - _job.StartedAt;
            if (age < StaleJobMilliseconds)
            {
                throw new InvalidOperationException("another continue request is still running");
            }
            // Expire the stale job the way the inbox reader does: fail it, drop it, let the new
            // one take over. It opened no channels, so there is nothing to hand over.
            var abandoned = new TimeoutException("the previous continue request was abandoned after " + age + " ms");
            try { _job.Completion.TrySetException(abandoned); } catch { }
            _job = null;
        }

        var job = new Job
        {
            Requested = times,
            Completion = new TaskCompletionSource<object>(TaskCreationOptions.RunContinuationsAsynchronously),
            Deadline = Environment.TickCount64 + JobTimeoutMs,
            StartedAt = Environment.TickCount64,
        };
        _job = job;
        return job.Completion.Task;
    }

    /// <summary>Advances the pending job by one bounded slice; a null check when idle.</summary>
    public static void Tick()
    {
        var job = _job;
        if (job == null) return;
        try
        {
            job.Frames++;
            if (job.Step != Step.Build && Environment.TickCount64 > job.Deadline)
            {
                // Watchdog: the dispatch may already have happened, so say exactly what was seen.
                job.StoppedReason = "watchdog";
                Fail(job, new TimeoutException(
                    "the continue flow did not settle within " + JobTimeoutMs + " ms" +
                    (job.Cycles > 0 ? " after " + job.Cycles + " dispatched cycle(s)" : " before any dispatch") +
                    " (flow state " + DescribeState(job) + ", is_processing " + job.Processing + ")"));
                return;
            }
            switch (job.Step)
            {
                case Step.Preflight: Preflight(job); break;
                case Step.Dispatch: Dispatch(job); break;
                case Step.Wait: Wait(job); break;
                case Step.Build: Build(job); break;
            }
        }
        catch (Exception error)
        {
            Fail(job, error);
        }
    }

    // ------------------------------------------------------------------ steps

    private static void Preflight(Job job)
    {
        job.Module = FindModule();
        if (job.Module == null)
        {
            throw new InvalidOperationException(
                "no active in-game ContinueManagerModule was found: is a save loaded and the game world open?");
        }

        if (ModuleProperty(job.Module, "m_isInMainGameScene") is not true)
        {
            throw new InvalidOperationException(
                "the continue module is not in the main game scene: continuing only works inside a loaded career");
        }

        if (ModuleProperty(job.Module, "m_active") is not true)
        {
            throw new InvalidOperationException("the continue module is not active");
        }

        if (job.Module.IsProcessing)
        {
            throw new InvalidOperationException(
                "a continue is already processing: call again once the game's flow has settled");
        }

        (job.FlowStateBefore, job.FlowStateValueBefore) = ReadFlowState(job.Module);
        if (job.FlowStateBefore == "CanContinue")
        {
            job.Step = Step.Dispatch;
            return;
        }
        // Anything else is the game saying continue is not available right now (a dialog, a
        // pending event, a match). Report it instead of forcing a dispatch past it.
        job.StoppedReason = "flow_state";
        job.FlowState = job.FlowStateBefore;
        job.FlowStateValue = job.FlowStateValueBefore;
        job.Step = Step.Build;
    }

    private static void Dispatch(Job job)
    {
        try
        {
            job.Module.ContinueGame(ContinueManagerModule.TimerType.None);
        }
        catch (Exception error)
        {
            throw new InvalidOperationException(
                "ContinueGame(TimerType.None) failed: " + Plugin.Describe(error));
        }
        job.Cycles++;
        job.Step = Step.Wait;
    }

    private static void Wait(Job job)
    {
        job.Processing = job.Module.IsProcessing;
        if (job.Processing)
        {
            return; // one budgeted read per tick; the game's flow runs in its own frames
        }

        (job.FlowState, job.FlowStateValue) = ReadFlowState(job.Module);
        if (job.FlowState != "CanContinue" || job.Cycles >= job.Requested)
        {
            job.StoppedReason = job.FlowState == "CanContinue" ? "requested_cycles" : "flow_state";
            job.Step = Step.Build;
            return;
        }
        // The flow settled back to CanContinue and more continues were asked for: dispatch again
        // on a later tick so no frame carries two dispatches. The game itself stops this loop at
        // a match day by leaving CanContinue, so the tool never crosses one.
        job.Step = Step.Dispatch;
    }

    private static void Build(Job job)
    {
        _job = null;
        job.Completion.TrySetResult(new Dictionary<string, object>
        {
            ["dispatched"] = job.Cycles > 0,
            ["requested"] = job.Requested,
            ["cycles"] = job.Cycles,
            ["flow_state_before"] = job.FlowStateBefore,
            ["flow_state"] = job.FlowState,
            ["flow_state_value"] = job.FlowStateValue,
            ["is_processing"] = job.Processing,
            ["frames"] = job.Frames,
            ["elapsed_ms"] = Environment.TickCount64 - job.StartedAt,
            ["stopped_reason"] = job.StoppedReason,
        });
    }

    private static void Fail(Job job, Exception error)
    {
        _job = null;
        job.Error = error;
        job.Completion.TrySetException(error);
    }

    private static string DescribeState(Job job) =>
        job.FlowState ?? job.FlowStateBefore ?? "unknown";

    // ------------------------------------------------------------- game reads

    /// <summary>
    /// The one live continue module: active, in the main game scene. Upstream resolves the same
    /// way; <c>GameModules.Get&lt;T&gt;()</c> needs a generic invocation this build has not proven.
    /// </summary>
    internal static ContinueManagerModule FindModule()
    {
        ContinueManagerModule found = null;
        try
        {
            foreach (var candidate in Resources.FindObjectsOfTypeAll<ContinueManagerModule>())
            {
                if (candidate == null) continue;
                if (ModuleProperty(candidate, "m_active") is not true) continue;
                if (ModuleProperty(candidate, "m_isInMainGameScene") is not true) continue;
                if (found != null) return null; // ambiguous is unusable: fail closed
                found = candidate;
            }
        }
        catch (Exception error)
        {
            throw new InvalidOperationException("looking for the continue module failed: " + Plugin.Describe(error));
        }
        return found;
    }

    /// <summary>The module's <c>ContinueFlowState</c> field as (name, value).</summary>
    internal static (string, int) ReadFlowState(ContinueManagerModule module)
    {
        var raw = ModuleProperty(module, "m_continueState");
        if (raw == null)
        {
            return ("unknown", 0);
        }
        try
        {
            return (raw.ToString(), Convert.ToInt32(raw));
        }
        catch
        {
            return (raw.ToString(), 0);
        }
    }

    /// <summary>
    /// Read one instance property the game declares private, unwrapping the generated wrapper's
    /// <c>Value</c> when Il2CppInterop hands one back. Upstream reads these fields the same way,
    /// by name, because the interop layout differs between generator versions.
    /// </summary>
    internal static object ModuleProperty(Il2CppObjectBase target, string name)
    {
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;
        var type = target.GetType();
        object value;
        var property = type.GetProperty(name, flags);
        if (property != null)
        {
            value = property.GetValue(target);
        }
        else
        {
            var field = type.GetField(name, flags);
            if (field == null)
            {
                throw new InvalidOperationException("the continue module does not expose " + name);
            }
            value = field.GetValue(target);
        }
        if (value == null)
        {
            return null;
        }
        var valueProperty = value.GetType().GetProperty("Value", flags);
        return valueProperty != null ? valueProperty.GetValue(value) : value;
    }
}
