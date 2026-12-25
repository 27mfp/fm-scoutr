using System;
using System.Collections.Generic;
using System.Globalization;
using System.Reflection;
using System.Text;
using System.Threading.Tasks;
using Il2CppInterop.Runtime.InteropTypes;
using SI.Bindable;
using SI.Bindable.Reference.Core;
using SI.Core;
using SI.Interop;

namespace FmAgent;

internal static partial class Inbox
{
    private const int WorkPermitMaxTreeNodes = 40000;
    private const int WorkPermitMaxProperties = 3000;
    private const int WorkPermitEnumChunk = 300;
    private const int WorkPermitColdGraceMs = 450;
    private const int WorkPermitMaxListItems = 32;
    private const int WorkPermitMaxTextChars = 2000;
    private const int WorkPermitMaxNestedRefs = 2;

    private static readonly (string Property, string Key)[] WorkPermitFieldSpecs =
    {
        ("RequiresPlayingWorkPermit", "required"),
        ("RequiresNonPlayingWorkPermit", "non_playing_required"),
        ("CanViewWorkPermitStatus", "can_view"),
        ("IsEuNational", "is_eu_national"),
        ("EligibleToSignUpForClub", "eligible_to_sign"),
        ("BrexitWorkPermitPoints", "gbe_points"),
        ("WorkPermitStatus", "status"),
        ("WorkPermitChance", "chance"),
        ("WorkPermitHasCurrentApplication", "has_application"),
        ("WorkPermitCurrentApplicationStatus", "application_status"),
        ("WorkPermitCurrentApplicationDetails", "details"),
        ("WorkPermitFutureApplicationWouldBeGranted", "future_would_be_granted"),
        ("WorkPermitFutureApplicationFeedback", "feedback"),
        ("WorkPermitApplicationCost", "application_cost"),
        ("WorkPermitAppealCost", "appeal_cost"),
        ("WorkPermitDaysBeforeApplicationAllowed", "days_before_application_allowed"),
        ("WorkPermitCriteriaIntro", "criteria_intro"),
        ("WorkPermitCriteria", "criteria"),
        ("WorkPermitEscSlotsAllowed", "esc_slots_allowed"),
        ("WorkPermitEscSlotsEmpty", "esc_slots_empty"),
        ("WorkPermitEscSlotsFull", "esc_slots_full"),
        ("WorkPermitEscMatchesPlayed", "esc_matches_played"),
        ("WorkPermitEscExplanation", "esc_explanation"),
        ("WorkPermitSpeakTo", "speak_to_available"),
        ("EndDate", "end_date"),
    };

    private static readonly string[] WorkPermitIdentityProps =
    {
        "Name",
        "FullName",
    };

    private static readonly string[] WorkPermitNestedRefProps =
    {
        "WorkPermit",
        "PlayingWorkPermit",
    };

    private static readonly HashSet<string> WorkPermitPersonAllowlist = BuildWorkPermitAllowlist(includeNestedOnly: false);
    private static readonly HashSet<string> WorkPermitNestedAllowlist = BuildWorkPermitAllowlist(includeNestedOnly: true);

    private static HashSet<string> BuildWorkPermitAllowlist(bool includeNestedOnly)
    {
        var set = new HashSet<string>(StringComparer.Ordinal);
        foreach (var (prop, _) in WorkPermitFieldSpecs)
        {
            if (!includeNestedOnly && prop == "EndDate")
                continue;
            if (includeNestedOnly && prop == "WorkPermitSpeakTo")
                continue;
            set.Add(prop);
        }
        if (!includeNestedOnly)
        {
            foreach (var prop in WorkPermitIdentityProps) set.Add(prop);
            foreach (var prop in WorkPermitNestedRefProps) set.Add(prop);
        }
        return set;
    }

    private sealed class WorkPermitQueueItem
    {
        public Il2CppSystem.Object Source;
        public string PropName;
        public uint PropId;
        public string CanonicalKey;
        public bool IsIdentity;
        public bool IsNestedProbe;
        public bool FromNested;
    }

