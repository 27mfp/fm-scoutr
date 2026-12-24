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
    // ------------------------------------------------------------ board walk

    /// <summary>
    /// Walks one board link per budgeted action, the way the options chain does. Link 0 opens
    /// on the manager (the "Club" property); later links open on the previous link's reference;
    /// the last link delivers the entries list.
    /// </summary>
    private static bool BoardChainStep(Job job)
    {
        if (job.BoardPending != null)
        {
            if (!job.BoardPending.Ready)
            {
                if (Environment.TickCount64 - job.BoardLinkStartedAt < LinkTimeoutMs)
                {
                    return false;
                }
                return BoardFail(job, BoardLinks[job.BoardLink], "the game did not deliver it");
            }

            var channel = job.BoardPending;
            job.BoardPending = null;
            job.BoardLinkStartedAt = 0;

            if (job.BoardLink == BoardLinks.Length - 1)
            {
                job.BoardRows = OptionListOf(channel.Value, out var reason);
                job.Sweep.Add(channel);
                if (job.BoardRows == null)
                {
                    return BoardFail(job, BoardLinks[job.BoardLink], reason);
                }
                job.Step = Step.BoardBuild;
                job.BoardCursorIndex = 0;
                return true;
            }

            var reference = ReferenceOf(channel);
            job.Sweep.Add(channel);
            if (reference == null)
            {
                return BoardFail(job, BoardLinks[job.BoardLink],
                    channel.Value == null || channel.Value.IsNull
                        ? "the game returned no value"
                        : "the value is not a club reference");
            }
            job.BoardCursor = reference.TryCast<Il2CppSystem.Object>();
            job.BoardLink++;
            return true;
        }

        // One link, one unit of budget. The source's own property list wins, as in the options
        // chain, because a DynamicReference accepts only its actual keys.
        job.Budget--;
        var name = BoardLinks[job.BoardLink];
        var field = new Field { Key = name, Kind = FieldKind.Value };
        var ownId = job.BoardLink == 0
            ? SourcePropertyId(job.Human?.TryCast<Il2CppSystem.Object>(), name)
            : SourcePropertyId(job.BoardCursor, name);
        if (ownId.HasValue)
        {
            field.Id = ownId.Value;
        }
        else if (!TryProperty(field))
        {
            return BoardFail(job, name, "the property is not registered");
        }
        var opened = job.BoardLink == 0
            ? TryOpenChannel(job, job.Human, field, job.Human, null)
            : TryOpenChannel(job, job.BoardCursor, field, job.Human, job.Team);
        if (opened == null)
        {
            return BoardFail(job, name, "the property channel could not be opened");
        }
        job.BoardPending = opened;
        job.BoardLinkStartedAt = Environment.TickCount64;
        return true;
    }

    /// <summary>Reads board entries a few per tick; records read their named fields directly.</summary>
    private static bool BoardBuildStep(Job job)
    {
        job.Budget--;

        if (job.BoardCursorIndex < job.BoardRows.Count)
        {
            var index = job.BoardCursorIndex++;
            job.BoardEntries.Add(ReadBoardEntry(index, job.BoardRows[index]));
            return true;
        }

        job.Reply = BuildBoardReply(job);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    /// <summary>
    /// One entry as the game delivered it. A record reads its named fields directly through the
    /// live registry (a name this build does not register is null, never an error); anything
    /// else is reported as its shape rather than invented into empty fields.
    /// </summary>
    private static object ReadBoardEntry(int index, TypedValue row)
    {
        var record = RecordOf(row);
        if (record == null)
        {
            var shape = row == null || row.IsNull
                ? "null"
                : row.DataType?.FullName ?? "?";
            return new Dictionary<string, object>
            {
                ["index"] = index,
                ["shape"] = shape,
                ["name"] = null,
                ["start_date"] = null,
                ["end_date"] = null,
                ["status"] = null,
                ["status_value"] = null,
                ["outcome"] = null,
            };
        }

        var status = RecordInt(record, BoardEntryFields[3]);
        return new Dictionary<string, object>
        {
            ["index"] = index,
            ["shape"] = "record",
            ["name"] = RecordText(record, BoardEntryFields[0]),
            ["start_date"] = RecordText(record, BoardEntryFields[1]),
            ["end_date"] = RecordText(record, BoardEntryFields[2]),
            ["status"] = RecordText(record, BoardEntryFields[3]),
            ["status_value"] = status,
            ["outcome"] = RecordText(record, BoardEntryFields[4]),
        };
    }

    /// <summary>
    /// Ends a board read with an empty list and a note naming where the chain stopped. The
    /// reply is produced immediately; channel cleanup still runs, budgeted.
    /// </summary>
    private static bool BoardFail(Job job, string where, string reason)
    {
        job.BoardEntries.Clear();
        job.BoardFailure = where + ": " + reason;
        job.Reply = BuildBoardReply(job);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    private static Dictionary<string, object> BuildBoardReply(Job job) =>
        new()
        {
            ["count"] = job.BoardEntries.Count,
            ["requests"] = new List<object>(job.BoardEntries),
            ["note"] = job.BoardFailure,
        };

    // ------------------------------------------------------- club values walk

    /// <summary>One line per values event, so a stuck read is a fact in the BepInEx log.</summary>
    private static void LogValue(string message)
    {
        try { Plugin.Instance?.Log.LogInfo("[FmAgent] values: " + message); } catch { }
    }

    /// <summary>
    /// The club link of the board chain, reused: one channel for "Club" on the manager, one
    /// budgeted action, then the settled reference becomes the values' source.
    /// </summary>
    private static bool ValuesClubStep(Job job)
    {
        if (!job.ValuesClubTried)
        {
            job.ValuesClubTried = true;
            job.Budget--;
            var field = new Field { Key = "Club", Kind = FieldKind.Value };
            var ownId = SourcePropertyId(job.Human?.TryCast<Il2CppSystem.Object>(), "Club");
            if (ownId.HasValue)
            {
                field.Id = ownId.Value;
            }
            else if (!TryProperty(field))
            {
                return ValuesFail(job, "Club", "the property is not registered");
            }
            if (job.Human.AcceptsProperty(field.Id))
            {
                job.ValuePending = TryOpenChannel(job, job.Human, field, job.Human, null);
                job.ValuesStartedAt = Environment.TickCount64;
                LogValue("Club open (id " + field.Id + ")");
            }
            if (job.ValuePending == null)
            {
                return ValuesFail(job, "Club", "the manager does not accept the property or the channel could not be opened");
            }
            return true;
        }

        if (job.ValuePending != null && job.ValuePending.Ready)
        {
            LogValue("Club ready");
            var club = ReferenceOf(job.ValuePending);
            job.Sweep.Add(job.ValuePending);
            job.ValuePending = null;
            if (club == null)
            {
                return ValuesFail(job, "Club", "the value is not a club reference");
            }
            job.ValuesCursor = club.TryCast<Il2CppSystem.Object>();
            try
            {
                job.ValuesClubIdentity = club.GetPersistentIdentity()?.ToString();
            }
            catch
            {
                job.ValuesClubIdentity = null;
            }
            job.Step = Step.ValuesOpen;
            return true;
        }

        if (job.ValuePending == null || Environment.TickCount64 - job.ValuesStartedAt >= TeamTimeoutMs)
        {
            if (job.ValuePending != null)
            {
                job.Sweep.Add(job.ValuePending);
                job.ValuePending = null;
            }
            return ValuesFail(job, "Club", "the game did not deliver the club in time");
        }

        return false;
    }

    private static void AdvanceValueName(Job job)
    {
        job.ValueNamesCursor++;
        job.ValueSegment = 0;
        job.ValueSource = null;
    }

    /// <summary>Opens one named channel per budgeted action; the source's own list wins.</summary>
    private static bool ValuesOpenStep(Job job)
    {
        if (job.ValueNamesCursor >= job.ValueNames.Count)
        {
            if (job.ValuePending == null)
            {
                // Every name answered (or reported): the read is complete. Without this the
                // open/collect pair would spin with no budget until the watchdog.
                job.Reply = BuildValuesReply(job, null);
                job.ReplyError = null;
                job.Step = Step.Cleanup;
                return true;
            }
            job.Step = Step.ValuesCollect;
            return true;
        }

        job.Budget--;
        var name = job.ValueNames[job.ValueNamesCursor];
        var segments = name.Split('.');
        if (segments.Length == 0 || Array.Exists(segments, string.IsNullOrEmpty))
        {
            job.Values.Add(NotDelivered(name, "the property path has an empty segment"));
            AdvanceValueName(job);
            return true;
        }
        var segment = segments[job.ValueSegment];
        var source = job.ValueSegment == 0 ? job.ValuesCursor : job.ValueSource;
        if (source == null)
        {
            job.Values.Add(NotDelivered(name, "the parent value is not a nested reference"));
            AdvanceValueName(job);
            return true;
        }
        var field = new Field { Key = segment, Kind = FieldKind.Value };
        var ownId = SourcePropertyId(source, segment);
        if (ownId.HasValue)
        {
            field.Id = ownId.Value;
        }
        else if (!TryProperty(field))
        {
            job.Values.Add(NotDelivered(name, "the club or nested value does not accept this property"));
            AdvanceValueName(job);
            return true;
        }
        var opened = TryOpenChannel(job, source, field, job.Human, job.Team);
        if (opened == null)
        {
            LogValue(name + " open FAILED");
            job.Values.Add(NotDelivered(name, "the property channel could not be opened"));
            AdvanceValueName(job);
            return true;
        }
        job.ValuePending = opened;
        job.ValuesStartedAt = Environment.TickCount64;
        LogValue(name + " open (id " + field.Id + ")");
        job.Step = Step.ValuesCollect;
        return true;
    }

    /// <summary>
    /// Collects the pending value as soon as the game delivers it, then opens the next name.
    /// A value that never arrives within the timeout is reported, never awaited forever.
    /// </summary>
    private static bool ValuesCollectStep(Job job)
    {
        if (job.ValuePending != null)
        {
            if (job.ValuePending.Ready)
            {
                var channel = job.ValuePending;
                job.ValuePending = null;
                var name = job.ValueNames[job.ValueNamesCursor];
                var segments = name.Split('.');
                var last = job.ValueSegment >= segments.Length - 1;
                LogValue(channel.Field.Key + " ready");
                if (last)
                {
                    job.Values.Add(RenderValue(name, channel.Value));
                    AdvanceValueName(job);
                }
                else
                {
                    var raw = Raw(channel.Value);
                    if (raw == null)
                    {
                        job.Values.Add(NotDelivered(name, "the parent value is not a nested reference"));
                        AdvanceValueName(job);
                    }
                    else
                    {
                        job.ValueSource = raw;
                        job.ValueSegment++;
                    }
                }
                job.Sweep.Add(channel);
                job.Step = Step.ValuesOpen;
                return true;
            }
            if (Environment.TickCount64 - job.ValuesStartedAt >= ValuesTimeoutMs)
            {
                var channel = job.ValuePending;
                job.ValuePending = null;
                LogValue(channel.Field.Key + " TIMEOUT");
                var name = job.ValueNames[job.ValueNamesCursor];
                job.Values.Add(NotDelivered(name, "the game did not deliver the value in time"));
                job.Sweep.Add(channel);
                AdvanceValueName(job);
                job.Step = Step.ValuesOpen;
                return true;
            }
            return false;
        }
        job.Step = Step.ValuesOpen;
        return true;
    }

    /// <summary>One answer row: the value as the game gave it, or the reason there is none.</summary>
    private static object NotDelivered(string name, string reason) =>
        new Dictionary<string, object>
        {
            ["name"] = name,
            ["value"] = null,
            ["type"] = null,
            ["note"] = reason,
        };

    private const int ValuesMaxDepth = 3;
    private const int ValuesMaxItems = 64;
    private const int ValuesMaxRecordKeys = 48;
    private const int ValuesMaxBudget = 256;

    /// <summary>
    /// Renders one delivered value honestly: booleans, numbers, dates and text as the game's
    /// own string form; bounded lists and records as structured values; anything else reports
    /// its type instead of being flattened into text.
    /// </summary>
    private static object RenderValue(string name, TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return new Dictionary<string, object>
            {
                ["name"] = name,
                ["value"] = null,
                ["type"] = null,
                ["note"] = null,
            };
        }

        var dataType = value.DataType?.FullName ?? "?";
        string text;
        try
        {
            text = value.AsString();
        }
        catch
        {
            text = null;
        }

        var row = new Dictionary<string, object>
        {
            ["name"] = name,
            ["type"] = dataType,
            ["note"] = null,
        };

        // The club's live numbers ride in wrappers, not scalars. A DynamicNumber is a struct:
        // the value reported is the game's own string form of it (AsString), never re-parsed
        // here.
        if (dataType == "SI.Core.DynamicNumber")
        {
            row["value"] = text;
            row["note"] = text == null ? "the number gave no text" : "the game's own string form";
            return row;
        }

        if (dataType.StartsWith("System.Collections.Generic.List`1", StringComparison.Ordinal))
        {
            var budget = ValuesMaxBudget;
            if (TryRenderList(value, 0, ref budget, out var items))
            {
                row["value"] = items;
                row["note"] = "expanded list";
                return row;
            }
        }

        if (RecordOf(value) is { } record)
        {
            var budget = ValuesMaxBudget;
            row["value"] = RenderRecord(record, 0, ref budget);
            row["note"] = "expanded record";
            return row;
        }

        if (text != null && (dataType.StartsWith("System.", StringComparison.Ordinal) ||
                             dataType == "FM.GamePlugin.GameDate"))
        {
            row["value"] = text.Length <= 128 ? text : text[..128];
            return row;
        }

        try
        {
            var dynamic = Raw(value)?.TryCast<SI.Bindable.DynamicReference>();
            if (dynamic != null)
            {
                var carried = ReferenceFields.EnumerateNames(dynamic, 40);
                row["value"] = null;
                row["note"] = carried.Count > 0
                    ? "a DynamicReference carrying: " + string.Join(", ", carried)
                    : "a DynamicReference that exposes no property names";
                return row;
            }
        }
        catch
        {
            // not a DynamicReference either
        }

        // A record, list or other reference is not flattened: the caller sees the shape and
        // the named tools that read it stay the path.
        row["value"] = null;
        row["note"] = "a " + dataType + " needs its own named reader";
        return row;
    }

    private static bool TryRenderList(TypedValue value, int depth, ref int budget, out object rendered)
    {
        rendered = null;
        var raw = Raw(value);
        var list = raw?.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
        if (list == null) return false;
        var count = list.Count;
        var items = new List<object>();
        var limit = Math.Min(count, ValuesMaxItems);
        var exhausted = false;
        for (var i = 0; i < limit; i++)
        {
            if (budget <= 0)
            {
                exhausted = true;
                break;
            }
            budget--;
            TypedValue item;
            try { item = list[i]; } catch { item = null; }
            items.Add(RenderNested(item, depth + 1, ref budget));
        }
        rendered = new Dictionary<string, object>
        {
            ["count"] = count,
            ["items"] = items,
            ["truncated"] = count > limit || exhausted,
        };
        return true;
    }

    private static object RenderRecord(SI.Core.Record record, int depth, ref int budget)
    {
        var fields = new Dictionary<string, object>();
        if (record == null) return fields;
        try
        {
            var keys = record.Keys.GetEnumerator();
            for (var i = 0; keys.MoveNext() && i < ValuesMaxRecordKeys && budget > 0; i++)
            {
                budget--;
                var key = keys.Current;
                if (!record.TryGetValue(key, out var cell)) continue;
                fields[PropertyName(key)] = RenderNested(cell, depth + 1, ref budget);
            }
        }
        catch { }
        return fields;
    }

    private static object RenderNested(TypedValue value, int depth, ref int budget)
    {
        if (value == null || value.IsNull) return null;
        if (depth > ValuesMaxDepth || budget <= 0) return null;
        var dataType = value.DataType?.FullName ?? "?";
        if (dataType == "SI.Core.DynamicNumber")
        {
            try { return value.AsString(); } catch { return null; }
        }
        if (dataType.StartsWith("System.Collections.Generic.List`1", StringComparison.Ordinal))
        {
            if (TryRenderList(value, depth, ref budget, out var items)) return items;
        }
        if (RecordOf(value) is { } record)
        {
            return RenderRecord(record, depth, ref budget);
        }
        if (dataType == "System.String")
        {
            try
            {
                var text = StructuredText.Unpack(value.AsString());
                if (text == null) return null;
                return text.Length <= 512 ? text : text[..512];
            }
            catch { return null; }
        }
        if (dataType.StartsWith("System.", StringComparison.Ordinal) ||
            dataType == "FM.GamePlugin.GameDate")
        {
            try
            {
                var text = value.AsString();
                if (text == null) return null;
                return text.Length <= 512 ? text : text[..512];
            }
            catch { return null; }
        }
        try
        {
            var reference = Raw(value)?.TryCast<InteropReference>();
            if (reference != null)
            {
                var identity = reference.GetPersistentIdentity();
                return new Dictionary<string, object>
                {
                    ["type"] = dataType,
                    ["identity"] = identity,
                };
            }
        }
        catch { }
        return new Dictionary<string, object> { ["type"] = dataType };
    }

    private static bool ValuesFail(Job job, string where, string reason)
    {
        var answered = new HashSet<string>(StringComparer.Ordinal);
        foreach (var row in job.Values)
        {
            answered.Add((string)((Dictionary<string, object>)row)["name"]);
        }
        foreach (var name in job.ValueNames)
        {
            if (!answered.Contains(name))
            {
                job.Values.Add(NotDelivered(name, "the club chain failed before this name was opened"));
            }
        }
        job.Reply = BuildValuesReply(job, where + ": " + reason);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    private static Dictionary<string, object> BuildValuesReply(Job job, string failure) =>
        new()
        {
            ["club"] = job.ValuesClubIdentity,
            ["values"] = new List<object>(job.Values),
            ["note"] = failure,
        };
}
