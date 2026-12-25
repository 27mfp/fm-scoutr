using System;
using System.Collections.Generic;
using System.Text.Json.Nodes;
using System.Threading.Tasks;
using Il2CppInterop.Runtime.InteropTypes;
using SI.Bindable;
using SI.Core;
using SI.Interop;

namespace FmAgent;

internal static partial class Inbox
{
    private const int NewGenFlagsMaxPersonsDefault = 24;
    private const int NewGenFlagsMaxPersonsCap = 64;
    private const int NewGenFlagsMaxProperties = 8;
    private const int NewGenFlagsMaxTreeNodes = 40000;
    private const int NewGenFlagsBudgetMs = 6000;
    private const int NewGenFlagsScanMs = 1200;

    private struct FlagSpec
    {
        public string Property;
        public string Key;
    }

    private sealed class NewGenFlagsState
    {
        public int Phase;
        public FlagSpec[] Specs = Array.Empty<FlagSpec>();
        public int Limit = NewGenFlagsMaxPersonsDefault;
        public readonly List<FM.UI.PersonReference> Persons = new();
        public readonly HashSet<string> Seen = new(StringComparer.Ordinal);
        public readonly List<TypedValue> Retained = new();
        public readonly List<Dictionary<string, object>> Rows = new();
        public bool Truncated;
        public int PersonIndex;
        public int SpecIndex;
        public readonly List<(Channel Channel, int Person, string Key)> Pending = new();
        public long PendingStartedAt;
        public long Deadline;
    }

    /// <summary>
    /// Read-only: opens one property channel per named property on each
    /// <c>FM.UI.PersonReference</c> the active bindings tree binds. The caller names the
    /// properties and their reply keys (ADR 0011): the plugin knows no NewGen meaning. Nothing is
    /// clicked, sent or written; a channel that does not answer leaves that key out of the row.
    /// </summary>
    public static Task<object> BeginNewGenFlags(string raw)
    {
        var (specs, limit) = ParseNewGenFlagRequest(raw);
        var job = BeginJob(Mode.NewGenFlags, false, false);
        job.NewGenFlags = new NewGenFlagsState { Specs = specs, Limit = limit };
        return job.Completion.Task;
    }

    private static (FlagSpec[] Specs, int Limit) ParseNewGenFlagRequest(string raw)
    {
        var specs = new List<FlagSpec>();
        var limit = NewGenFlagsMaxPersonsDefault;
        if (!string.IsNullOrWhiteSpace(raw) && JsonNode.Parse(raw) is JsonObject request)
        {
            if (request["properties"] is JsonArray properties)
            {
                foreach (var item in properties)
                {
                    if (specs.Count >= NewGenFlagsMaxProperties) break;
                    var property = item?["property"]?.GetValue<string>()?.Trim();
                    var key = item?["key"]?.GetValue<string>()?.Trim();
                    if (string.IsNullOrEmpty(property) || string.IsNullOrEmpty(key)) continue;
                    if (property.Length > 64 || key.Length > 64) continue;
                    specs.Add(new FlagSpec { Property = property, Key = key });
                }
            }
            if (request["limit"] is JsonValue limitNode && limitNode.TryGetValue<int>(out var parsed))
            {
                limit = Math.Clamp(parsed, 1, NewGenFlagsMaxPersonsCap);
            }
        }
        if (specs.Count == 0)
        {
            throw new ArgumentException("newgen_flags needs properties: [{property, key}, ...]");
        }
        return (specs.ToArray(), limit);
    }

    private static void CollectBoundPersonRefs(NewGenFlagsState st)
    {
        var root = BindingsInstance()?.RootNode;
        if (root?.FirstChild is not { } first)
        {
            throw new InvalidOperationException("the bindings tree is unavailable");
        }

        var stack = new Stack<IReadOnlyNode>();
        stack.Push(first);
        var visited = 0;
        var scanDeadline = Environment.TickCount64 + NewGenFlagsScanMs;
        for (; stack.Count > 0 && visited < NewGenFlagsMaxTreeNodes; visited++)
        {
            if ((visited & 0x3f) == 0 && Environment.TickCount64 > scanDeadline)
            {
                // The bindings tree can be huge; the scan is time-bounded and reports a partial
                // read as truncated rather than stalling the game's main thread.
                st.Truncated = true;
                return;
            }
            var node = stack.Pop();
            IReadOnlyNode child = null;
            try
            {
                if (node.NextSibling is { } sibling) stack.Push(sibling);
                child = node.FirstChild;
                if (child != null) stack.Push(child);
            }
            catch { }

            // Values live on leaves; reading a value on every internal node is far too slow.
            if (child != null) continue;

            string name;
            try { name = node.Name; } catch { continue; }
            if (name != null
                && (name.StartsWith("FmAgent", StringComparison.Ordinal)
                    || name.StartsWith("PortalScreen", StringComparison.Ordinal)))
            {
                continue;
            }
            if (name == null || name.IndexOf("Person", StringComparison.Ordinal) < 0) continue;

            TypedValue value;
            try { value = node.Value; } catch { continue; }
            if (value == null || value.IsNull) continue;

            FM.UI.PersonReference person;
            try { person = Raw(value)?.TryCast<FM.UI.PersonReference>(); } catch { person = null; }
            if (person == null) continue;

            string identity;
            try { identity = person.GetPersistentIdentity(); } catch { identity = null; }
            if (string.IsNullOrWhiteSpace(identity) || !st.Seen.Add(identity)) continue;
            if (st.Persons.Count >= st.Limit)
            {
                st.Truncated = true;
                return;
            }
            TypedValue retained = null;
            try { retained = TypedValue.CreateCopyFrom(value); } catch { retained = null; }
            if (retained != null) st.Retained.Add(retained);
            st.Persons.Add(person);
        }
        if (stack.Count > 0)
        {
            st.Truncated = true;
        }
    }