    private sealed class WorkPermitState
    {
        public int Phase; // 0 = resolve person, 1 = enumerate properties, 2 = read chunked channels, 3 = verify & finish
        public FM.UI.PersonReference PersonRef;
        public string PersonIdentity;
        public string PersonName;
        public bool PropertiesTruncated;

        public Il2CppSystem.Object EnumSource;
        public InteropReference EnumInterop;
        public bool EnumIsNested;
        public Il2CppSystem.Collections.Generic.List<PropertyID> EnumList;
        public int EnumCursor;
        public Dictionary<string, uint> EnumMatched;

        public readonly List<WorkPermitQueueItem> Queue = new();
        public int QueueIndex;
        public readonly List<(Channel Channel, WorkPermitQueueItem Item)> PendingChunk = new();
        public long ChunkStartedAt;

        public readonly List<Il2CppSystem.Object> NestedRefs = new();
        public readonly HashSet<IntPtr> NestedSeen = new();
        public int NestedIndex;
        public readonly List<TypedValue> RetainedValues = new();

        public readonly Dictionary<string, object> Fields = new(StringComparer.Ordinal);
        public readonly List<string> SupportedProperties = new();
        public readonly HashSet<string> SupportedSeen = new(StringComparer.Ordinal);
    }

    /// <summary>
    /// Read-only: reads allowlisted work-permit and GBE eligibility properties directly from the
    /// active PlayerReport's uniquely bound FM.UI.PersonReference (and any nested
    /// FM.UI.WorkPermitReference it exposes). Strictly scoped and fail-closed.
    /// </summary>
    public static Task<object> BeginWorkPermitRead()
    {
        if (!GameState.OpenPanels().Contains("PlayerReport"))
        {
            return Task.FromException<object>(
                new InvalidOperationException("PlayerReport is not open"));
        }
        var job = BeginJob(Mode.WorkPermit, false, false);
        job.WorkPermit = new WorkPermitState();
        return job.Completion.Task;
    }

    private static (FM.UI.PersonReference Reference, string Identity) FindBoundPlayerReportPerson()
    {
        var panels = GameState.OpenPanels();
        if (!panels.Contains("PlayerReport"))
        {
            throw new InvalidOperationException("PlayerReport is not open");
        }

        var root = BindingsInstance()?.RootNode;
        if (root?.FirstChild is not { } first)
        {
            throw new InvalidOperationException("no bound PlayerReport person reference");
        }

        FM.UI.PersonReference matchedRef = null;
        string matchedIdentity = null;
        var pending = new Stack<(IReadOnlyNode Node, bool InReportHeader)>();
        pending.Push((first, false));

        var visited = 0;
        for (; pending.Count > 0 && visited < WorkPermitMaxTreeNodes; visited++)
        {
            var (node, inReportHeader) = pending.Pop();
            try
            {
                if (node.NextSibling is { } sibling)
                    pending.Push((sibling, inReportHeader));
            }
            catch { }

            string name;
            try { name = node.Name; } catch { continue; }
            if (name != null
                && (name.StartsWith("FmAgent", StringComparison.Ordinal)
                    || name.StartsWith("PortalScreen", StringComparison.Ordinal)))
                continue;

            var nextInHeader = inReportHeader
                || (name != null && name.StartsWith("PlayerReportHeaderRemapper", StringComparison.Ordinal));

            try
            {
                if (node.FirstChild is { } child)
                    pending.Push((child, nextInHeader));
            }
            catch { }

            if (!inReportHeader || !string.Equals(name, "Person", StringComparison.Ordinal))
                continue;

            TypedValue value;
            try { value = node.Value; } catch { continue; }
            if (value == null || value.IsNull)
                continue;

            FM.UI.PersonReference personRef;
            try { personRef = Raw(value)?.TryCast<FM.UI.PersonReference>(); } catch { personRef = null; }
            if (personRef == null)
                continue;

            string identity;
            try { identity = personRef.GetPersistentIdentity(); } catch { identity = null; }
            if (string.IsNullOrWhiteSpace(identity))
            {
                throw new InvalidOperationException("bound PlayerReport person reference has empty persistent identity");
            }

            if (matchedIdentity == null)
            {
                matchedIdentity = identity;
                matchedRef = personRef;
            }
            else if (!string.Equals(matchedIdentity, identity, StringComparison.Ordinal))
            {
                throw new InvalidOperationException("ambiguous PlayerReport person reference");
            }
        }

        if (pending.Count > 0)
        {
            throw new InvalidOperationException("binding tree budget exceeded");
        }
        if (matchedRef == null || string.IsNullOrWhiteSpace(matchedIdentity))
        {
            throw new InvalidOperationException("no bound PlayerReport person reference");
        }

        return (matchedRef, matchedIdentity);
    }

