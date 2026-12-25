using System;
using System.Collections.Generic;
using System.Text.Json.Nodes;
using FM.GamePlugin;
using SI.Bindable;
using SI.Core;
using SI.Interop;

namespace FmAgent;

/// <summary>
/// The bridge primitive <c>send_event</c> (ADR 0011): dispatch one game event with a target the
/// screen has bound and a value built from generic JSON. It knows no event, key or action by
/// meaning; the caller (Rust, in <c>fm-mcp</c>) decides all of them.
///
/// <code>{"op":"send_event","event_id":826434931,"target":{"bound":"FM.UI.TeamTacticReference"},"value":…}</code>
///
/// <c>target.bound</c> names a reference type; the target is the one value of that type in the
/// bindings tree whose id pairs are set (<c>m_idHash</c> ≠ 0). <c>target.path</c> instead names
/// binding nodes to resolve one unique reference (see <c>binding_value</c>). None, or more than
/// one distinct one, is a refusal: the primitive never guesses which the screen uses.
///
/// <c>value</c> is built recursively, inside this call, so no game object outlives it:
/// <list type="bullet">
/// <item><c>null</c>: the empty reference value.</item>
/// <item><c>{"int": n}</c>: a number.</item>
/// <item><c>{"string": "…"}</c>: a string.</item>
/// <item><c>{"record": {"&lt;key&gt;": value, …}}</c>: a <c>DynamicReference</c> over a
/// <c>Record</c>, keys as decimal <c>uint</c> (FourCC codes are the caller's business).</item>
/// <item><c>{"person": "id:value,…"}</c>: an <c>FM.UI.PersonReference</c> from its persistent
/// identity, checked to report the same identity back.</item>
/// <item><c>{"node": ["Human", …]}</c>: the unique bound value at that binding node path.</item>
/// </list>
/// The reply is the dispatch; the caller reads the effect back.
/// </summary>
internal static class SendEvent
{
    private const int MaxDepth = 8;

    public static object Run(string raw)
    {
        if (JsonNode.Parse(raw) is not JsonObject request)
        {
            throw new FormatException("send_event takes a JSON object");
        }
        var eventId = request["event_id"]?.GetValue<uint>()
            ?? throw new ArgumentException("send_event needs event_id, a uint");
        var targetObject = request["target"] as JsonObject;
        var targetType = targetObject?["bound"]?.GetValue<string>();
        var targetPath = targetObject?["path"] is JsonNode pathNode
            ? BindingValue.ParsePath(pathNode)
            : null;
        if ((string.IsNullOrWhiteSpace(targetType)) == (targetPath == null))
        {
            throw new ArgumentException("send_event needs target.bound (a reference type name) or target.path (binding node names)");
        }
        InteropReference target;
        int candidates;
        string targetLabel;
        if (targetPath != null)
        {
            var resolved = BindingValue.Resolve(targetPath, requireReference: true);
            target = Inbox.Raw(resolved.Value)?.TryCast<InteropReference>();
            candidates = resolved.Candidates;
            targetLabel = string.Join(".", targetPath);
            if (candidates > 1)
            {
                if (request["report_ambiguity"]?.GetValue<bool>() == true)
                {
                    return new Dictionary<string, object>
                    {
                        ["dispatched"] = false,
                        ["reason"] = "ambiguous_bound_target",
                        ["event_id"] = eventId,
                        ["target"] = new { type = targetLabel, candidates },
                    };
                }
                throw new InvalidOperationException(
                    "the bindings tree holds " + candidates + " different values for path " + targetLabel + "; refusing to guess which the screen uses");
            }
            if (candidates == 0)
                throw new InvalidOperationException("no bound value matched path " + targetLabel);
            if (target == null)
                throw new InvalidOperationException("the bound value at " + targetLabel + " is not a reference");
        }
        else
        {
            targetLabel = targetType;
            (target, candidates) = BindingValue.ResolveType(targetType);
            if (candidates > 1)
            {
                // Only negotiated callers can receive an undispatched result. Older clients (and
                // all non-opt-in operations) still get the original refusal, never false success.
                if (request["report_ambiguity"]?.GetValue<bool>() == true)
                {
                    return new Dictionary<string, object>
                    {
                        ["dispatched"] = false,
                        ["reason"] = "ambiguous_bound_target",
                        ["event_id"] = eventId,
                        ["target"] = new { type = targetType, candidates },
                    };
                }
                throw new InvalidOperationException(
                    "the bindings tree holds " + candidates + " different bound " + targetType + " values; refusing to guess which the screen uses");
            }
            if (target == null)
            {
                throw new InvalidOperationException(
                    "no bound " + targetType + " with id pairs was found in the bindings tree; open the screen that binds it");
            }
        }
        var value = Build(request["value"], 0);
        var interop = GameSubsystems.Get<GameInteropSubsystem>()
            ?? throw new InvalidOperationException("the game interoperability subsystem is unavailable");
        try
        {
            interop.SendEvent(eventId, target, value);
        }
        catch (Exception error)
        {
            throw new InvalidOperationException("the dispatch of event " + eventId + " failed: " + Plugin.Describe(error));
        }
        return new Dictionary<string, object>
        {
            ["dispatched"] = true,
            ["event_id"] = eventId,
            ["target"] = new Dictionary<string, object>
            {
                ["type"] = targetLabel,
                ["id_hash"] = targetPath == null ? (object)target.m_idHash : null,
                ["candidates"] = candidates,
            },
        };
    }

