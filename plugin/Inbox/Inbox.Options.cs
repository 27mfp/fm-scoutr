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
    // --------------------------------------------------------------- options

    /// <summary>
    /// One diagnostic line per chain link: the declared data type, the raw object's IL2CPP
    /// type, IsNull, Ready and which reference contracts the raw value satisfies. Only
    /// <c>SpeakTo</c> is expected to be an <c>InteropReference</c>; every link after it is a
    /// plain <c>IDataReference</c> (and the bucket is a <c>List&lt;TypedValue&gt;</c>).
    /// Best effort only — a logging failure must never fail a request.
    /// Callers emit it at open time and again once the link is ready, never per waiting tick.
    /// </summary>
    private static void LogLink(int index, string name, Channel channel, string phase)
    {
        try
        {
            var value = channel?.Value;
            string dataType;
            string rawType;
            bool isNull;
            Il2CppSystem.Object raw = null;
            try { dataType = value?.DataType?.FullName ?? "null"; } catch { dataType = "?"; }
            try { raw = Raw(value); rawType = raw?.GetIl2CppType().FullName ?? "null"; }
            catch { raw = null; rawType = "?"; }
            try { isNull = value == null || value.IsNull; } catch { isNull = true; }

            var interop = false;
            var data = false;
            var record = false;
            var dynamicReference = false;
            if (raw != null)
            {
                try { interop = raw.TryCast<InteropReference>() != null; } catch { }
                try { data = raw.TryCast<SI.Bindable.Reference.Core.IDataReference>() != null; } catch { }
                try { record = raw.TryCast<SI.Core.Record>() != null; } catch { }
                try { dynamicReference = raw.TryCast<SI.Bindable.DynamicReference>() != null; } catch { }
            }

            Plugin.Instance?.Log.LogInfo("[FmAgent] chain " + phase + " link " + index + " '" + name +
                "': dataType=" + dataType + ", rawType=" + rawType +
                ", isNull=" + isNull + ", ready=" + (channel != null && channel.Ready) +
                ", interop=" + interop + ", dataRef=" + data + ", record=" + record +
                ", dynamicRef=" + dynamicReference);
        }
        catch
        {
            // Logging is best effort.
        }
    }

    /// <summary>
    /// Resolves the message row. A row that the game counted but never materialised ends
    /// the request as a note instead of a guess.
    /// </summary>
    private static bool OptionsRowStep(Job job)
    {
        job.Budget--;

        var total = CurrentTotal(job);
        if (job.Index >= total)
        {
            return OptionFail(job, "inbox",
                "message " + job.Index + " is not present (the inbox has " + total + ")");
        }

        var row = RowAt(job, job.Index);
        if (row == null)
        {
            if (job.StallSince == 0)
            {
                job.StallSince = Environment.TickCount64;
            }
            if (Environment.TickCount64 - job.StallSince < StallTimeoutMs)
            {
                return false;
            }
            return OptionFail(job, "inbox",
                "message " + job.Index + " did not resolve from the complete inbox");
        }

        job.OptionTarget = row.Reference;
        job.Step = Step.OptionsMeta;
        return true;
    }

    /// <summary>
    /// Reads the row's own state (<c>CanRespond</c>, <c>NewsHasResponded</c>) and the first
    /// chain link (<c>SpeakTo</c>) in one small chunk. Missing state is null, not an error;
    /// a missing <c>SpeakTo</c> ends the chain with a note.
    /// </summary>
    private static bool OptionsMetaStep(Job job)
    {
        if (job.OptionMetaFields == null)
        {
            job.Budget--;
            job.OptionMetaFields = BuildOptionMetaFields(job.OptionTarget);
            job.OptionMetaCursor = 0;
            return true;
        }

        // One field at a time: on the same row, opening several channels in one batch can
        // leave every channel after the first without a callback.
        if (job.Chunk.Count > 0)
        {
            if (ChunkSettled(job, ChunkTimeoutMs))
            {
                RecordOptionMeta(job);
                return true;
            }
            return false;
        }

        if (job.OptionMetaCursor < job.OptionMetaFields.Count)
        {
            job.Budget--;
            var field = job.OptionMetaFields[job.OptionMetaCursor++];
            var channel = TryOpenChannel(job, job.OptionTarget, field, job.Human, job.Team);
            if (channel != null)
            {
                job.Chunk.Add(channel);
                job.ChunkStartedAt = Environment.TickCount64;
                if (field.Key == "SpeakTo")
                {
                    LogLink(0, field.Key, channel, "open");
                }
            }
            return true;
        }

        CollectOptionMeta(job);
        return true;
    }

    /// <summary>
    /// The three state fields, taken from the row's *own* property list rather than resolved by
    /// name through the global registry: the fields reader, which uses this list, delivers
    /// SpeakTo, while the name lookup did not.
    /// </summary>
    private static List<Field> BuildOptionMetaFields(InteropReference row)
    {
        // SpeakTo first: opening the two state fields before it can leave its callback
        // undelivered on some rows. The order is the same one the list reader uses.
        var names = new[] { "SpeakTo", "CanRespond", "NewsHasResponded" };
        var wanted = new HashSet<string>(names, StringComparer.Ordinal);
        var found = new Dictionary<string, uint>(StringComparer.Ordinal);
        foreach (var property in EnumerateProperties(row, 256))
        {
            if (wanted.Contains(property.Value))
            {
                found[property.Value] = property.Key;
            }
        }

        // Fall back per field, not for the whole set: a row can list SpeakTo without listing
        // the two state flags, and the global registry still accepts those ids.
        var fields = new List<Field>(names.Length);
        foreach (var name in names)
        {
            if (found.TryGetValue(name, out var id))
            {
                fields.Add(new Field { Key = name, Id = id, Kind = FieldKind.Value });
            }
            else
            {
                AddField(fields, name);
            }
        }
        return fields;
    }

    /// <summary>Records one settled meta channel and frees it; the walk continues field by field.</summary>
    private static void RecordOptionMeta(Job job)
    {
        foreach (var channel in job.Chunk)
        {
            if (!channel.Ready)
            {
                continue;
            }
            switch (channel.Field.Key)
            {
                case "CanRespond":
                    job.OptionCanRespond = ParseBool(channel.Value);
                    break;
                case "NewsHasResponded":
                    job.OptionResponded = ParseBool(channel.Value);
                    break;
                case "SpeakTo":
                    job.OptionSpeakToReady = true;
                    job.OptionSpeakTo = ReferenceOf(channel);
                    LogLink(0, channel.Field.Key, channel, "ready");
                    break;
            }
        }
        job.Sweep.AddRange(job.Chunk);
        job.Chunk.Clear();
    }

    private static void CollectOptionMeta(Job job)
    {
        RecordOptionMeta(job);
        job.OptionMetaFields = null;
        job.OptionMetaCursor = 0;

        if (job.OptionSpeakTo == null)
        {
            OptionFail(job, "SpeakTo", job.OptionSpeakToReady
                ? "the value is not a reference"
                : "the game did not deliver it");
            return;
        }

        job.OptionCursor = job.OptionSpeakTo.TryCast<Il2CppSystem.Object>();
        job.OptionLink = 0;
        job.Step = Step.OptionsChain;
    }

    /// <summary>
    /// Walks one link per budgeted action. Each link is a property channel on the previous
    /// reference; the next link is opened only after the game has delivered this one.
    /// </summary>
    private static bool OptionsChainStep(Job job)
    {
        if (job.OptionPending != null)
        {
            if (!job.OptionPending.Ready)
            {
                if (Environment.TickCount64 - job.OptionLinkStartedAt < LinkTimeoutMs)
                {
                    return false;
                }
                return OptionFail(job, OptionLinks[job.OptionLink], "the game did not deliver it");
            }

            var channel = job.OptionPending;
            job.OptionPending = null;
            job.OptionLinkStartedAt = 0;
            LogLink(job.OptionLink, OptionLinks[job.OptionLink], channel, "ready");

            if (job.OptionLink == OptionLinks.Length - 1)
            {
                job.OptionRows = OptionListOf(channel.Value, out var reason);
                job.Sweep.Add(channel);
                if (job.OptionRows == null)
                {
                    return OptionFail(job, OptionLinks[job.OptionLink], reason);
                }
                job.Step = Step.OptionsBuild;
                job.OptionCursorIndex = 0;
                return true;
            }

            var raw = Raw(channel.Value);
            job.Sweep.Add(channel);
            if (raw == null)
            {
                return OptionFail(job, OptionLinks[job.OptionLink],
                    channel.Value == null || channel.Value.IsNull
                        ? "the game returned no value"
                        : "the value is not a game data reference");
            }

            // Every link after SpeakTo is a data reference (FM.UI.SpeakToActionsReference,
            // FM.UI.NPCWithActionsReference, FM.UI.SpeakToActionsListReference), none of which
            // derives from InteropReference. Only the data-reference contract is required, as
            // upstream's ResolveSource does.
            SI.Bindable.Reference.Core.IDataReference data = null;
            try { data = raw.TryCast<SI.Bindable.Reference.Core.IDataReference>(); } catch { data = null; }
            if (data == null)
            {
                return OptionFail(job, OptionLinks[job.OptionLink],
                    "the value is not a game data reference");
            }

            job.OptionCursor = raw;
            job.OptionLink++;
            return true;
        }

        // One link, one unit of budget. Budget accounting also covers its contexts.
        job.Budget--;
        var name = OptionLinks[job.OptionLink];
        var field = new Field { Key = name, Kind = FieldKind.Value };
        // The source's own property list wins: a DynamicReference accepts only its actual keys,
        // so the global registry id may not be accepted by this source.
        var ownId = SourcePropertyId(job.OptionCursor, name);
        if (ownId.HasValue)
        {
            field.Id = ownId.Value;
        }
        else if (!TryProperty(field))
        {
            return OptionFail(job, name, "the property is not registered");
        }
        var opened = TryOpenChannel(job, job.OptionCursor, field, job.Human, job.Team);
        if (opened == null)
        {
            return OptionFail(job, name, "the property channel could not be opened");
        }
        job.OptionPending = opened;
        job.OptionLinkStartedAt = Environment.TickCount64;
        LogLink(job.OptionLink, name, opened, "open");
        return true;
    }

    /// <summary>
    /// Reads offered records a few per tick. The records themselves are plain property-keyed
    /// maps: every named field is looked up in the live registry and a missing name is null.
    /// </summary>
    private static bool OptionsBuildStep(Job job)
    {
        job.Budget--;

        if (job.OptionRows == null)
        {
            if (job.Mode == Mode.Respond)
            {
                throw new InvalidOperationException(
                    "the message offered no response list to dispatch from");
            }
            job.Reply = BuildOptionsReply(job);
            job.ReplyError = null;
            job.Step = Step.Cleanup;
            return true;
        }

        if (job.OptionCursorIndex < job.OptionRows.Count)
        {
            var index = job.OptionCursorIndex++;
            job.Options.Add(ReadOption(index, RecordOf(job.OptionRows[index])));
            return true;
        }

        if (job.Mode == Mode.Respond)
        {
            return DispatchOption(job);
        }

        job.Reply = BuildOptionsReply(job);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    /// <summary>
    /// Sends the one native event that answers a news item. Everything that could need a popup,
    /// navigation, a match workflow or a confirmation is refused before SendEvent, and the
    /// caller's <c>confirm=true</c> is checked by the bridge before the job even starts.
    /// </summary>
    private static bool DispatchOption(Job job)
    {
        job.Budget--;

        if (job.OptionPick < 0 || job.OptionPick >= job.OptionRows.Count)
        {
            throw new InvalidOperationException(
                "option " + job.OptionPick + " is not present (the message offers " +
                job.OptionRows.Count + ")");
        }

        var record = RecordOf(job.OptionRows[job.OptionPick]);
        if (record == null)
        {
            throw new InvalidOperationException(
                "offered option " + job.OptionPick + " is not a record");
        }

        if (job.OptionCanRespond == false)
        {
            throw new InvalidOperationException(
                "the game does not currently permit responding to this message");
        }
        if (job.OptionResponded == true)
        {
            throw new InvalidOperationException(
                "this message already reports responded=true; refusing to send another reply");
        }

        var label = RecordText(record, ActionTitleField);
        if (!CanDispatch(record, job.AcceptConfirmation,
                out var responseId, out var responseValue, out var requiresConfirmation, out var reason))
        {
            throw new InvalidOperationException(
                "option " + job.OptionPick +
                (string.IsNullOrEmpty(label) ? "" : " '" + label + "'") +
                " cannot be dispatched silently: " + reason);
        }

        var payload = new SI.Core.Record();
        payload[ActionResponseIdKey] = TypedValue.Create(responseId);
        payload[ActionResponseValueKey] = TypedValue.Create(responseValue);

        var interop = SI.Core.GameSubsystems.Get<FM.GamePlugin.GameInteropSubsystem>();
        if (interop == null)
        {
            throw new InvalidOperationException("the game interoperability subsystem is unavailable");
        }
        // The same native command upstream uses: NEWS_ITEM_UI_HANDLER::playerEvent.
        interop.SendEvent(27, job.OptionTarget, MakeObjectTypedValue(payload));

        job.DispatchSent = true;
        // The pre-dispatch state must not leak into the verification reply.
        job.OptionCanRespond = null;
        job.OptionResponded = null;
        job.VerifyNote = requiresConfirmation ? "confirmation was accepted" : null;
        job.VerifyStartedAt = Environment.TickCount64 + 400;
        job.Step = Step.OptionsVerify;
        try
        {
            Plugin.Instance?.Log.LogInfo("[FmAgent] chain dispatched option " + job.OptionPick +
                (string.IsNullOrEmpty(label) ? "" : " '" + label + "'") +
                " response=" + responseId + "/" + responseValue);
        }
        catch { }
        return true;
    }

    /// <summary>
    /// Re-reads CanRespond and NewsHasResponded on fresh channels after the dispatch. The reply
    /// reports what the game now says; it never claims this command caused it.
    /// </summary>
    private static bool OptionsVerifyStep(Job job)
    {
        if (job.VerifyFields == null)
        {
            if (Environment.TickCount64 < job.VerifyStartedAt)
            {
                return false;
            }
            job.Budget--;
            job.VerifyFields = BuildStateFields(job.OptionTarget);
            job.VerifyCursor = 0;
            return true;
        }

        if (job.Chunk.Count > 0)
        {
            if (ChunkSettled(job, ChunkTimeoutMs))
            {
                RecordVerify(job);
                return true;
            }
            return false;
        }

        if (job.VerifyCursor < job.VerifyFields.Count)
        {
            job.Budget--;
            var field = job.VerifyFields[job.VerifyCursor++];
            var channel = TryOpenChannel(job, job.OptionTarget, field, job.Human, job.Team);
            if (channel != null)
            {
                job.Chunk.Add(channel);
                job.ChunkStartedAt = Environment.TickCount64;
            }
            return true;
        }

        // Both fields have had their turn (or could not be opened): report the observation.
        BuildRespondReply(job);
        return true;
    }

    private static List<Field> BuildStateFields(InteropReference row)
    {
        var wanted = new HashSet<string>(StringComparer.Ordinal)
        {
            "CanRespond", "NewsHasResponded",
        };
        var fields = new List<Field>(2);
        foreach (var property in EnumerateProperties(row, 256))
        {
            if (!wanted.Contains(property.Value))
            {
                continue;
            }
            fields.Add(new Field { Key = property.Value, Id = property.Key, Kind = FieldKind.Value });
        }
        foreach (var name in wanted)
        {
            if (fields.Exists(field => field.Key == name))
            {
                continue;
            }
            AddField(fields, name);
        }
        return fields;
    }

    /// <summary>Records one settled verification channel and frees it.</summary>
    private static void RecordVerify(Job job)
    {
        foreach (var channel in job.Chunk)
        {
            if (!channel.Ready)
            {
                continue;
            }
            switch (channel.Field.Key)
            {
                case "CanRespond":
                    job.OptionCanRespond = ParseBool(channel.Value);
                    break;
                case "NewsHasResponded":
                    job.OptionResponded = ParseBool(channel.Value);
                    break;
            }
        }
        job.Sweep.AddRange(job.Chunk);
        job.Chunk.Clear();
    }

    private static void BuildRespondReply(Job job)
    {
        var label = null as string;
        if (job.OptionPick >= 0 && job.OptionPick < job.Options.Count &&
            job.Options[job.OptionPick] is Dictionary<string, object> option &&
            option.TryGetValue("label", out var name))
        {
            label = name as string;
        }

        var verified = job.OptionResponded == true;
        var note = verified
            ? job.VerifyNote
            : "dispatch sent; the message does not yet report responded=true";
        job.Reply = new Dictionary<string, object>
        {
            ["index"] = job.Index,
            ["option_index"] = job.OptionPick,
            ["label"] = label,
            ["dispatched"] = true,
            ["responded"] = job.OptionResponded,
            ["can_respond"] = job.OptionCanRespond,
            ["verified"] = verified,
            ["note"] = note,
        };
        job.ReplyError = null;
        job.Step = Step.Cleanup;
    }

    /// <summary>
    /// The silent-response gate shared by the read-only report and the dispatch itself.
    /// <paramref name="acceptConfirmation"/> only affects the confirmation requirement; the
    /// other conditions are always mandatory.
    /// </summary>
    private static bool CanDispatch(SI.Core.Record record, bool acceptConfirmation,
        out int responseId, out int responseValue, out bool requiresConfirmation, out string reason)
    {
        responseId = -1;
        responseValue = -1;
        requiresConfirmation = HasRecordField(record, ConfirmationDialogField) ||
            HasRecordField(record, OkDialogField);
        reason = null;

        if (RecordScalar(record, ActionEventField) != SilentNewsReplyEvent)
        {
            reason = "its event is not the silent news reply (27)";
            return false;
        }
        if (RecordFlag(record, IsDisabledField))
        {
            reason = "the game disabled it";
            return false;
        }
        if (!RecordFlag(record, IsSimpleButtonField))
        {
            reason = "it is not a simple button";
            return false;
        }
        if (RecordFlag(record, IsPopupButtonField))
        {
            reason = "it needs a popup";
            return false;
        }
        if (RecordFlag(record, IsExitButtonField) || RecordFlag(record, IsOpenPanelActionField))
        {
            reason = "it needs navigation";
            return false;
        }
        if (RecordFlag(record, IsContinueMatchFlowButtonField))
        {
            reason = "it needs the match workflow";
            return false;
        }
        foreach (var name in new[] { NewsActionField, DynamicCardIdField })
        {
            var text = RecordScalar(record, name);
            if (text == null)
            {
                continue;
            }
            var id = RecordInt(record, name);
            if (!id.HasValue || id.Value >= 0)
            {
                reason = "it requires an additional " + name + " workflow";
                return false;
            }
        }

        var idValue = RecordInt(record, ActionResponseIdField);
        var responseValueValue = RecordInt(record, ActionResponseValueField);
        if (!idValue.HasValue || idValue.Value < 0)
        {
            reason = "it has no concrete ActionResponseId";
            return false;
        }
        if (!responseValueValue.HasValue || responseValueValue.Value < 0)
        {
            reason = "it has no concrete ActionResponseValue";
            return false;
        }

        responseId = idValue.Value;
        responseValue = responseValueValue.Value;
        if (requiresConfirmation && !acceptConfirmation)
        {
            reason = "it needs confirmation; pass accept_confirmation=true";
            return false;
        }
        return true;
    }

    private static Dictionary<string, object> ReadOption(int index, SI.Core.Record row)
    {
        var label = RecordText(row, ActionTitleField);
        var actionId = RecordInt(row, ActionIdKey);
        var responseId = RecordInt(row, ActionResponseIdField);
        var responseValue = RecordInt(row, ActionResponseValueField);

        var disabled = RecordFlag(row, IsDisabledField);
        var simple = RecordFlag(row, IsSimpleButtonField);
        var popup = RecordFlag(row, IsPopupButtonField);
        var navigation = RecordFlag(row, IsExitButtonField) || RecordFlag(row, IsOpenPanelActionField);

        // dispatchable means the silent protocol can carry it once the caller accepts any
        // confirmation dialog; requires_confirmation tells the caller that flag is needed.
        var requiresConfirmation = false;
        var dispatchable = row != null && CanDispatch(row, true,
            out _, out _, out requiresConfirmation, out _);

        return new Dictionary<string, object>
        {
            ["index"] = index,
            ["label"] = label,
            ["action_id"] = actionId,
            ["response_id"] = responseId,
            ["response_value"] = responseValue,
            ["disabled"] = disabled,
            ["simple"] = simple,
            ["needs_popup"] = popup,
            ["needs_navigation"] = navigation,
            ["requires_confirmation"] = requiresConfirmation,
            ["dispatchable"] = dispatchable,
        };
    }

    /// <summary>
    /// Ends an options request with an empty list and a note naming where it stopped.
    /// The reply is produced immediately; channel cleanup still runs, budgeted.
    /// </summary>
    private static bool OptionFail(Job job, string where, string reason)
    {
        job.Options.Clear();
        job.OptionFailure = where + ": " + reason;
        if (job.Mode == Mode.Respond)
        {
            // A write request must never report a partial read as success: no option was sent.
            job.Reply = null;
            job.ReplyError = new InvalidOperationException(job.OptionFailure);
            job.Step = Step.Cleanup;
            return true;
        }
        job.Reply = BuildOptionsReply(job);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    private static Dictionary<string, object> BuildOptionsReply(Job job) =>
        new()
        {
            ["index"] = job.Index,
            ["can_respond"] = job.OptionCanRespond,
            ["responded"] = job.OptionResponded,
            ["options"] = new List<object>(job.Options),
            ["note"] = job.OptionFailure,
        };

    private static Il2CppSystem.Collections.Generic.List<TypedValue> OptionListOf(
        TypedValue value, out string reason)
    {
        reason = null;
        if (value == null || value.IsNull)
        {
            reason = "the game returned no value";
            return null;
        }
        try
        {
            var list = Raw(value)?.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
            if (list == null)
            {
                reason = "the value is not a typed-value list";
            }
            return list;
        }
        catch
        {
            reason = "the value could not be read as a list";
            return null;
        }
    }
}
