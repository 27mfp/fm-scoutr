using System;
using System.Collections.Generic;
using FM.UI;
using Il2CppInterop.Runtime.InteropTypes;
using SI.Bindable;
using SI.Core;

namespace FmAgent;

/// <summary>
/// The bridge's <c>lineup_set</c> op: put a chosen player into the slot the tactics screen has
/// selected, through the game's own bindings.
///
/// The player arrives as the identity the event log read off a pick
/// (<c>FM.UI.PersonReference</c>, e.g. <c>825307168:28,…</c>). The reference object itself is the
/// one the game delivered, remembered by <see cref="EventLog"/>; nothing is fabricated. The slot
/// is the screen's own selection (<c>TacticsTeamSelectionIndexReference.GetInstance()</c>), and its
/// node is found by pointer in the bindings tree — the same identity match the mechanism probe
/// used. The write is one <c>bindings.Set</c> with the reference's typed value; the reply is the
/// set itself, and reading the table back is how a caller confirms it.
/// </summary>
internal static class LineupSet
{
    private const int MaxWalkNodes = 4096;
    private const int MaxWalkDepth = 32;

    public static object Run(string identity)
    {
        if (string.IsNullOrWhiteSpace(identity))
        {
            throw new ArgumentException(
                "lineup_set needs the player's identity string, the one game_events reports as " +
                "value_object.record_entries[…].entries[…].identity");
        }

        var person = EventLog.FindPerson(identity.Trim());
        if (person == null)
        {
            throw new InvalidOperationException(
                "the game has not delivered a reference for " + identity.Trim() + " yet: pick that player " +
                "once on the tactics screen (right-click a slot) while game_events is recording, then retry");
        }

        TacticsTeamSelectionIndexReference slot;
        try
        {
            slot = TacticsTeamSelectionIndexReference.GetInstance();
        }
        catch (Exception error)
        {
            throw new InvalidOperationException("resolving the selected slot failed: " + Plugin.Describe(error));
        }
        if (slot == null)
        {
            throw new InvalidOperationException(
                "no slot is selected: click the position's row on the tactics screen first");
        }

        var bindings = Inbox.BindingsInstance();
        var key = FindNode(bindings, slot.Pointer);
        if (key == null)
        {
            throw new InvalidOperationException(
                "the selected slot (" + slot.Pointer.ToString("x") + ") has no node in the bindings tree");
        }

        var slotKey = key.Value;
        try
        {
            bindings.Set(ref slotKey, Inbox.MakeObjectTypedValue(person), Bindings.SetFlags.Default);
        }
        catch (Exception error)
        {
            throw new InvalidOperationException("the slot write failed: " + Plugin.Describe(error));
        }

        return new Dictionary<string, object>
        {
            ["set"] = true,
            ["slot_pointer"] = slot.Pointer.ToString("x"),
            ["player"] = identity.Trim(),
            ["verified"] = false,
            ["note"] = "the reference was set on the slot's own node; read the lineup (lineup_read or the " +
                       "table on screen) to see whether the game took it",
        };
    }

    /// <summary>A bounded walk for the node whose value is the slot itself, matched by pointer.</summary>
    private static Bindings.Key? FindNode(Bindings bindings, IntPtr pointer)
    {
        var root = bindings.RootNode;
        if (root == null)
        {
            throw new InvalidOperationException("the binding tree is unavailable");
        }
        var queue = new Queue<(IReadOnlyNode Node, int Depth)>();
        queue.Enqueue((root, 0));
        var visited = 0;
        while (queue.Count > 0 && visited < MaxWalkNodes)
        {
            var (node, depth) = queue.Dequeue();
            visited++;
            if (node == null)
            {
                continue;
            }
            string name;
            try { name = node.Name; } catch { continue; }
            // Empty names are kept: a slot node can be anonymous. Only this plugin's own
            // channels are skipped, because they hold copies, not the game's own values.
            if (name != null && name.StartsWith("FmAgent", StringComparison.Ordinal))
            {
                continue;
            }
            TypedValue value = null;
            try { value = node.Value; } catch { }
            var raw = Inbox.Raw(value);
            FM.UI.TacticsTeamSelectionIndexReference candidate = null;
            try { candidate = raw?.TryCast<FM.UI.TacticsTeamSelectionIndexReference>(); } catch { }
            if (candidate != null && candidate.Pointer == pointer)
            {
                return node.Key;
            }
            if (depth >= MaxWalkDepth)
            {
                continue;
            }
            IReadOnlyNode child;
            try { child = node.FirstChild; } catch { continue; }
            while (child != null && queue.Count < MaxWalkNodes * 2)
            {
                queue.Enqueue((child, depth + 1));
                try { child = child.NextSibling; } catch { break; }
            }
        }
        return null;
    }
}