    private static TypedValue Build(JsonNode spec, int depth)
    {
        if (depth > MaxDepth)
        {
            throw new ArgumentException("send_event value nests deeper than " + MaxDepth);
        }
        if (spec == null)
        {
            return TypedValue.GetReferenceTypedValue();
        }
        if (spec is not JsonObject node || node.Count != 1)
        {
            throw new ArgumentException("a send_event value is null or an object with one of int, string, record, person, node: " + spec.ToJsonString());
        }
        if (node["int"] is { } number)
        {
            return TypedValue.Create(number.GetValue<int>());
        }
        if (node["string"] is { } text)
        {
            return TypedValue.Create(text.GetValue<string>());
        }
        if (node["node"] is { } pathNode)
        {
            var path = BindingValue.ParsePath(pathNode);
            var resolved = BindingValue.Resolve(path, requireReference: false);
            if (resolved.Candidates > 1)
                throw new InvalidOperationException(
                    "the bindings tree holds " + resolved.Candidates + " different values for path " + string.Join(".", path));
            if (resolved.Value == null)
                throw new InvalidOperationException("no bound value matched path " + string.Join(".", path));
            return resolved.Value;
        }
        if (node["record"] is JsonObject entries)
        {
            var record = new Record();
            foreach (var (key, entry) in entries)
            {
                if (!uint.TryParse(key, out var id))
                {
                    throw new ArgumentException("a record key is a decimal uint, not '" + key + "'");
                }
                record[id] = Build(entry, depth + 1);
            }
            return Inbox.MakeObjectTypedValue(new DynamicReference(record));
        }
        if (node["person"] is { } person)
        {
            return Inbox.MakeObjectTypedValue(Person(person.GetValue<string>()));
        }
        throw new ArgumentException("a send_event value is null or an object with one of int, string, record, person, node: " + spec.ToJsonString());
    }

    private static FM.UI.PersonReference Person(string identity)
    {
        var pairs = new Il2CppSystem.Collections.Generic.List<InteropReference.Pair>();
        foreach (var part in (identity ?? "").Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            var colon = part.IndexOf(':');
            if (colon <= 0 || !uint.TryParse(part[..colon], out var id) || !int.TryParse(part[(colon + 1)..], out var value))
            {
                throw new ArgumentException("person identity '" + identity + "' is not id:value pairs");
            }
            pairs.Add(new InteropReference.Pair(id, value));
        }
        if (pairs.Count == 0)
        {
            throw new ArgumentException("person identity is empty");
        }
        var reference = new FM.UI.PersonReference(pairs);
        var reported = reference.GetPersistentIdentity();
        if (reported != identity.Replace(" ", ""))
        {
            throw new InvalidOperationException("the person reference built from '" + identity + "' reports identity '" + reported + "'");
        }
        return reference;
    }
}