    private static Il2CppSystem.Collections.Generic.List<PropertyID> CollectPropertyIds(Il2CppSystem.Object source)
    {
        var list = new Il2CppSystem.Collections.Generic.List<PropertyID>();
        if (source == null) return list;
        try
        {
            var interop = source.TryCast<InteropReference>();
            if (interop != null)
            {
                interop.GetProperties(list);
                return list;
            }
        }
        catch { }
        try
        {
            var data = source.TryCast<IDataReference>();
            if (data != null)
            {
                data.GetProperties(list);
                return list;
            }
        }
        catch { }
        try
        {
            var concreteType = RuntimeTypeOf(source);
            var listType = typeof(Il2CppSystem.Collections.Generic.List<PropertyID>);
            var getMethod = concreteType.GetMethod(
                "GetProperties",
                BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance,
                null,
                new[] { listType },
                null) ?? concreteType.GetMethod("GetProperties", new[] { listType });
            if (getMethod != null)
            {
                var castMethod = typeof(Il2CppObjectBase).GetMethod("TryCast")?.MakeGenericMethod(concreteType);
                var typed = castMethod?.Invoke(source, null) ?? source;
                getMethod.Invoke(typed, new object[] { list });
            }
        }
        catch { }
        return list;
    }

    private static void StartWorkPermitEnum(WorkPermitState st, Il2CppSystem.Object source, bool isNested)
    {
        st.EnumSource = source;
        try { st.EnumInterop = source?.TryCast<InteropReference>(); } catch { st.EnumInterop = null; }
        st.EnumIsNested = isNested;
        st.EnumList = CollectPropertyIds(source);
        if (st.EnumList != null && st.EnumList.Count > WorkPermitMaxProperties)
        {
            st.PropertiesTruncated = true;
            try
            {
                Plugin.Instance?.Log.LogWarning(
                    $"[FmAgent] work_permit_read property enumeration capped at {WorkPermitMaxProperties} of {st.EnumList.Count}");
            }
            catch { }
        }
        st.EnumCursor = 0;
        st.EnumMatched = new Dictionary<string, uint>(StringComparer.Ordinal);
        st.Phase = 1;
    }

    private static void RecordSupportedProperty(WorkPermitState st, string propName)
    {
        if (st.SupportedSeen.Add(propName))
        {
            st.SupportedProperties.Add(propName);
        }
    }

    private static bool WorkPermitChunkSettled(WorkPermitState st)
    {
        var allReady = true;
        foreach (var entry in st.PendingChunk)
        {
            if (!entry.Channel.Ready)
            {
                allReady = false;
                break;
            }
        }
        if (allReady) return true;
        return Environment.TickCount64 - st.ChunkStartedAt >= WorkPermitColdGraceMs;
    }

    private static void CollectWorkPermitChunk(Job job, WorkPermitState st)
    {
        foreach (var entry in st.PendingChunk)
        {
            if (entry.Channel.Ready && entry.Channel.Value != null && !entry.Channel.Value.IsNull)
            {
                ConsumeWorkPermitChannel(st, entry.Item, entry.Channel.Value);
            }
            job.Sweep.Add(entry.Channel);
        }
        st.PendingChunk.Clear();
    }

