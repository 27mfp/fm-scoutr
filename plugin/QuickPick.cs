using System;
using System.Collections.Generic;
using FM.GamePlugin;
using SI.Core;
using SI.Interop;

namespace FmAgent;

/// <summary>
/// The bridge's <c>quick_pick</c> op: send <c>EventFmxQuickPick</c> (id 43) with the
/// <c>TeamTacticReference</c> the team selection screen has bound, the same event and reference
/// the screen's "Escolha Rápida" sends (observed live, issue #21).
///
/// The pick's player set is the game's own choice: this fills the eleven and the bench with the
/// suggestion the screen would make. The reply is the dispatch; <c>lineup_read</c> verifies the
/// slots (live 2026-11-30: one filled position became eleven).
/// </summary>
internal static class QuickPick
{
    /// <summary>The event id the tactics screen's "Escolha Rápida" sent.</summary>
    private const uint EventFmxQuickPick = 43;

    private const int MaxNodes = 20000;

    /// <summary>The first TeamTacticReference value in the bindings tree whose id pairs are set,
    /// and how many such values (by distinct id hash) the tree held.</summary>
    private static (InteropReference Reference, int Candidates) BoundTeamTactic()
    {
        var root = Inbox.BindingsInstance()?.RootNode;
        InteropReference found = null;
        var hashes = new HashSet<int>();
        var pending = new Stack<SI.Bindable.IReadOnlyNode>();
        if (root?.FirstChild is { } first)
        {
            pending.Push(first);
        }
        for (var visited = 0; pending.Count > 0 && visited < MaxNodes; visited++)
        {
            var node = pending.Pop();
            if (node.NextSibling is { } sibling) pending.Push(sibling);
            if (node.FirstChild is { } child) pending.Push(child);
            try
            {
                var team = Inbox.Raw(node.Value)?.TryCast<FM.UI.TeamTacticReference>();
                if (team == null || team.m_idHash == 0)
                {
                    continue;
                }
                hashes.Add(team.m_idHash);
                found ??= team.TryCast<InteropReference>();
            }
            catch
            {
                // a node whose value will not unwrap is not the tactic
            }
        }
        if (hashes.Count > 1)
        {
            throw new InvalidOperationException(
                "the bindings tree holds " + hashes.Count + " different bound team tactics; refusing to guess which the screen uses");
        }
        return (found, hashes.Count);
    }

    /// <summary>The bound team tactic, or a refusal naming the screen to open.</summary>
    internal static InteropReference BoundTeamTacticOrThrow() => BoundTeamTacticOrThrow(out _);

    private static InteropReference BoundTeamTacticOrThrow(out int candidates)
    {
        // The screen sends the team tactic it has bound (TeamTactic:<id>, with its id pairs
        // filled in). TeamTacticReference.GetInstance() names the same ID but carries no pairs
        // (m_idHash 0), and the game accepts and ignores an event sent with it; so the reference
        // is taken from the bindings tree, where the screen keeps the bound one.
        var (reference, count) = BoundTeamTactic();
        candidates = count;
        return reference ?? throw new InvalidOperationException(
            "no bound TeamTacticReference was found in the bindings tree: open the team selection " +
            "screen first (game_open_panel FullScreenTeamSelection)");
    }

    public static object Run()
    {
        var reference = BoundTeamTacticOrThrow(out var candidates);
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
            ["tactic_id_hash"] = reference.m_idHash,
            ["bound_references"] = candidates,
            ["verified"] = false,
            ["note"] = "the event and the reference are the screen's own; the slots are references " +
                       "this op does not read back, so the reply does not claim the eleven changed " +
                       "(game_lineup_read reports the slots)",
        };
    }
}
