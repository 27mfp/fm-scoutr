using System;
using System.Collections.Generic;
using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using Il2CppInterop.Runtime.InteropTypes;
using SI.Bindable;
using SI.Core;
using UnityEngine.UIElements;

namespace FmAgent;

/// <summary>Local, read-only calibration probe for a single visible PlayerReport subject.
/// No new value binding, global record search, game event, image file or manifest write.</summary>
internal static class NewGenEvidence
{
    private static readonly string[] HeaderNames =
        { "ReportHeader", "OverviewTitleBar", "PlayerReportHeader", "PlayerHeader" };
    private const int MaxProperties = 64;
    private const int MaxPathDepth = 48;
    private const int MaxTreeNodes = 40000;
    private static readonly byte[] SessionIdentitySalt = RandomNumberGenerator.GetBytes(32);

    public static object Run(string raw)
    {
        if (!Parse(raw, out var path, out var expected)) return Reply("invalid_request");
        try
        {
            var panels = GameState.OpenPanels();
            if (!panels.Contains("PlayerReport") || panels.Contains("GenericModalDialog"))
                return Reply("player_report_not_active");
            string reportPath = null;
            IntPtr report = IntPtr.Zero;
            var reports = 0;
            var scan = UiControl.VisitMatches(null, "PlayerReport", null, null, 8, (element, found) =>
            {
                if (!UiControl.Shown(element)) return;
                reports++;
                reportPath = found;
                report = element.Pointer;
            });
            if (!scan.Complete || reports != 1) return Reply("player_report_not_unique");

            VisualElement target;
            try { target = UiControl.Resolve(path); }
            catch (ArgumentException) { return Reply("target_not_visible"); }
            if (!UiControl.Shown(target) || !IsTarget(target.name)) return Reply("target_not_visible");

            var controls = new List<VisualElement>();
            var ancestors = new HashSet<IntPtr>();
            var headerPointers = new HashSet<IntPtr>();
            var owned = false;
            var lastHeader = -1;
            for (var el = target; el != null && controls.Count < MaxPathDepth; el = el.hierarchy.parent)
            {
                if (el.Pointer == report) { owned = true; break; }
                if (!ancestors.Add(el.Pointer) || el.name is "GenericModalDialog" or "ClubLink" or "NationLink"
                    or "ListViewFrame" or "StreamedTable" or "column-headers")
                    return Reply("target_not_report_header");
                if (Array.IndexOf(HeaderNames, el.name) >= 0)
                {
                    lastHeader = controls.Count;
                    headerPointers.Add(el.Pointer);
                }
                controls.Add(el);
            }
            if (!owned || lastHeader < 0) return Reply("target_not_report_header");
            var hit = target.panel?.Pick(target.worldBound.center);
            var unobscured = false;
            for (var n = 0; hit != null && n < MaxPathDepth; n++, hit = hit.hierarchy.parent)
            {
                if (!headerPointers.Contains(hit.Pointer)) continue;
                unobscured = true;
                break;
            }
            if (!unobscured) return Reply("target_not_visible");
            var otherHeader = false;
            foreach (var header in HeaderNames)
            {
                // Refuse a separately rendered/reused profile header rather than guess which
                // owns the report's controls. Never read a sibling header's properties.
                var headers = UiControl.VisitMatches(null, header, null, reportPath, 8, (el, _) =>
                {
                    if (UiControl.Shown(el) && !headerPointers.Contains(el.Pointer)) otherHeader = true;
                });
                if (!headers.Complete || otherHeader) return Reply("report_header_not_unique");
            }

            var people = new HashSet<string>(StringComparer.Ordinal);
            var scopes = new List<SubjectFields>();
            var visited = new HashSet<IntPtr>();
            for (var index = 0; index <= lastHeader; index++)
            {
                if (controls[index].TryCast<BindingRoot>() is not { } root
                    || !visited.Add(root.Pointer) || root.m_core?.ValueProperties is not { } properties)
                    continue;
                var direct = new SubjectFields();
                var iterator = properties.GetEnumerator();
                for (var i = 0; iterator.MoveNext(); i++)
                {
                    if (i == MaxProperties) return Reply("binding_budget_exceeded");
                    var item = iterator.Current;
                    var value = item?.Value?.TypedValue;
                    if (value == null) continue;
                    if (!direct.Add(item.Name, value)) return Reply("person_binding_unavailable");
                    if (value.IsNull || value.DataType?.FullName != "SI.Core.Record"
                        || Inbox.Raw(value)?.TryCast<Record>() is not { } record) continue;

                    // A direct, explicitly bound record is an independent identity scope.
                    // Never attach a flag from an adjacent/unidentified record to this person.
                    var fields = new SubjectFields();
                    var keys = record.Keys.GetEnumerator();
                    for (var n = 0; keys.MoveNext(); n++)
                    {
                        if (n == MaxProperties) return Reply("binding_budget_exceeded");
                        var key = keys.Current;
                        if (!record.TryGetValue(key, out var cell) || cell == null) continue;
                        if (!fields.Add(Inbox.PropertyName(key), cell))
                            return Reply("person_binding_unavailable");
                    }
                    scopes.Add(fields);
                    people.UnionWith(fields.People);
                }
                scopes.Add(direct);
                people.UnionWith(direct.People);
            }
            if (people.Count == 0) return ReadReportPortraitRecord(expected);
            if (people.Count != 1) return Reply("person_binding_ambiguous");
            string person = null;
            foreach (var found in people) person = found;
            if (expected is null) return Reply("subject_only", person);
            if (!string.Equals(expected, person, StringComparison.Ordinal))
                return Reply("person_binding_mismatch");

            var id = new Observation();
            var newgen = new Observation();
            var female = new Observation();
            var portrait = new Observation();
            foreach (var scope in scopes)
            {
                if (scope.People.Count != 1 || !scope.People.Contains(person)) continue;
                ObserveFields(scope.Fields, id, newgen, female, portrait);
            }
            return Reply("subject_bound", person, id, newgen, female, portrait);
        }
        catch
        {
            // A game update or an IL2CPP exception is absence of proof, not a negative result.
            // No exception text, other identities or raw binding values cross this boundary.
            return Reply("binding_read_failed");
        }
    }