    private static bool WorkPermitStep(Job job)
    {
        var st = job.WorkPermit;

        // Phase 0: verify PlayerReport is open and resolve the single bound PersonReference.
        if (st.Phase == 0)
        {
            job.Budget--;
            var (personRef, identity) = FindBoundPlayerReportPerson();
            st.PersonRef = personRef;
            st.PersonIdentity = identity;
            StartWorkPermitEnum(st, personRef.TryCast<Il2CppSystem.Object>(), isNested: false);
            return true;
        }

        // Phase 1: chunked enumeration of exposed allowlisted property IDs on the current source.
        if (st.Phase == 1)
        {
            job.Budget--;
            var allowlist = st.EnumIsNested ? WorkPermitNestedAllowlist : WorkPermitPersonAllowlist;
            var total = st.EnumList == null ? 0 : Math.Min(st.EnumList.Count, WorkPermitMaxProperties);
            var end = Math.Min(total, st.EnumCursor + WorkPermitEnumChunk);
            for (; st.EnumCursor < end; st.EnumCursor++)
            {
                var id = st.EnumList[st.EnumCursor].id;
                var pname = PropertyName(id);
                if (string.IsNullOrEmpty(pname) || !allowlist.Contains(pname) || st.EnumMatched.ContainsKey(pname))
                    continue;
                if (st.EnumInterop != null && !Accepts(st.EnumInterop, id))
                    continue;
                st.EnumMatched[pname] = id;
            }
            if (st.EnumCursor < total)
            {
                return true;
            }

            st.Queue.Clear();
            st.QueueIndex = 0;

            if (!st.EnumIsNested)
            {
                foreach (var prop in WorkPermitIdentityProps)
                {
                    if (st.EnumMatched.TryGetValue(prop, out var id))
                    {
                        st.Queue.Add(new WorkPermitQueueItem
                        {
                            Source = st.EnumSource,
                            PropName = prop,
                            PropId = id,
                            IsIdentity = true,
                        });
                    }
                }
            }

            foreach (var (prop, key) in WorkPermitFieldSpecs)
            {
                if (!st.EnumIsNested && prop == "EndDate")
                    continue;
                if (st.EnumIsNested && prop == "WorkPermitSpeakTo")
                    continue;
                if (!st.EnumMatched.TryGetValue(prop, out var id))
                    continue;
                RecordSupportedProperty(st, prop);
                if (st.Fields.ContainsKey(key))
                    continue;
                st.Queue.Add(new WorkPermitQueueItem
                {
                    Source = st.EnumSource,
                    PropName = prop,
                    PropId = id,
                    CanonicalKey = key,
                    FromNested = st.EnumIsNested,
                });
            }

            if (!st.EnumIsNested)
            {
                foreach (var prop in WorkPermitNestedRefProps)
                {
                    if (st.EnumMatched.TryGetValue(prop, out var id))
                    {
                        RecordSupportedProperty(st, prop);
                        st.Queue.Add(new WorkPermitQueueItem
                        {
                            Source = st.EnumSource,
                            PropName = prop,
                            PropId = id,
                            IsNestedProbe = true,
                        });
                    }
                }
            }

            st.EnumSource = null;
            st.EnumInterop = null;
            st.EnumList = null;
            st.EnumMatched = null;
            st.Phase = 2;
            return true;
        }

        // Phase 2: open allowlisted property channels in bounded parallel chunks (capped by
        // ChunkSize and MaxOpenChannels - job.Owned.Count) with WorkPermitColdGraceMs settlement.
        if (st.Phase == 2)
        {
            while (st.QueueIndex < st.Queue.Count)
            {
                var next = st.Queue[st.QueueIndex];
                if (next.PropName == "FullName" && !string.IsNullOrEmpty(st.PersonName))
                {
                    st.QueueIndex++;
                    continue;
                }
                if (!next.IsIdentity && !next.IsNestedProbe && st.Fields.ContainsKey(next.CanonicalKey))
                {
                    st.QueueIndex++;
                    continue;
                }
                break;
            }

            var canOpenMore = st.QueueIndex < st.Queue.Count
                && st.PendingChunk.Count < ChunkSize
                && job.Owned.Count < MaxOpenChannels;

            if (canOpenMore)
            {
                job.Budget--;
                var item = st.Queue[st.QueueIndex++];
                var field = new Field { Key = item.PropName, Id = item.PropId, Kind = FieldKind.Value };
                var ch = TryOpenChannel(job, item.Source, field, job.Human, job.Team);
                if (ch != null)
                {
                    st.PendingChunk.Add((ch, item));
                    st.ChunkStartedAt = Environment.TickCount64;
                }
                return true;
            }

            if (st.PendingChunk.Count > 0)
            {
                if (!WorkPermitChunkSettled(st))
                {
                    return false;
                }
                CollectWorkPermitChunk(job, st);
                return true;
            }

            if (st.NestedIndex < st.NestedRefs.Count)
            {
                var nested = st.NestedRefs[st.NestedIndex++];
                StartWorkPermitEnum(st, nested, isNested: true);
                return true;
            }

            st.Phase = 3;
            return true;
        }

        // Phase 3: re-verify the bound PlayerReport person identity after reads and build reply.
        job.Budget--;
        var (_, afterIdentity) = FindBoundPlayerReportPerson();
        if (!string.Equals(afterIdentity, st.PersonIdentity, StringComparison.Ordinal))
        {
            throw new InvalidOperationException("PlayerReport person binding changed during work permit read");
        }

        var missing = new List<string>();
        foreach (var (_, key) in WorkPermitFieldSpecs)
        {
            if (!st.Fields.ContainsKey(key))
            {
                missing.Add(key);
            }
        }

        job.Reply = new Dictionary<string, object>
        {
            ["scope"] = "native_player_report_work_permit",
            ["person_identity"] = st.PersonIdentity,
            ["person_name"] = st.PersonName,
            ["fields"] = st.Fields,
            ["supported_properties"] = st.SupportedProperties,
            ["missing_properties"] = missing,
            ["properties_truncated"] = st.PropertiesTruncated,
            ["verified"] = st.Fields.Count > 0,
        };
        job.Step = Step.Cleanup;
        return true;
    }

