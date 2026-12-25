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
    // --------------------------------------------------------------- results

    private static void Finish(Job job, bool partial)
    {
        if (job.Step == Step.Cleanup || job.Step == Step.Build)
        {
            return;
        }
        job.ForcedPartial |= partial;

        if (job.Mode == Mode.List)
        {
            job.ReplyCursor = 0;
            job.ReplyMessages.Clear();
            job.ReplyCount = CurrentTotal(job);
            job.Budget = Math.Max(0, job.Budget - 1);
            job.Step = Step.Build;
            return;
        }

        if (job.Mode == Mode.Options)
        {
            // Fail closed: a watchdog or frame-budget abort with no exception means the chain
            // never reached a reply, so there is no trustworthy options list to report. Completing
            // the job as an error (instead of a partial reply) stops a stuck chain from looking
            // like a successful empty result. Cleanup still runs normally before the task ends.
            job.Reply = null;
            job.ReplyError = new TimeoutException("the message options chain did not finish in time");
            job.Step = Step.Cleanup;
            return;
        }

        if (job.Mode == Mode.Board)
        {
            // Same fail-closed contract: the club chain never delivered a reply, so an empty
            // board list would be a lie. Cleanup still runs normally before the task ends.
            job.Reply = null;
            job.ReplyError = new TimeoutException("the board request chain did not finish in time");
            job.Step = Step.Cleanup;
            return;
        }

        if (job.Mode == Mode.Values)
        {
            // Fail closed for the same reason: a half-collected value set must not read as a
            // complete one. Cleanup still runs normally before the task ends.
            job.Reply = null;
            job.ReplyError = new TimeoutException("the club values read did not finish in time");
            job.Step = Step.Cleanup;
            return;
        }

        if (job.Mode == Mode.Tactics)
        {
            // Fail closed: a half-verified write must not read as verified. Cleanup still runs
            // normally before the task ends.
            LogTactics("watchdog: frames " + job.Frames + ", wall " +
                       (Environment.TickCount64 - job.StartedAt) + " ms, step " + job.Step);
            job.Reply = null;
            job.ReplyError = new TimeoutException("the tactics write did not finish in time");
            job.Step = Step.Cleanup;
            return;
        }

        if (job.Mode == Mode.Lineup)
        {
            // Fail closed: a lineup read that ran out of time must not read as "nothing filled".
            LogLineup("watchdog: frames " + job.Frames + ", wall " +
                      (Environment.TickCount64 - job.StartedAt) + " ms, step " + job.Step);
            job.Reply = null;
            job.ReplyError = new TimeoutException("the lineup read did not finish in time");
            job.Step = Step.Cleanup;
            return;
        }

        if (job.Mode == Mode.Adverts)
        {
            // Fail closed: a partial staff-adverts read must never fall through to BuildFieldsReply.
            job.Reply = null;
            job.ReplyError = new TimeoutException("the staff adverts read did not finish in time");
            job.Step = Step.Cleanup;
            return;
        }

        if (job.Mode == Mode.WorkPermit)
        {
            // Fail closed: a partial work-permit read must never fall through to BuildFieldsReply.
            job.Reply = null;
            job.ReplyError = new TimeoutException("the work permit read did not finish in time");
            job.Step = Step.Cleanup;
            return;
        }

        if (job.Mode == Mode.NewGenFlags)
        {
            // Fail closed: a partial flag read must never fall through to BuildFieldsReply.
            job.Reply = null;
            job.ReplyError = new TimeoutException("the NewGen flag read did not finish in time");
            job.Step = Step.Cleanup;
            return;
        }

        if (job.Mode == Mode.Respond)
        {
            if (job.DispatchSent)
            {
                // The write already happened. Report it as unverified instead of an error, so a
                // client does not retry a reply the game may have accepted.
                BuildRespondReply(job);
                return;
            }
            job.Reply = null;
            job.ReplyError = new TimeoutException("the message response chain did not finish in time");
            job.Step = Step.Cleanup;
            return;
        }

        job.Reply = BuildFieldsReply(job);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
    }

    private static void Abort(Job job, Exception error)
    {
        if (job.Step == Step.Cleanup)
        {
            return;
        }
        if (error != null)
        {
            job.Reply = null;
            job.ReplyError = error;
            job.Step = Step.Cleanup;
            return;
        }

        // Watchdog: return what was completed, flagged partial.
        job.ForcedPartial = true;
        if (job.Step == Step.Build)
        {
            FinalizeListReply(job, true);
            job.ReplyError = null;
            job.Step = Step.Cleanup;
            return;
        }
        Finish(job, true);
    }

    private static object BuildFieldsReply(Job job)
    {
        var partial = job.ForcedPartial || (job.Total > 0 && job.NextIndex < 1);
        return new Dictionary<string, object>
        {
            ["count"] = job.Properties.Count,
            ["partial"] = partial,
            ["properties"] = job.Properties,
        };
    }

    private static bool BuildStep(Job job)
    {
        job.Budget--;
        while (job.Budget > 0 && job.ReplyCursor < job.Rows.Count)
        {
            job.ReplyMessages.Add(BuildMessage(job, job.Rows[job.ReplyCursor]));
            job.ReplyCursor++;
            job.Budget--;
        }

        if (job.ReplyCursor < job.Rows.Count)
        {
            return false;
        }

        FinalizeListReply(job, false);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    private static void FinalizeListReply(Job job, bool partial)
    {
        var count = job.ReplyCount;
        var returned = job.ReplyMessages.Count;
        var expected = Math.Min(count, MaxMessages);
        var unresolvedSenders = job.IncludeSender && (job.PendingSenders.Count > 0 || job.SenderRow != null);
        var flagged = job.ForcedPartial || partial || returned < expected || unresolvedSenders;

        job.Reply = new Dictionary<string, object>
        {
            ["count"] = count,
            ["returned"] = returned,
            ["unread"] = job.Unread,
            ["partial"] = flagged,
            ["messages"] = new List<object>(job.ReplyMessages),
        };
    }

    private static Dictionary<string, object> BuildRowData(Row row)
    {
        object Get(string key) => row.Values.TryGetValue(key, out var value) ? value : null;
        return new Dictionary<string, object>
        {
            ["title"] = FirstTextValue(row, "ManagerTaskTitle", "DynamicTitle", "NewsTitleString"),
            ["body"] = FirstTextValue(row, "NewsFirstBubbleSpeechString", "NewsBodyString"),
            ["read"] = Get("NewsItemHasBeenRead"),
            ["can_respond"] = Get("CanRespond"),
            ["responded"] = Get("NewsHasResponded"),
            ["important"] = Get("NewsItemIsImportant"),
            ["priority"] = Get("NewsItemIsPriority"),
            ["time"] = Get("NewsItemTimeSent"),
            ["age"] = Get("NewsItemAgeString"),
            ["deadline"] = Get("ManagerTaskDeadlineDateText"),
            ["action"] = Get("NewsItemAction"),
            ["has_attachments"] = Get("AttachmentsNewsItem"),
            ["speak_to"] = Get("SpeakTo"),
        };
    }

    private static string FirstTextValue(Row row, params string[] keys)
    {
        string fallback = null;
        foreach (var key in keys)
        {
            if (!row.Values.TryGetValue(key, out var value) || value is not string text || text.Length == 0)
            {
                continue;
            }
            if (!StructuredText.HasControl(text))
            {
                return text;
            }
            fallback ??= text;
        }
        return fallback;
    }

    private static Dictionary<string, object> BuildMessage(Job job, Row row)
    {
        var message = new Dictionary<string, object>
        {
            ["index"] = row.Index,
            ["id"] = row.Identity,
        };
        if (row.Data != null)
        {
            foreach (var pair in row.Data)
            {
                message[pair.Key] = pair.Value;
            }
        }

        object sender = null;
        if (job.IncludeSender && !string.IsNullOrEmpty(row.SenderIdentity))
        {
            job.SenderCache.TryGetValue(row.SenderIdentity, out var info);
            sender = new Dictionary<string, object>
            {
                ["identity"] = row.SenderIdentity,
                ["name"] = InfoValue(info, "name"),
                ["job"] = InfoValue(info, "job"),
            };
        }
        message["sender"] = sender;
        return message;
    }

    private static object InfoValue(Dictionary<string, object> info, string key) =>
        info != null && info.TryGetValue(key, out var value) ? value : null;

    // -------------------------------------------------------------- cleanup

    /// <summary>
    /// Closes channels a few at a time. The reply is produced only after the last channel
    /// is gone, so nothing of ours runs after the client's answer.
    /// </summary>
    private static void ContinueCleanup(Job job)
    {
        if (job.Adverts?.Pending != null)
        {
            if (!job.Sweep.Contains(job.Adverts.Pending))
                job.Sweep.Add(job.Adverts.Pending);
            job.Adverts.Pending = null;
        }
        if (job.WorkPermit != null && job.WorkPermit.PendingChunk.Count > 0)
        {
            foreach (var entry in job.WorkPermit.PendingChunk)
            {
                if (entry.Channel != null && !job.Sweep.Contains(entry.Channel))
                    job.Sweep.Add(entry.Channel);
            }
            job.WorkPermit.PendingChunk.Clear();
        }
        var budget = MaxActionsPerTick;
        var stopAt = Environment.TickCount64 + MaxMillisecondsPerTick;
        // Sweep normally holds a subset of Owned, but channels taken over from a stale job are
        // queued in Sweep only, so both lists must be drained before the reply is produced.
        while (budget-- > 0 && (job.Owned.Count > 0 || job.Sweep.Count > 0) &&
            Environment.TickCount64 < stopAt)
        {
            CloseOne(job);
        }

        if (job.Owned.Count > 0 || job.Sweep.Count > 0)
        {
            return; // continue next frame; still bounded by the watchdog margin
        }

        foreach (var value in job.SenderValues.Values)
        {
            try { value?.Dispose(); } catch { }
        }
        job.SenderValues.Clear();

        if (job.WorkPermit != null)
        {
            foreach (var value in job.WorkPermit.RetainedValues)
            {
                try { value?.Dispose(); } catch { }
            }
            job.WorkPermit.RetainedValues.Clear();
        }

        if (job.NewGenFlags != null)
        {
            foreach (var value in job.NewGenFlags.Retained)
            {
                try { value?.Dispose(); } catch { }
            }
            job.NewGenFlags.Retained.Clear();
        }

        // Invariant: a job owns every channel it opened and closes all of them, so the
        // registry must be empty before the reply. Log (and clear) if that ever slips.
        if (Channels.Count != 0)
        {
            try
            {
                Plugin.Instance?.Log.LogWarning("[FmAgent] " + Channels.Count + " inbox channel(s) still registered after cleanup");
            }
            catch { }
            Channels.Clear();
        }

        _job = null;

        if (job.ReplyError != null)
        {
            job.Completion.TrySetException(job.ReplyError);
        }
        else
        {
            job.Completion.TrySetResult(job.Reply);
        }
    }

    private static bool CloseOne(Job job)
    {
        Channel channel = null;
        if (job.Sweep.Count > 0)
        {
            channel = job.Sweep[0];
            job.Sweep.RemoveAt(0);
        }
        else if (job.Owned.Count > 0)
        {
            channel = job.Owned[job.Owned.Count - 1];
        }
        if (channel == null)
        {
            return false;
        }
        CloseChannel(job, channel);
        return true;
    }

    private static void NoteTeardownFailure()
    {
        if (_teardownFailureLogged)
        {
            return;
        }
        _teardownFailureLogged = true;
        try
        {
            Plugin.Instance?.Log.LogWarning("[FmAgent] a private inbox binding node could not be removed; the game will release it with the session");
        }
        catch { }
    }

    /// <summary>
    /// Always tears the channel down: Unbind, Remove of its private root, dispose. Every
    /// channel owns its root (it is never shared with another channel or the game), so the
    /// upstream's "defer a never-delivered channel" rule is not needed here — and leaving
    /// nodes behind is what lets the game's own binding update wait on us.
    /// </summary>
    private static void CloseChannel(Job job, Channel channel)
    {
        job.Sweep.Remove(channel);
        job.Owned.Remove(channel);
        Channels.Remove(channel.Key.m_key);

        var bindings = _bindings;
        if (bindings != null)
        {
            try { bindings.Unbind(ref channel.Key, Callback()); } catch { NoteTeardownFailure(); }
            try { bindings.Remove(ref channel.Root); } catch { NoteTeardownFailure(); }
        }

        try { channel.Value?.Dispose(); } catch { }
        channel.Value = null;
        foreach (var retired in channel.Retired)
        {
            try { retired?.Dispose(); } catch { }
        }
        channel.Retired.Clear();
    }
}