    /// <summary>FM27 build 27314995 binds the active PlayerReport header portrait via a unique
    /// PlayerReportHeaderRemapper*.newgen-portrait-source*.person-portrait*.personBind record
    /// under SI.Bindable.Bindings.RootNode carrying UniqueId, Regenerated and IsPersonFemale.
    /// Background PortalScreen portrait nodes are strictly excluded; zero or multiple matches
    /// fail closed.</summary>
    private static object ReadReportPortraitRecord(string expected)
    {
        var root = Inbox.BindingsInstance()?.RootNode;
        if (root?.FirstChild is not { } first) return Reply("person_binding_unavailable");

        Record matchedRecord = null;
        string matchedRoot = null;
        var pending = new Stack<(IReadOnlyNode Node, string RootSegment, bool InReportHeader, string GrandParent, string Parent)>();
        pending.Push((first, null, false, null, null));

        var visited = 0;
        for (; pending.Count > 0 && visited < MaxTreeNodes; visited++)
        {
            var (node, rootSegment, inReportHeader, grandParent, parent) = pending.Pop();
            if (node.NextSibling is { } sibling)
                pending.Push((sibling, rootSegment, inReportHeader, grandParent, parent));

            var name = node.Name;
            if (name != null
                && (name.StartsWith("FmAgent", StringComparison.Ordinal)
                    || name.StartsWith("PortalScreen", StringComparison.Ordinal)))
                continue;

            var nextRoot = !string.IsNullOrEmpty(rootSegment)
                ? rootSegment
                : (!string.IsNullOrEmpty(name) ? name : null);
            var nextInHeader = inReportHeader
                || (name != null && name.StartsWith("PlayerReportHeaderRemapper", StringComparison.Ordinal));
            var nextGrandParent = string.IsNullOrEmpty(name) ? grandParent : parent;
            var nextParent = string.IsNullOrEmpty(name) ? parent : name;

            if (node.FirstChild is { } child)
                pending.Push((child, nextRoot, nextInHeader, nextGrandParent, nextParent));

            if (!inReportHeader
                || !string.Equals(name, "personBind", StringComparison.Ordinal)
                || parent == null || !parent.StartsWith("person-portrait", StringComparison.Ordinal)
                || grandParent == null || !grandParent.StartsWith("newgen-portrait-source", StringComparison.Ordinal))
                continue;

            if (matchedRecord != null) return Reply("person_binding_ambiguous");
            var value = node.Value;
            if (value == null || value.IsNull || Inbox.Raw(value)?.TryCast<Record>() is not { } record)
                return Reply("person_binding_unavailable");

            matchedRecord = record;
            matchedRoot = rootSegment;
        }

        if (pending.Count > 0) return Reply("binding_budget_exceeded");
        if (matchedRecord == null || matchedRecord.Keys == null || !SafeIdentity(matchedRoot))
            return Reply("person_binding_unavailable");