    private static void ConsumeWorkPermitChannel(WorkPermitState st, WorkPermitQueueItem item, TypedValue value)
    {
        if (item.IsIdentity)
        {
            if (string.IsNullOrEmpty(st.PersonName))
            {
                var cleanName = ExtractIdentityName(value);
                if (!string.IsNullOrEmpty(cleanName))
                {
                    st.PersonName = cleanName;
                }
            }
            return;
        }

        if (!item.FromNested)
        {
            var nested = TryExtractWorkPermitRef(value);
            if (nested != null)
            {
                if (st.NestedRefs.Count < WorkPermitMaxNestedRefs && !st.NestedSeen.Contains(nested.Pointer))
                {
                    TypedValue retained = null;
                    try { retained = TypedValue.CreateCopyFrom(value); } catch { retained = null; }
                    if (retained != null)
                    {
                        st.NestedSeen.Add(nested.Pointer);
                        st.RetainedValues.Add(retained);
                        st.NestedRefs.Add(nested);
                    }
                }
                return;
            }
        }

        if (!item.FromNested && item.PropName == "WorkPermitSpeakTo")
        {
            st.Fields["speak_to_available"] = value != null && !value.IsNull && Raw(value) != null;
            return;
        }

        if (item.IsNestedProbe || string.IsNullOrEmpty(item.CanonicalKey) || st.Fields.ContainsKey(item.CanonicalKey))
        {
            return;
        }

        var converted = ConvertWorkPermitValue(value);
        if (converted != null)
        {
            st.Fields[item.CanonicalKey] = converted;
        }
    }

    private static Il2CppSystem.Object TryExtractWorkPermitRef(TypedValue value)
    {
        try
        {
            var raw = Raw(value);
            if (raw == null) return null;
            var typeName = TypeName(raw);
            if (string.Equals(typeName, "FM.UI.WorkPermitReference", StringComparison.Ordinal))
            {
                return raw;
            }
            var declared = value.DataType?.FullName;
            if (string.Equals(declared, "FM.UI.WorkPermitReference", StringComparison.Ordinal)
                && raw.TryCast<FM.UI.WorkPermitReference>() is { } wp)
            {
                return wp.TryCast<Il2CppSystem.Object>();
            }
        }
        catch { }
        return null;
    }

