using System;
using System.Collections.Generic;
using FM.GamePlugin;
using SI.Core;
using SI.Interop;

namespace FmAgent;

/// <summary>
/// The bridge's <c>quick_pick</c> op: send <c>EventFmxQuickPick</c> (id 43) with the bound
/// <c>TacticReference</c>, the same event and reference the tactics screen's "Escolha Rápida"
/// sends (observed live, issue #21).
///
/// The pick's player set is the game's own choice: this fills the eleven and the bench with the
/// suggestion the editor would show. The event carries the tactic reference and an empty
/// reference <c>TypedValue</c>; the UI's own third argument could not be read (it is the struct
/// no Harmony signature can declare), so the reply says what it dispatched and never claims the
/// slots themselves were verified — reading them back is <c>lineup_read</c>'s job.
/// </summary>
internal static class QuickPick
{
    /// <summary>The event id the tactics screen's "Escolha Rápida" sent.</summary>
    private const uint EventFmxQuickPick = 43;

    public static object Run()
    {
        var tactic = FM.UI.TacticReference.GetInstance();
        if (tactic == null)
        {
            throw new InvalidOperationException(
                "no TacticReference instance is bound: open the tactics screen (TÁTICAS > Visão geral) first");
        }
        var reference = ((Il2CppInterop.Runtime.InteropTypes.Il2CppObjectBase)tactic)
            .TryCast<InteropReference>();
        if (reference == null)
        {
            throw new InvalidOperationException("the bound tactic is not an interop reference");
        }
        var interop = SI.Core.GameSubsystems.Get<GameInteropSubsystem>();
        if (interop == null)
        {
            throw new InvalidOperationException("the game interoperability subsystem is unavailable");
        }
        var payload = TypedValue.GetReferenceTypedValue();
        try
        {
            interop.SendEvent(EventFmxQuickPick, reference, payload);
        }
        catch (Exception error)
        {
            throw new InvalidOperationException("the EventFmxQuickPick dispatch failed: " + Plugin.Describe(error));
        }
        return new Dictionary<string, object>
        {
            ["dispatched"] = true,
            ["event"] = "EventFmxQuickPick",
            ["event_id"] = EventFmxQuickPick,
            ["tactic"] = reference.Pointer.ToString("x"),
            ["verified"] = false,
            ["note"] = "the event and the reference are the screen's own; the slots are references " +
                       "this op does not read back, so the reply does not claim the eleven changed " +
                       "(lineup_read reports the slots)",
        };
    }
}