        var fields = new List<(string Name, TypedValue Value)>();
        var hasUniqueId = false;
        var keys = matchedRecord.Keys.GetEnumerator();
        for (var n = 0; keys.MoveNext(); n++)
        {
            if (n == MaxProperties) return Reply("binding_budget_exceeded");
            var key = keys.Current;
            if (!matchedRecord.TryGetValue(key, out var cell) || cell == null) continue;
            var keyName = Inbox.PropertyName(key);
            if (string.Equals(keyName, "UniqueId", StringComparison.Ordinal)) hasUniqueId = true;
            if (IsCandidateField(keyName)) fields.Add((keyName, cell));
        }

        var id = new Observation();
        var newgen = new Observation();
        var female = new Observation();
        var portrait = new Observation();
        ObserveFields(fields, id, newgen, female, portrait);
        if (!hasUniqueId || id.ObservedValue is not uint uid) return Reply("person_binding_unavailable");

        var identity = PortraitIdentity(matchedRoot, uid);
        if (!SafeIdentity(identity)) return Reply("person_binding_unavailable");
        if (expected is null) return Reply("subject_only", identity);
        if (!string.Equals(expected, identity, StringComparison.Ordinal))
            return Reply("person_binding_mismatch");

        return Reply("subject_bound", identity, id, newgen, female, portrait);
    }

    private static string PortraitIdentity(string matchedRoot, uint uid)
    {
        var payload = Encoding.UTF8.GetBytes($"{matchedRoot}\0{uid}");
        var mac = HMACSHA256.HashData(SessionIdentitySalt, payload);
        return $"player_report_portrait:{Convert.ToHexString(mac, 0, 16).ToLowerInvariant()}";
    }

    private static bool IsCandidateField(string name) =>
        name is "UniqueId" or "PersonUniqueId" or "Person.UniqueId" or "objectID"
            or "IsNewgen" or "IsNewGen" or "Person.IsNewgen" or "Person.IsNewGen"
            or "Regenerated" or "Person.Regenerated"
            or "IsPersonFemale" or "Person.IsPersonFemale"
            or "PersonImageAddress" or "PortraitAddress";

    private static void ObserveFields(
        List<(string Name, TypedValue Value)> fields,
        Observation id, Observation newgen, Observation female, Observation portrait)
    {
        foreach (var field in fields)
        {
            switch (field.Name)
            {
                case "UniqueId":
                case "PersonUniqueId":
                case "Person.UniqueId":
                case "objectID":
                    id.Add(field.Name, field.Value, ReadId);
                    break;
                case "IsNewgen":
                case "IsNewGen":
                case "Person.IsNewgen":
                case "Person.IsNewGen":
                case "Regenerated":
                case "Person.Regenerated":
                    newgen.Add(field.Name, field.Value, ReadBool);
                    break;
                case "IsPersonFemale":
                case "Person.IsPersonFemale":
                    female.Add(field.Name, field.Value, ReadBool);
                    break;
                case "PersonImageAddress":
                case "PortraitAddress":
                    portrait.Add(field.Name, field.Value, ReadPortraitKind);
                    break;
            }
        }
    }

    private static bool IsTarget(string name) =>
        name is "PlayerName" or "PersonName" or "PlayerHeaderName" or "PersonImage"
        || Array.IndexOf(HeaderNames, name) >= 0;

    private static bool Parse(string raw, out string path, out string person)
    {
        path = null;
        person = null;
        try
        {
            using var request = JsonDocument.Parse(raw);
            if (request.RootElement.ValueKind != JsonValueKind.Object) return false;
            var keys = new HashSet<string>(StringComparer.Ordinal);
            foreach (var property in request.RootElement.EnumerateObject())
            {
                if (!keys.Add(property.Name)) return false;
                switch (property.Name)
                {
                    case "id":
                    case "op":
                        break;
                    case "path":
                        if (property.Value.ValueKind != JsonValueKind.String) return false;
                        path = property.Value.GetString();
                        break;
                    case "person":
                        if (property.Value.ValueKind != JsonValueKind.String) return false;
                        person = property.Value.GetString();
                        if (!SafeIdentity(person)) return false;
                        break;
                    default:
                        return false;
                }
            }
            if (string.IsNullOrEmpty(path) || path.Length > 240) return false;
            var segments = path.Split('/');
            if (segments.Length is < 2 or > MaxPathDepth) return false;
            for (var i = 0; i < segments.Length; i++)
            {
                var segment = segments[i];
                var start = i > 0 && segment.StartsWith("h", StringComparison.Ordinal) ? 1 : 0;
                if (segment.Length <= start || segment.Length - start > 5) return false;
                for (var j = start; j < segment.Length; j++)
                    if (segment[j] is < '0' or > '9') return false;
            }
            return true;
        }
        catch (JsonException) { return false; }
    }

    private static bool SafeIdentity(string text)
    {
        if (string.IsNullOrWhiteSpace(text) || text.Length > 160) return false;
        foreach (var c in text) if (char.IsControl(c)) return false;
        return true;
    }