    private static bool IsReferenceTypeName(string typeName)
    {
        if (string.IsNullOrEmpty(typeName)) return false;
        return typeName == "SI.Core.Record"
            || typeName.StartsWith("SI.Bindable.", StringComparison.Ordinal)
            || typeName.StartsWith("FM.UI.", StringComparison.Ordinal)
            || typeName.StartsWith("SI.Interop.", StringComparison.Ordinal);
    }

    private static bool LooksLikeTypeName(string text)
    {
        if (string.IsNullOrWhiteSpace(text)) return false;
        var trimmed = text.Trim();
        foreach (var ch in trimmed)
        {
            if (char.IsWhiteSpace(ch)) return false;
        }
        return trimmed.StartsWith("SI.", StringComparison.Ordinal)
            || trimmed.StartsWith("FM.", StringComparison.Ordinal)
            || trimmed.StartsWith("System.", StringComparison.Ordinal)
            || trimmed.StartsWith("Il2Cpp", StringComparison.Ordinal)
            || trimmed.StartsWith("UnityEngine.", StringComparison.Ordinal);
    }

    private static bool IsReferenceObject(Il2CppSystem.Object raw)
    {
        if (raw == null) return false;
        try
        {
            if (raw.TryCast<InteropReference>() != null
                || raw.TryCast<IDataReference>() != null
                || raw.TryCast<SI.Bindable.DynamicReference>() != null)
            {
                return true;
            }
        }
        catch { }
        return false;
    }

    private static string StripRichTextTags(string text)
    {
        if (string.IsNullOrEmpty(text)) return string.Empty;
        var sb = new StringBuilder(text.Length);
        var inTag = false;
        foreach (var c in text)
        {
            if (c == '<')
            {
                inTag = true;
            }
            else if (c == '>' && inTag)
            {
                inTag = false;
            }
            else if (!inTag)
            {
                sb.Append(c);
            }
        }
        return sb.ToString().Trim();
    }

    private static bool WorkPermitHasLetter(string text)
    {
        if (string.IsNullOrEmpty(text)) return false;
        foreach (var c in text)
        {
            if (char.IsLetter(c)) return true;
        }
        return false;
    }

    private static string ExtractIdentityName(TypedValue value)
    {
        if (value == null || value.IsNull) return null;

        var declared = value.DataType?.FullName ?? string.Empty;
        Il2CppSystem.Object raw = null;
        try { raw = Raw(value); } catch { raw = null; }
        var runtimeType = raw != null ? TypeName(raw) : string.Empty;

        if (IsReferenceTypeName(declared) || IsReferenceTypeName(runtimeType) || IsReferenceObject(raw))
        {
            return null;
        }
        if (RecordOf(value) != null)
        {
            return null;
        }

        var cleaned = StripRichTextTags(CleanString(value));
        if (string.IsNullOrEmpty(cleaned) || LooksLikeTypeName(cleaned) || !WorkPermitHasLetter(cleaned))
        {
            return null;
        }
        return Clip(cleaned);
    }

    private static object ConvertWorkPermitValue(TypedValue value)
    {
        if (value == null || value.IsNull) return null;

        try
        {
            var raw = Raw(value);
            var list = raw?.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
            if (list != null)
            {
                var items = new List<object>();
                var cap = Math.Min(list.Count, WorkPermitMaxListItems);
                for (var i = 0; i < cap; i++)
                {
                    var converted = ConvertWorkPermitScalar(list[i]);
                    if (converted != null) items.Add(converted);
                }
                return items.Count > 0 ? items : null;
            }
        }
        catch { }

        return ConvertWorkPermitScalar(value);
    }

    private static object ConvertWorkPermitScalar(TypedValue value)
    {
        if (value == null || value.IsNull) return null;

