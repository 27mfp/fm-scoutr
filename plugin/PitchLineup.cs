using System;
using System.Collections.Generic;
using SI.Bindable;
using SI.Core;

namespace FmAgent;

/// <summary>Reads the tactics screen's pitch records without opening a channel or changing a binding.</summary>
internal sealed class PitchLineup
{
    private const string Branch = "tactic-positions2";
    private const int MaxNodes = 16384;
    private const int MaxSlots = 32;

    private enum Parent { Other, Pitch, Slot }

    private readonly Stack<(IReadOnlyNode Node, Parent Parent, string Slot)> _pending = new();
    private readonly List<object> _slots = new();
    private readonly HashSet<string> _slotNames = new(StringComparer.Ordinal);
    private int _visited;
    private int _branches;
    private int _filled;
    private bool _unreadable;
    private string _note;
    private Bindings.Key _branchKey;

    public PitchLineup(IReadOnlyNode root)
    {
        if (root?.FirstChild is { } child)
        {
            _pending.Push((child, Parent.Other, null));
        }
    }

    // Keep sibling cursors on the stack so even a wide branch is visited across frame slices.
    public bool Advance(long stopAt)
    {
        while (_pending.Count > 0 && Environment.TickCount64 < stopAt)
        {
            if (_visited++ == MaxNodes)
            {
                _note = "the bindings scan reached its node limit";
                return true;
            }

            var (node, parent, slot) = _pending.Pop();
            if (node.NextSibling is { } sibling)
            {
                _pending.Push((sibling, parent, slot));
            }

            var name = node.Name;
            if (name?.StartsWith("FmAgent", StringComparison.Ordinal) == true)
            {
                continue;
            }

            var childParent = Parent.Other;
            string childSlot = null;
            if (name == Branch)
            {
                if (++_branches > 1)
                {
                    _note = "more than one pitch binding branch was present";
                    return true;
                }
                _branchKey = node.Key;
                childParent = Parent.Pitch;
            }
            else if (parent == Parent.Pitch && !string.IsNullOrEmpty(name))
            {
                childParent = Parent.Slot;
                childSlot = name;
            }
            else if (parent == Parent.Slot && name == "Position")
            {
                if (_slots.Count == MaxSlots || !_slotNames.Add(slot))
                {
                    _note = "the pitch binding branch had too many slots or repeated a slot name";
                    return true;
                }
                ReadSlot(node, slot);
            }

            if (node.FirstChild is { } child)
            {
                _pending.Push((child, childParent, childSlot));
            }
        }
        return _pending.Count == 0;
    }

    private void ReadSlot(IReadOnlyNode node, string slot)
    {
        bool? empty = null;
        string player = null;
        string note = "the Position record did not carry a readable Player entry";
        var numbers = new SortedDictionary<string, string>(StringComparer.Ordinal);
        try
        {
            var record = Inbox.Raw(node.Value)?.TryCast<Record>();
            if (record != null)
            {
                var keys = record.Keys.GetEnumerator();
                for (var i = 0; i < 64 && keys.MoveNext(); i++)
                {
                    var key = keys.Current;
                    var keyName = Inbox.PropertyName(key);
                    if (!record.TryGetValue(key, out var value))
                    {
                        continue;
                    }
                    if (keyName != "Player")
                    {
                        // The slot's own numbers (its selection index among them) as the game's
                        // own string form; references are left to their own reads.
                        if (value != null && !value.IsNull &&
                            value.DataType?.FullName is "SI.Core.DynamicNumber" or "System.Int32" or "System.Boolean")
                        {
                            try { numbers[keyName ?? key.ToString()] = value.AsString(); } catch { }
                        }
                        continue;
                    }
                    if (empty.HasValue)
                    {
                        continue;
                    }

                    // The tactics screen also uses a typed sentinel for an empty position.
                    if (value == null || value.IsNull || value.DataType?.FullName == "SI.Bindable.NullReference")
                    {
                        empty = true;
                    }
                    else
                    {
                        var person = Inbox.Raw(value)?.TryCast<FM.UI.PersonReference>();
                        player = person?.GetPersistentIdentity();
                        if (!string.IsNullOrEmpty(player))
                        {
                            empty = false;
                        }
                        else
                        {
                            note = "the Player entry did not identify a person";
                        }
                    }
                }
            }
        }
        catch (Exception error)
        {
            note = "the Position record could not be read: " + Plugin.Describe(error);
        }

        _unreadable |= !empty.HasValue;
        if (empty == false)
        {
            _filled++;
        }
        _slots.Add(new { slot, empty, player, numbers, note = empty.HasValue ? null : note });
    }

    public object Reply(Bindings bindings)
    {
        var unavailable = _note;
        if (unavailable == null && _branches == 1 && !bindings.Exists(ref _branchKey))
        {
            unavailable = "the pitch binding branch disappeared during the read";
        }
        var total = unavailable == null && _slots.Count > 0 ? (int?)_slots.Count : null;
        var verified = total.HasValue && !_unreadable;
        return new
        {
            source = Branch,
            total,
            filled = verified ? (int?)_filled : null,
            verified,
            slots = unavailable == null ? _slots.ToArray() : Array.Empty<object>(),
            note = unavailable ?? (total == null ? "no pitch position records were found" :
                _unreadable ? "at least one pitch record did not determine its Player value" : null),
        };
    }
}