    private sealed class SubjectFields
    {
        public readonly HashSet<string> People = new(StringComparer.Ordinal);
        public readonly List<(string Name, TypedValue Value)> Fields = new();

        public bool Add(string name, TypedValue value)
        {
            // A declared but unresolved person may be a different subject from the
            // parent header. Do not silently inherit its identity while binding.
            if (value.IsNull) return value.DataType?.FullName != "FM.UI.PersonReference";
            if (value.DataType?.FullName == "FM.UI.PersonReference")
            {
                if (Inbox.Raw(value)?.TryCast<FM.UI.PersonReference>() is not { } reference) return false;
                var identity = reference.GetPersistentIdentity();
                if (!SafeIdentity(identity)) return false;
                People.Add(identity);
            }
            else if (IsCandidateField(name))
            {
                Fields.Add((name, value));
            }
            return true;
        }
    }

    private sealed class Observation
    {
        private string _source;
        private object _value;
        private bool _wrongType;
        private bool _conflict;

        public object ObservedValue => !_conflict && !_wrongType ? _value : null;

        public void Add(string name, TypedValue cell, Func<TypedValue, object> read)
        {
            var value = read(cell);
            if (value == null) { _wrongType = true; return; }
            if (_value is not null && !Equals(_value, value)) { _conflict = true; return; }
            _value = value;
            _source ??= name;
        }

        public object Wire()
        {
            var status = _conflict ? "conflicting" : _wrongType ? "wrong_type_or_value"
                : _value == null ? "unavailable" : "observed";
            return new
            {
                status,
                value = status == "observed" ? _value : null,
                source = status == "observed" ? _source : null,
            };
        }
    }

    private static bool CompatibleDeclared(string declared, string runtimeType) =>
        declared == runtimeType
        || declared is null or "" or "System.Object" or "Il2CppSystem.Object";

    private static object ReadBool(TypedValue value)
    {
        if (value == null || value.IsNull) return null;
        var raw = Inbox.Raw(value);
        var runtimeType = raw?.GetIl2CppType().FullName;
        if (runtimeType != "System.Boolean" || !CompatibleDeclared(value.DataType?.FullName, runtimeType))
            return null;
        return (object)raw.Unbox<bool>();
    }

    private static object ReadId(TypedValue value)
    {
        if (value == null || value.IsNull) return null;
        var declared = value.DataType?.FullName;
        if (declared == "SI.Core.DynamicNumber")
        {
            var text = value.AsString();
            return !string.IsNullOrEmpty(text)
                && uint.TryParse(text, NumberStyles.None, CultureInfo.InvariantCulture, out var parsed)
                && parsed > 0
                ? (object)parsed
                : null;
        }
        var raw = Inbox.Raw(value);
        var runtimeType = raw?.GetIl2CppType().FullName;
        if (raw is null || runtimeType is null || !CompatibleDeclared(declared, runtimeType)) return null;
        ulong number = runtimeType switch
        {
            "System.UInt32" => raw.Unbox<uint>(),
            "System.UInt64" => raw.Unbox<ulong>(),
            "System.Int32" => (ulong)Math.Max(0, raw.Unbox<int>()),
            "System.Int64" => (ulong)Math.Max(0L, raw.Unbox<long>()),
            _ => 0,
        };
        return number is > 0 and <= uint.MaxValue ? (object)(uint)number : null;
    }

    private static object ReadPortraitKind(TypedValue value)
    {
        if (value.DataType?.FullName != "System.String") return null;
        var raw = Inbox.Raw(value);
        if (raw?.GetIl2CppType().FullName != "System.String") return null;
        var text = Il2CppInterop.Runtime.IL2CPP.Il2CppStringToManaged(raw.Pointer);
        if (string.IsNullOrEmpty(text) || text.Length > 160) return null;
        const string prefix = "newgen_";
        if (text.StartsWith(prefix, StringComparison.Ordinal)
            && uint.TryParse(text.Substring(prefix.Length), NumberStyles.None,
                CultureInfo.InvariantCulture, out var id) && id > 0)
            return "generated_texture";
        if (text.StartsWith("person_default", StringComparison.Ordinal)) return "default_silhouette";
        return "other";
    }

    private static object Reply(string status, string person = null,
        Observation id = null, Observation newgen = null, Observation female = null, Observation portrait = null)
    {
        return new
        {
            status,
            person,
            candidate_graphic_id = (id ?? new Observation()).Wire(),
            is_newgen_binding = (newgen ?? new Observation()).Wire(),
            is_person_female_binding = (female ?? new Observation()).Wire(),
            portrait_hint = (portrait ?? new Observation()).Wire(),
            calibrated = false,
            eligible_for_manifest = false,
        };
    }
}