        var declared = value.DataType?.FullName ?? string.Empty;
        Il2CppSystem.Object raw = null;
        try { raw = Raw(value); } catch { raw = null; }
        var runtimeType = raw != null ? TypeName(raw) : string.Empty;
        var effectiveType = !string.IsNullOrEmpty(runtimeType) && runtimeType != "?" ? runtimeType : declared;

        if (effectiveType == "System.Boolean")
        {
            if (raw != null)
            {
                try { return raw.Unbox<bool>(); } catch { }
            }
            var parsedBool = ParseBool(value);
            return parsedBool.HasValue ? (object)parsedBool.Value : null;
        }

        if (effectiveType == "System.Int32" || effectiveType == "System.Int64"
            || effectiveType == "System.UInt32" || effectiveType == "System.UInt64"
            || effectiveType == "System.Int16" || effectiveType == "System.UInt16"
            || effectiveType == "System.Byte" || effectiveType == "System.SByte")
        {
            try
            {
                var text = value.AsString()?.Trim();
                if (long.TryParse(text, NumberStyles.Integer, CultureInfo.InvariantCulture, out var parsed))
                {
                    return parsed >= int.MinValue && parsed <= int.MaxValue ? (object)(int)parsed : parsed;
                }
            }
            catch { }
        }

        if (effectiveType == "System.Single" || effectiveType == "System.Double" || effectiveType == "System.Decimal")
        {
            try
            {
                var text = value.AsString()?.Trim();
                if (double.TryParse(text, NumberStyles.Float, CultureInfo.InvariantCulture, out var parsed)
                    && double.IsFinite(parsed))
                {
                    return parsed;
                }
            }
            catch { }
        }

        if (declared == "SI.Core.DynamicNumber")
        {
            var cleaned = CleanString(value)?.Trim();
            if (string.IsNullOrEmpty(cleaned) || LooksLikeTypeName(cleaned)) return null;
            if (long.TryParse(cleaned, NumberStyles.Integer, CultureInfo.InvariantCulture, out var n))
                return n >= int.MinValue && n <= int.MaxValue ? (object)(int)n : n;
            if (double.TryParse(cleaned, NumberStyles.Float, CultureInfo.InvariantCulture, out var d)
                && double.IsFinite(d))
                return d;
            return ClipWorkPermitText(cleaned);
        }

        if (declared == "FM.GamePlugin.GameDate" || effectiveType == "System.String")
        {
            var text = CleanString(value)?.Trim();
            if (string.IsNullOrEmpty(text) || LooksLikeTypeName(text)) return null;
            return ClipWorkPermitText(text);
        }

        var rec = RecordOf(value);
        if (rec != null)
        {
            foreach (var key in new[] { "DisplayValue", "Text", "Value", "Name", "Title", "Description" })
            {
                var text = (RecordText(rec, key) ?? RecordScalar(rec, key))?.Trim();
                if (!string.IsNullOrEmpty(text) && !LooksLikeTypeName(text))
                    return ClipWorkPermitText(text);
            }
            return null;
        }

        // Reject all non-scalar reference objects (e.g. SI.Bindable.DynamicReference, FM.UI.*)
        // so class names from Object.ToString() never leak into fields.
        if (IsReferenceTypeName(declared) || IsReferenceTypeName(runtimeType) || IsReferenceObject(raw))
        {
            return null;
        }

        var fallback = CleanString(value)?.Trim();
        if (string.IsNullOrEmpty(fallback)
            || string.Equals(fallback, effectiveType, StringComparison.Ordinal)
            || LooksLikeTypeName(fallback))
        {
            return null;
        }
        if (bool.TryParse(fallback, out var fbBool))
            return fbBool;
        if (long.TryParse(fallback, NumberStyles.Integer, CultureInfo.InvariantCulture, out var fbInt))
            return fbInt >= int.MinValue && fbInt <= int.MaxValue ? (object)(int)fbInt : fbInt;
        return ClipWorkPermitText(fallback);
    }

    private static string ClipWorkPermitText(string text)
    {
        if (text == null || text.Length <= WorkPermitMaxTextChars)
            return text;
        return text.Substring(0, WorkPermitMaxTextChars) + "…";
    }
}
