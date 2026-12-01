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
    // ------------------------------------------------------------------ rows

    private static bool RowsStep(Job job)
    {
        if (job.Chunk.Count > 0 && ChunkSettled(job))
        {
            CollectChunk(job);
            return true;
        }

        if (job.CurrentRow == null)
        {
            job.Budget--;
            if (job.Mode == Mode.Fields && job.Total == 0)
            {
                Finish(job, false);
                return true;
            }

            var limit = job.Mode == Mode.Fields ? 1 : Math.Min(CurrentTotal(job), MaxMessages);
            if (job.NextIndex >= limit)
            {
                if (job.Mode == Mode.List && job.IncludeSender && job.PendingSenders.Count > 0)
                {
                    job.Step = Step.Senders;
                    job.SenderRow = null;
                    job.SenderFields = null;
                    job.FieldCursor = 0;
                    job.Chunk.Clear();
                    return true;
                }
                Finish(job, false);
                return true;
            }

            if (job.Mode == Mode.Fields && job.Fields.Count == 0)
            {
                var first = RowAt(job, job.Index);
                if (first == null)
                {
                    return StallOrFinish(job);
                }
                EnumerateFields(job, first.Reference);
                if (job.Fields.Count == 0)
                {
                    Finish(job, false);
                    return true;
                }
                job.CurrentRow = first;
                job.FieldCursor = 0;
                return true;
            }

            var row = RowAt(job, job.Mode == Mode.Fields ? job.Index : job.NextIndex);
            if (row == null)
            {
                return StallOrFinish(job);
            }
            job.CurrentRow = row;
            job.FieldCursor = 0;
            job.StallSince = 0;
            return true;
        }

        if (job.Chunk.Count < ChunkSize && job.FieldCursor < job.Fields.Count)
        {
            job.Budget--;
            var field = job.Fields[job.FieldCursor++];
            if (!Accepts(job.CurrentRow.Reference, field.Id))
            {
                return true;
            }
            var channel = TryOpenChannel(job, job.CurrentRow.Reference, field, job.Human, job.Team);
            if (channel != null)
            {
                job.Chunk.Add(channel);
                if (job.Chunk.Count == 1)
                {
                    job.ChunkStartedAt = Environment.TickCount64;
                }
            }
            return true;
        }

        if (job.FieldCursor >= job.Fields.Count && job.Chunk.Count == 0)
        {
            CompleteRow(job);
            return true;
        }

        return false; // waiting for the current chunk's callbacks
    }

    /// <summary>True once the page cannot progress any further: end partial instead of hanging.</summary>
    private static bool StallOrFinish(Job job)
    {
        if (job.StallSince == 0)
        {
            job.StallSince = Environment.TickCount64;
        }
        if (Environment.TickCount64 - job.StallSince < StallTimeoutMs)
        {
            return false;
        }
        job.ForcedPartial = true;
        Finish(job, true);
        return true;
    }

    private static void CollectChunk(Job job)
    {
        foreach (var channel in job.Chunk)
        {
            if (!channel.Ready)
            {
                continue;
            }
            if (channel.Field != null)
            {
                channel.Field.Delivered = true;
            }
            Extract(job, channel);
        }
        job.Sweep.AddRange(job.Chunk);
        job.Chunk.Clear();
    }

    /// <summary>Managed-only readiness test: no native calls, no looping over the page.</summary>
    private static bool ChunkSettled(Job job, int coldGraceMs = ColdGraceMs)
    {
        var allReady = true;
        var warm = false;
        var cold = false;
        foreach (var channel in job.Chunk)
        {
            if (channel.Ready)
            {
                continue;
            }
            allReady = false;
            if (channel.Field != null && channel.Field.Delivered)
            {
                warm = true;
            }
            else
            {
                cold = true;
            }
        }
        if (allReady)
        {
            return true;
        }
        var elapsed = Environment.TickCount64 - job.ChunkStartedAt;
        if (elapsed >= ChunkTimeoutMs)
        {
            return true;
        }
        if (warm)
        {
            return false;
        }
        return cold && elapsed >= coldGraceMs;
    }

    private static void CompleteRow(Job job)
    {
        var row = job.CurrentRow;
        if (job.Mode == Mode.Fields)
        {
            job.NextIndex = 1;
        }
        else
        {
            row.Data = BuildRowData(row);
            job.Rows.Add(row);
            job.NextIndex++;
            if (job.IncludeSender && !string.IsNullOrEmpty(row.SenderIdentity) &&
                !job.SenderQueued.Contains(row.SenderIdentity))
            {
                job.SenderQueued.Add(row.SenderIdentity);
                job.PendingSenders.Add(row.SenderIdentity);
            }
        }
        job.CurrentRow = null;
        job.FieldCursor = 0;
        job.ChunkStartedAt = 0;
    }

    private static void Extract(Job job, Channel channel)
    {
        if (job.Step == Step.Senders)
        {
            ExtractSender(job, channel);
            return;
        }

        if (job.Mode == Mode.Fields)
        {
            job.Properties.Add(new Dictionary<string, object>
            {
                ["name"] = channel.Field.Key,
                ["value"] = DescribeValue(channel.Value),
            });
            return;
        }

        var row = job.CurrentRow;
        if (row == null)
        {
            return;
        }

        var key = channel.Field.Key;
        object decoded;
        switch (key)
        {
            case "NewsPersonSender":
                var sender = ReferenceOf(channel);
                decoded = null;
                if (sender != null)
                {
                    try { decoded = sender.GetPersistentIdentity(); } catch { decoded = null; }
                    if (decoded is string identity && identity.Length > 0)
                    {
                        row.SenderIdentity = identity;
                        if (!job.SenderRefs.ContainsKey(identity))
                        {
                            job.SenderRefs[identity] = sender;
                            try { job.SenderValues[identity] = TypedValue.CreateCopyFrom(channel.Value); } catch { }
                        }
                    }
                }
                break;
            case "SpeakTo":
                decoded = IdentityOf(channel.Value);
                break;
            case "AttachmentsNewsItem":
                decoded = AttachmentPresence(channel.Value);
                break;
            case "NewsItemAction":
                decoded = ParseInt(channel.Value);
                break;
            case "NewsItemHasBeenRead":
            case "NewsItemIsImportant":
            case "NewsItemIsPriority":
            case "CanRespond":
            case "NewsHasResponded":
                decoded = ParseBool(channel.Value);
                break;
            default:
                decoded = CleanString(channel.Value);
                break;
        }
        row.Values[key] = decoded;
    }

    // ---------------------------------------------------------------- sender

    private static bool SendersStep(Job job)
    {
        if (job.Chunk.Count > 0 && ChunkSettled(job))
        {
            CollectChunk(job);
            return true;
        }

        if (job.SenderRow == null)
        {
            job.Budget--;
            if (job.PendingSenders.Count == 0)
            {
                Finish(job, false);
                return true;
            }

            var identity = job.PendingSenders[0];
            job.PendingSenders.RemoveAt(0);
            job.SenderIdentity = identity;
            if (!job.SenderRefs.TryGetValue(identity, out var reference) || reference == null)
            {
                job.SenderCache[identity] = null;
                job.SenderIdentity = null;
                return true;
            }

            job.SenderFields = BuildSenderFields(reference);
            job.SenderRow = new Row { Reference = reference };
            job.FieldCursor = 0;
            if (job.SenderFields.Count == 0)
            {
                job.SenderCache[identity] = SenderResult(null, null);
                LogSender(identity, null, null, null, null);
                job.SenderRow = null;
                job.SenderIdentity = null;
            }
            return true;
        }

        if (job.Chunk.Count < ChunkSize && job.FieldCursor < job.SenderFields.Count)
        {
            job.Budget--;
            var field = job.SenderFields[job.FieldCursor++];
            if (!Accepts(job.SenderRow.Reference, field.Id))
            {
                return true;
            }
            var channel = TryOpenChannel(job, job.SenderRow.Reference, field, job.Human, job.Team);
            if (channel != null)
            {
                job.Chunk.Add(channel);
                if (job.Chunk.Count == 1)
                {
                    job.ChunkStartedAt = Environment.TickCount64;
                }
            }
            return true;
        }

        if (job.FieldCursor >= job.SenderFields.Count && job.Chunk.Count == 0)
        {
            CompleteSender(job);
            return true;
        }

        return false;
    }

    private static void ExtractSender(Job job, Channel channel)
    {
        var row = job.SenderRow;
        if (row == null || channel.Value == null || channel.Value.IsNull)
        {
            return;
        }

        string text;
        try { text = channel.Value.AsString(); } catch { return; }
        if (text == null)
        {
            return;
        }
        text = StructuredText.Unpack(text);

        var type = channel.Value.DataType?.FullName ?? "";
        if (type != "System.String" && (type == "System.Boolean" || !IsScalar(type)))
        {
            return;
        }
        if (string.IsNullOrEmpty(text) || !HasLetter(text))
        {
            return;
        }

        if (channel.Field.Kind == FieldKind.SenderName)
        {
            if (!row.Values.ContainsKey("name"))
            {
                row.Values["name"] = text;
                row.Values["name_source"] = channel.Field.Key;
            }
        }
        else if (channel.Field.Kind == FieldKind.SenderJob)
        {
            if (!row.Values.ContainsKey("job"))
            {
                row.Values["job"] = text;
                row.Values["job_source"] = channel.Field.Key;
            }
        }
    }

    private static void CompleteSender(Job job)
    {
        var identity = job.SenderIdentity;
        string name = null;
        string jobText = null;
        string nameKey = null;
        string jobKey = null;
        if (job.SenderRow != null)
        {
            if (job.SenderRow.Values.TryGetValue("name", out var n)) name = n as string;
            if (job.SenderRow.Values.TryGetValue("job", out var j)) jobText = j as string;
            if (job.SenderRow.Values.TryGetValue("name_source", out var ns)) nameKey = ns as string;
            if (job.SenderRow.Values.TryGetValue("job_source", out var js)) jobKey = js as string;
        }
        if (identity != null)
        {
            job.SenderCache[identity] = SenderResult(name, jobText);
            LogSender(identity, name, nameKey, jobText, jobKey);
        }
        job.SenderRow = null;
        job.SenderFields = null;
        job.SenderIdentity = null;
        job.FieldCursor = 0;
        job.ChunkStartedAt = 0;
    }

    private static Dictionary<string, object> SenderResult(string name, string job) =>
        new()
        {
            ["name"] = name,
            ["job"] = job,
        };

    /// <summary>
    /// Sender name/job discovery: a PersonReference has no known field names, so its
    /// properties are enumerated and the best name-/job-looking candidates are opened,
    /// the first delivered text winning per kind.
    /// </summary>
    private static List<Field> BuildSenderFields(InteropReference sender)
    {
        var names = new List<Field>();
        var jobs = new List<Field>();
        foreach (var property in EnumerateProperties(sender, 256))
        {
            var lower = property.Value.ToLowerInvariant();
            var namePriority = NamePriority(lower);
            if (namePriority >= 0 && names.Count < 6)
            {
                names.Add(new Field { Key = property.Value, Id = property.Key, Kind = FieldKind.SenderName, Priority = namePriority });
            }
            var jobPriority = JobPriority(lower);
            if (jobPriority >= 0 && jobs.Count < 6)
            {
                jobs.Add(new Field { Key = property.Value, Id = property.Key, Kind = FieldKind.SenderJob, Priority = jobPriority });
            }
        }
        Order(names);
        Order(jobs);
        var fields = names;
        fields.AddRange(jobs);
        if (fields.Count > MaxSenderFields)
        {
            fields.RemoveRange(MaxSenderFields, fields.Count - MaxSenderFields);
        }
        return fields;
    }

    private static void Order(List<Field> fields) =>
        fields.Sort((a, b) => a.Priority != b.Priority
            ? a.Priority.CompareTo(b.Priority)
            : string.CompareOrdinal(a.Key, b.Key));

    private static readonly string[] NotPersonNames =
    {
        "team", "club", "media", "source", "stadium", "city", "nation", "league",
        "competition", "shortlist", "group", "company", "urname",
    };

    private static int NamePriority(string lower)
    {
        if (lower == "name") return 0;
        if (lower == "personname") return 1;
        if (lower == "fullname" || lower == "displayname" || lower == "commonname" || lower == "knownname") return 2;
        if (lower.EndsWith("name", StringComparison.Ordinal) && !ContainsAny(lower, NotPersonNames)) return 3;
        return -1;
    }

    private static int JobPriority(string lower)
    {
        if (lower == "job") return 0;
        if (lower == "jobtitle" || lower == "jobname") return 1;
        if (lower == "jobstring" || lower == "currentjob" || lower == "personjob" || lower == "jobrole") return 2;
        if (lower.IndexOf("job", StringComparison.Ordinal) >= 0) return 3;
        return -1;
    }

    private static bool ContainsAny(string text, string[] parts)
    {
        foreach (var part in parts)
        {
            if (text.IndexOf(part, StringComparison.Ordinal) >= 0)
            {
                return true;
            }
        }
        return false;
    }

    private static bool HasLetter(string text)
    {
        foreach (var character in text)
        {
            if (char.IsLetter(character))
            {
                return true;
            }
        }
        return false;
    }

    private static void LogSender(string identity, string name, string nameProperty, string job, string jobProperty)
    {
        try
        {
            Plugin.Instance?.Log.LogInfo("[FmAgent] inbox sender " + identity + ": name" +
                (nameProperty == null ? "=none" : "='" + name + "' via " + nameProperty) +
                ", job" + (jobProperty == null ? "=none" : "='" + job + "' via " + jobProperty));
        }
        catch
        {
            // Logging is best effort.
        }
    }
}
