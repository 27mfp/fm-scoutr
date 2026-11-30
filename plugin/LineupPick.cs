using System;
using System.Collections.Generic;
using FM.GamePlugin;
using SI.Core;
using SI.Interop;

namespace FmAgent;

/// <summary>
/// The bridge's <c>lineup_set</c> op: put a named player into a named team-selection slot by
/// sending <c>EventFmxTeamSelectionPickPlayer</c> (826434931) with the record the slot's dropdown
/// sends, built here instead of clicked.
///
/// The record's shape is the game's (REA, <c>TacticTeamSelectionDropdownHandlerModule</c>'s
/// handler at RVA 0x91aa10, and the live pick dump in README): the dropdown option is a
/// <c>DynamicReference</c> whose <c>ptvl</c> (1886680684) is the action — 2 is "pick this player",
/// the branch that forwards the option to event 826434931 with the dropdown's target — and whose
/// <c>qvJ6</c> (1903577654) bag carries the player as <c>plyr</c> (1886157170, an
/// <c>FM.UI.PersonReference</c>) and the slot as <c>TSix</c> (1414752632, the team selection
/// index). The target is the team tactic the screen has bound, as for <c>quick_pick</c>.
///
/// The reply is the dispatch; <c>lineup_read</c> reads the slot back.
/// </summary>
internal static class LineupPick
{
    private const uint EventFmxTeamSelectionPickPlayer = 826434931;
    private const uint ActionKey = 1886680684;      // 'ptvl'
    private const int ActionPickPlayer = 2;
    private const uint PlayerBagKey = 1903577654;   // 'qvJ6'
    private const uint PersonKey = 1886157170;      // 'plyr'
    private const uint SelectionIndexKey = 1414752632; // 'TSix'
    private const uint PlayerIndexKey = 1883858041; // 'pIdy'

    // A person's identity pair whose value is 0x1000000 | the person's PlayerIndex (live: the
    // goalkeeper 16783596 is PlayerIndex 6380 in his slot's record).
    private const uint PersonIndexPair = 1685218662;
    private const int PersonIndexTag = 0x1000000;

    public static object Run(string identity, int slot)
    {
        if (slot < 0)
        {
            throw new ArgumentException("slot is required: the team selection index game_lineup_read reports for the slot");
        }
        var person = Person(identity, out var playerIndex);
        var reference = QuickPick.BoundTeamTacticOrThrow();

        var bag = new Record();
        bag[PersonKey] = Inbox.MakeObjectTypedValue(person);
        bag[SelectionIndexKey] = TypedValue.Create(slot);
        // The game takes the player from this index, not from the reference: without it the
        // slot received PlayerIndex 0 (live, 2026-11-30).
        bag[PlayerIndexKey] = TypedValue.Create(playerIndex);
        var option = new Record();
        option[ActionKey] = TypedValue.Create(ActionPickPlayer);
        option[PlayerBagKey] = Inbox.MakeObjectTypedValue(new SI.Bindable.DynamicReference(bag));
        var payload = Inbox.MakeObjectTypedValue(new SI.Bindable.DynamicReference(option));

        var interop = GameSubsystems.Get<GameInteropSubsystem>()
            ?? throw new InvalidOperationException("the game interoperability subsystem is unavailable");
        try
        {
            interop.SendEvent(EventFmxTeamSelectionPickPlayer, reference, payload);
        }
        catch (Exception error)
        {
            throw new InvalidOperationException("the EventFmxTeamSelectionPickPlayer dispatch failed: " + Plugin.Describe(error));
        }
        return new Dictionary<string, object>
        {
            ["dispatched"] = true,
            ["event"] = "EventFmxTeamSelectionPickPlayer",
            ["event_id"] = EventFmxTeamSelectionPickPlayer,
            ["slot"] = slot,
            ["player"] = person.GetPersistentIdentity(),
            ["player_index"] = playerIndex,
            ["tactic_id_hash"] = reference.m_idHash,
            ["verified"] = false,
            ["note"] = "the record is the slot dropdown's pick, built here; game_lineup_read reports whether the slot took the player",
        };
    }

    /// <summary>A person reference from its persistent identity, <c>id:value</c> pairs joined by commas.</summary>
    private static FM.UI.PersonReference Person(string identity, out int playerIndex)
    {
        playerIndex = -1;
        if (string.IsNullOrWhiteSpace(identity))
        {
            throw new ArgumentException("player is required: a person identity such as game_lineup_read reports (id:value,id:value,…)");
        }
        var pairs = new Il2CppSystem.Collections.Generic.List<InteropReference.Pair>();
        foreach (var part in identity.Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            var colon = part.IndexOf(':');
            if (colon <= 0 || !uint.TryParse(part[..colon], out var id) || !int.TryParse(part[(colon + 1)..], out var value))
            {
                throw new ArgumentException("player identity '" + identity + "' is not id:value pairs");
            }
            pairs.Add(new InteropReference.Pair(id, value));
            if (id == PersonIndexPair && (value & ~0xFFFFFF) == PersonIndexTag)
            {
                playerIndex = value & 0xFFFFFF;
            }
        }
        if (playerIndex < 0)
        {
            throw new ArgumentException(
                "player identity '" + identity + "' has no " + PersonIndexPair + " pair carrying a player index");
        }
        var person = new FM.UI.PersonReference(pairs);
        if (person.GetPersistentIdentity() != identity.Replace(" ", ""))
        {
            throw new InvalidOperationException(
                "the person reference built from '" + identity + "' reports identity '" + person.GetPersistentIdentity() + "'");
        }
        return person;
    }
}
