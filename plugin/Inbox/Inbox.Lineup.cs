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
    // ------------------------------------------------------------ lineup walk

    // The slot properties the live game named on the bound FM.UI.TacticReference
    // (reference_fields, issue #21). Names, never ids: every id is resolved from the
    // reference's own list and the game's registry at read time.
    private static readonly (string Name, bool Grid)[] LineupLists =
    {
        ("FirstTeamPlayerSlots", true),   // one entry per selection slot
        ("FirstTeamPlayers", false),      // only the players the selection holds
    };

    // Single-value slot properties. They describe the slot the screen has selected, not the
    // grid, so they are reported as they come and never summed into a count.
    private static readonly string[] LineupScalars =
    {
        "IsPlayerOnPitch", "IsPlayerOnBench", "TacticsSlotValue",
    };

    private const int LineupTimeoutMs = 2500;   // one property that never arrives ends as "not delivered"
    private const int MaxLineupSlots = 32;      // entries described in the reply (the count itself is not capped)
    private const int MaxLineupCount = 200;     // entries the counting loop inspects before it stops
    private const int MaxSlotProperties = 24;   // names listed for a slot object the grid holds

    private static void LogLineup(string message)
    {
        try { Plugin.Instance?.Log.LogInfo("[FmAgent] lineup: " + message); } catch { }
    }

    /// <summary>
    /// The bound tactic instance, from the game's own registry — the same source
    /// <c>tactics_set</c> writes through, so no Human/Team context is resolved here: the
    /// tactic reference is not a child of the manager's bindings.
    /// </summary>
    private static bool LineupSourceStep(Job job)
    {
        if (job.LineupSourceTried)
        {
            return false;
        }
        job.LineupSourceTried = true;
        job.Budget--;

        Il2CppObjectBase tactic;
        try
        {
            tactic = FM.UI.TacticReference.GetInstance();
        }
        catch (Exception error)
        {
            return LineupFail(job, "resolving the TacticReference instance failed: " + Plugin.Describe(error));
        }
        if (tactic == null)
        {
            // Fail closed: no bound tactic means no selection to describe, and "0 filled"
            // would be a claim about a screen that is not open.
            return LineupFail(job,
                "no TacticReference instance is bound: open the tactics screen (TÁTICAS > Visão geral) first");
        }
        try
        {
            job.LineupCursor = tactic.TryCast<Il2CppSystem.Object>();
            job.LineupTactic = tactic.Pointer.ToString("x");
        }
        catch (Exception error)
        {
            return LineupFail(job,
                "the bound TacticReference could not be used as a property source: " + Plugin.Describe(error));
        }

        LogLineup("source ready " + job.LineupTactic);
        job.Step = Step.LineupLists;
        return true;
    }

    /// <summary>
    /// One slot-list property per channel: open it, wait at most <see cref="LineupTimeoutMs"/>
    /// for the game to deliver a value, read what arrived, sweep the channel.
    /// </summary>
    private static bool LineupListsStep(Job job)
    {
        if (job.LineupPending != null)
        {
            var channel = job.LineupPending;
            if (!channel.Ready)
            {
                if (Environment.TickCount64 - job.LineupStartedAt < LineupTimeoutMs)
                {
                    return false;
                }
                job.LineupPending = null;
                job.Sweep.Add(channel);
                RecordLineupRead(job, channel.Name, false, null, null,
                    "the game did not deliver the property within " + LineupTimeoutMs + " ms");
                job.LineupListCursor++;
                return true;
            }

            job.LineupPending = null;
            job.Sweep.Add(channel);
            job.Budget--;
            try
            {
                CaptureLineupList(job, channel, LineupLists[job.LineupListCursor].Grid);
            }
            catch (Exception error)
            {
                RecordLineupRead(job, channel.Name, true, null, null,
                    "the delivered value could not be read: " + Plugin.Describe(error));
            }
            job.LineupListCursor++;
            return true;
        }

        if (job.LineupListCursor >= LineupLists.Length)
        {
            job.Step = Step.LineupScalars;
            return true;
        }

        job.Budget--;
        var property = LineupLists[job.LineupListCursor].Name;
        var id = LineupPropertyId(job, property);
        if (!id.HasValue)
        {
            RecordLineupRead(job, property, false, null, null,
                "the bound tactic does not carry this property name and this build does not register it");
            job.LineupListCursor++;
            return true;
        }
        if (!ReferenceAccepts(job.LineupCursor, id.Value))
        {
            RecordLineupRead(job, property, false, null, null,
                "the bound tactic does not accept the property (AcceptsProperty false)");
            job.LineupListCursor++;
            return true;
        }

        var missing = UnsuppliedContexts(RequiredContexts(job.LineupCursor, id.Value));
        if (missing.Count > 0)
        {
            RecordLineupRead(job, property, false, null, null,
                "the property declares context(s) this read path does not supply: " + string.Join(", ", missing));
            job.LineupListCursor++;
            return true;
        }

        var field = new Field { Key = property, Id = id.Value, Kind = FieldKind.Value };
        Channel opened;
        try
        {
            opened = OpenChannel(job, job.LineupCursor, field, null, null);
        }
        catch (Exception error)
        {
            RecordLineupRead(job, property, false, null, null,
                "the property channel could not be opened: " + Plugin.Describe(error));
            job.LineupListCursor++;
            return true;
        }

        job.LineupPending = opened;
        job.LineupStartedAt = Environment.TickCount64;
        return true;
    }

    /// <summary>
    /// The single-value slot properties, read directly through the reference's own
    /// <c>TryGetValue(uint, out int)</c> — the same read the tactic write verifies with. No
    /// channel and no wait: a value that is not an integer stays null with the reason.
    /// </summary>
    private static bool LineupScalarsStep(Job job)
    {
        while (job.Budget > 0 && job.LineupScalarCursor < LineupScalars.Length)
        {
            job.Budget--;
            var property = LineupScalars[job.LineupScalarCursor++];
            job.LineupScalars[property] = null;

            var id = LineupPropertyId(job, property);
            if (!id.HasValue)
            {
                RecordLineupRead(job, property, false, "scalar", null,
                    "the bound tactic does not carry this property name and this build does not register it");
                continue;
            }
            var reference = ReferenceOfCursor(job.LineupCursor);
            if (reference == null)
            {
                RecordLineupRead(job, property, false, "scalar", null,
                    "the tactic instance is not an interop reference");
                continue;
            }
            try
            {
                if (!reference.AcceptsProperty(id.Value))
                {
                    RecordLineupRead(job, property, false, "scalar", null,
                        "the bound tactic does not accept the property (AcceptsProperty false)");
                    continue;
                }
                if (reference.TryGetValue(id.Value, out var number))
                {
                    job.LineupScalars[property] = number;
                    RecordLineupRead(job, property, true, "scalar", null,
                        "one integer from the reference's own read: it describes the slot the screen has " +
                        "selected, not the whole grid");
                }
                else
                {
                    RecordLineupRead(job, property, false, "scalar", null,
                        "the reference returned no integer for it (TryGetValue false)");
                }
            }
            catch (Exception error)
            {
                RecordLineupRead(job, property, false, "scalar", null,
                    "the direct read failed: " + Plugin.Describe(error));
            }
        }

        if (job.LineupScalarCursor < LineupScalars.Length)
        {
            return false;
        }

        job.Step = Step.LineupPitch;
        return true;
    }

    private static bool LineupPitchStep(Job job, long stopAt)
    {
        try
        {
            var bindings = BindingsInstance();
            job.LineupPitch ??= new PitchLineup(bindings.RootNode);
            if (!job.LineupPitch.Advance(stopAt))
            {
                return false;
            }
            job.LineupPitchReply = job.LineupPitch.Reply(bindings);
        }
        catch (Exception error)
        {
            RecordLineupRead(job, "tactic-positions2", false, null, null,
                "the pitch binding read failed: " + Plugin.Describe(error));
        }

        job.Reply = BuildLineupReply(job);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    /// <summary>
    /// Reads what the delivered slot value actually is. A list of player references is
    /// counted and named; a list of slot objects is reported by type and its own property
    /// names, with no filled count invented for it.
    /// </summary>
    private static void CaptureLineupList(Job job, Channel channel, bool grid)
    {
        var property = channel.Name;
        var raw = Raw(channel.Value);
        if (raw == null)
        {
            RecordLineupRead(job, property, true, "null", null,
                "the game delivered an empty value, so this selection carries no such list yet");
            return;
        }

        var shape = TypeName(raw);
        var list = raw.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
        var record = list == null ? raw.TryCast<SI.Core.Record>() : null;
        if (list == null && record == null)
        {
            RecordLineupRead(job, property, true, shape, null,
                "the property delivered one " + shape + " value, not a list of slots");
            return;
        }

        var count = list != null ? list.Count : record.Count;
        if (count == 0)
        {
            // An empty list is readable, but it cannot say whether the selection is empty or
            // simply not materialised yet, so it never becomes a "0 of 0" claim.
            if (grid)
            {
                job.LineupTotal = 0;
                job.LineupSourceName = property;
                job.LineupFilled = null;
                job.LineupSlotsVerified = false;
                job.LineupNote = "the game's " + property + " list arrived empty; an empty list may " +
                                 "mean the selection is not materialised yet, so no filled count is given";
            }
            RecordLineupRead(job, property, true, list != null ? "list" : "record", 0,
                "the property delivered an empty list");
            return;
        }
        var keys = new List<uint>();
        if (record != null)
        {
            try
            {
                var iterator = record.Keys.GetEnumerator();
                while (iterator.MoveNext() && keys.Count < MaxLineupSlots)
                {
                    keys.Add(iterator.Current);
                }
            }
            catch { }
        }

        var entries = new List<Dictionary<string, object>>();
        var persons = 0;
        var unknown = 0;
        string entryType = null;
        string[] slotProperties = null;
        var inspected = Math.Min(count, MaxLineupCount);
        var described = Math.Min(count, MaxLineupSlots);

        for (var i = 0; i < inspected; i++)
        {
            TypedValue entry = null;
            var key = (uint)i;
            try
            {
                if (list != null)
                {
                    entry = i < list.Count ? list[i] : null;
                }
                else if (i < keys.Count)
                {
                    key = keys[i];
                    record.TryGetValue(key, out entry);
                }
            }
            catch
            {
                entry = null;
            }

            var entryRaw = Raw(entry);
            var person = false;
            string identity = null;
            string entryTypeName = null;
            InteropReference entryReference = null;
            if (entryRaw != null)
            {
                try { entryTypeName = TypeName(entryRaw); } catch { entryTypeName = null; }
                entryType ??= entryTypeName;
                try { entryReference = entryRaw.TryCast<InteropReference>(); } catch { }
                try { identity = entryReference?.GetPersistentIdentity(); } catch { }
                try { person = entryRaw.TryCast<FM.UI.PersonReference>() != null; } catch { }
            }

            if (entryRaw != null && person)
            {
                persons++;
            }
            else if (entryRaw != null)
            {
                unknown++;
                if (grid && slotProperties == null && entryReference != null)
                {
                    try { slotProperties = LineupSlotPropertyNames(entryRaw); } catch { }
                }
            }

            if (i >= described)
            {
                continue; // counted, not described: the reply stays a bounded size
            }

            var slot = new Dictionary<string, object>
            {
                ["index"] = i,
                ["key"] = "0x" + key.ToString("x8"),
                ["empty"] = entryRaw == null,
                ["type"] = entryTypeName,
                ["id"] = identity,
                ["player"] = entryRaw != null && person ? identity : null,
            };
            entries.Add(slot);
        }

        if (count > MaxLineupCount)
        {
            // Past this many entries the read stops counting rather than looping on the game
            // thread; the count itself is still the list's own.
            unknown++;
        }

        var capped = count > MaxLineupSlots ? " (the reply describes the first " + MaxLineupSlots + ")" : "";
        var entryShape = list != null ? "list" : "record";
        if (!grid)
        {
            // The picked players only: its length is a count of players, never a slot total.
            job.LineupPlayers = unknown == 0 ? persons : (int?)null;
            RecordLineupRead(job, property, true, entryShape, count,
                unknown == 0
                    ? "the selection's own player list: " + persons + " player reference(s)" + capped
                    : "the list holds " + (entryType ?? "?") + " entries, so no player count is given" + capped);
            return;
        }

        // The slot grid: its length is the total; entries that carry a player reference are
        // the filled slots. An entry of any other type makes "filled" unreadable here.
        job.LineupTotal = count;
        job.LineupSourceName = property;
        job.LineupSlotProperties = slotProperties;
        job.LineupSlots.Clear();
        foreach (var entry in entries)
        {
            job.LineupSlots.Add(entry);
        }

        if (unknown == 0)
        {
            job.LineupFilled = persons;
            job.LineupSlotsVerified = true;
            RecordLineupRead(job, property, true, entryShape, count,
                "the slot grid: " + persons + " of " + count + " entries carry a player reference" + capped);
            return;
        }

        job.LineupFilled = null;
        job.LineupSlotsVerified = false;
        job.LineupNote = count > MaxLineupCount
            ? "the game's " + property + " list has " + count + " entries, more than this read inspects (" +
              MaxLineupCount + "), so no filled count is given; total is that list's own length"
            : "the game's " + property + " list has " + count + " entries of type " + (entryType ?? "?") +
              ", not players (" + persons + " of them carry a player reference), so how many slots are " +
              "filled is a further read this build does not map yet; " +
              "total is that list's own length" +
              (slotProperties != null && slotProperties.Length > 0
                  ? " (the slot object's own properties are listed in slot_properties)"
                  : "");
        RecordLineupRead(job, property, true, entryShape, count,
            "the slot grid: entries are " + (entryType ?? "?") + ", not player references" + capped);
    }

    private static Dictionary<string, object> BuildLineupReply(Job job)
    {
        var note = job.LineupNote;
        if (note == null && job.LineupSlotsVerified)
        {
            note = "filled counts the entries of the game's " + job.LineupSourceName +
                   " that carry a player reference; total is that list's own length";
        }
        if (note == null)
        {
            var names = new List<string>();
            foreach (var candidate in LineupLists)
            {
                names.Add(candidate.Name);
            }
            note = "no slot list was readable: none of " + string.Join(", ", names) +
                   " delivered a countable value through this build's property channels; reads says why, per property";
        }

        return new Dictionary<string, object>
        {
            ["filled"] = job.LineupFilled,
            ["total"] = job.LineupTotal,
            ["slots"] = new List<object>(job.LineupSlots),
            ["pitch"] = job.LineupPitchReply,
            ["players"] = job.LineupPlayers,
            ["slot_properties"] = job.LineupSlotProperties,
            ["scalars"] = new Dictionary<string, object>(job.LineupScalars, StringComparer.Ordinal),
            ["source"] = job.LineupSourceName,
            ["tactic"] = job.LineupTactic,
            ["reads"] = new List<object>(job.LineupReads),
            ["verified"] = job.LineupSlotsVerified,
            ["note"] = note,
        };
    }

    private static void RecordLineupRead(Job job, string property, bool delivered, string shape, int? count,
        string note)
    {
        job.LineupReads.Add(new Dictionary<string, object>
        {
            ["property"] = property,
            ["delivered"] = delivered,
            ["shape"] = shape,
            ["count"] = count,
            ["note"] = note,
        });
    }

    /// <summary>Name -> id from the reference's own property list, then the game registry.</summary>
    private static uint? LineupPropertyId(Job job, string name)
    {
        var own = SourcePropertyId(job.LineupCursor, name);
        return own ?? TryPropertyId(name);
    }

    /// <summary>The context names a slot-list channel would need that this read path cannot build.</summary>
    private static List<string> UnsuppliedContexts(string[] contexts)
    {
        var missing = new List<string>();
        foreach (var name in contexts ?? Array.Empty<string>())
        {
            if (!string.IsNullOrEmpty(name) && !LineupSuppliesContext(name))
            {
                missing.Add(name);
            }
        }
        return missing;
    }

    /// <summary>The contexts <see cref="ContextValue"/> can build with no manager and no team.</summary>
    private static bool LineupSuppliesContext(string name) => (name ?? string.Empty).ToLowerInvariant() switch
    {
        "stringtype" => true,
        "portalmessagestab" => true,
        _ => false,
    };

    /// <summary>A slot object's own property names, so the next read knows what it holds.</summary>
    private static string[] LineupSlotPropertyNames(Il2CppSystem.Object source)
    {
        var names = new List<string>();
        try
        {
            var data = source.TryCast<SI.Bindable.Reference.Core.IDataReference>();
            if (data == null)
            {
                return names.ToArray();
            }
            var properties = new Il2CppSystem.Collections.Generic.List<PropertyID>();
            data.GetProperties(properties);
            for (var i = 0; i < properties.Count && names.Count < MaxSlotProperties; i++)
            {
                var name = PropertyName(properties[i].id);
                if (!string.IsNullOrEmpty(name))
                {
                    names.Add(name);
                }
            }
        }
        catch
        {
            // An object that cannot list its properties reports none, never a guess.
        }
        return names.ToArray();
    }

    /// <summary>Fails the read closed: no reply body, one clear reason.</summary>
    private static bool LineupFail(Job job, string reason)
    {
        LogLineup("failed: " + reason);
        job.Reply = null;
        job.ReplyError = new InvalidOperationException(reason);
        job.Step = Step.Cleanup;
        return true;
    }
}