    private static bool NewGenFlagsSettled(NewGenFlagsState st)
    {
        foreach (var entry in st.Pending)
        {
            if (!entry.Channel.Ready)
            {
                return Environment.TickCount64 - st.PendingStartedAt >= WorkPermitColdGraceMs;
            }
        }
        return true;
    }

    private static void CollectNewGenFlagsChunk(Job job, NewGenFlagsState st)
    {
        foreach (var entry in st.Pending)
        {
            var value = entry.Channel.Value;
            if (entry.Channel.Ready && value != null && !value.IsNull)
            {
                var converted = ConvertWorkPermitScalar(value);
                if (converted != null)
                {
                    st.Rows[entry.Person][entry.Key] = converted;
                }
            }
            job.Sweep.Add(entry.Channel);
        }
        st.Pending.Clear();
    }

    private static bool NewGenFlagsStep(Job job)
    {
        var st = job.NewGenFlags;

        if (st.Phase == 0)
        {
            job.Budget--;
            st.Deadline = Environment.TickCount64 + NewGenFlagsBudgetMs;
            CollectBoundPersonRefs(st);
            foreach (var _ in st.Persons)
            {
                st.Rows.Add(new Dictionary<string, object>(StringComparer.Ordinal));
            }
            st.Phase = 1;
            return true;
        }

        if (st.Phase == 1)
        {
            if (st.Pending.Count == 0 && Environment.TickCount64 >= st.Deadline)
            {
                // Out of time: report what was read, flagged as truncated, never as complete.
                st.Truncated = true;
                st.Phase = 2;
                return true;
            }

            if (st.Pending.Count < ChunkSize
                && job.Owned.Count < MaxOpenChannels
                && st.PersonIndex < st.Persons.Count
                && Environment.TickCount64 < st.Deadline)
            {
                if (st.SpecIndex >= st.Specs.Length)
                {
                    st.PersonIndex++;
                    st.SpecIndex = 0;
                    return true;
                }
                job.Budget--;
                var spec = st.Specs[st.SpecIndex++];
                var source = st.Persons[st.PersonIndex].TryCast<Il2CppSystem.Object>();
                var field = new Field { Key = spec.Property, Kind = FieldKind.Value };
                var ownId = SourcePropertyId(source, spec.Property);
                if (ownId.HasValue)
                {
                    field.Id = ownId.Value;
                }
                else if (!TryProperty(field))
                {
                    return true;
                }
                var channel = TryOpenChannel(job, source, field, job.Human, job.Team);
                if (channel != null)
                {
                    st.Pending.Add((channel, st.PersonIndex, spec.Key));
                    st.PendingStartedAt = Environment.TickCount64;
                }
                return true;
            }

            if (st.Pending.Count > 0)
            {
                if (!NewGenFlagsSettled(st))
                {
                    return false;
                }
                CollectNewGenFlagsChunk(job, st);
                return true;
            }

            if (st.PersonIndex < st.Persons.Count)
            {
                return true;
            }
            st.Phase = 2;
            return true;
        }

        job.Budget--;
        var rows = new List<object>();
        foreach (var row in st.Rows)
        {
            if (row.Count == 0) continue;
            var rendered = new Dictionary<string, object>(StringComparer.Ordinal);
            foreach (var spec in st.Specs)
            {
                rendered[spec.Key] = row.TryGetValue(spec.Key, out var value) ? value : null;
            }
            rows.Add(rendered);
        }
        job.Reply = new Dictionary<string, object>
        {
            ["scope"] = "bound_person_references",
            ["persons"] = st.Persons.Count,
            ["truncated"] = st.Truncated,
            ["rows"] = rows,
            ["complete"] = true,
        };
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }
}
