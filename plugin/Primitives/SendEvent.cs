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
/// bindings tree whose id pairs are set (<c>m_idHash</c> ≠ 0). None, or more than one distinct
/// one, is a refusal: the primitive never guesses which the screen uses.
///
/// <c>value</c> is built recursively, inside this call, so no game object outlives it:
/// <list type="bullet">
/// <item><c>null</c>: the empty reference value.</item>
/// <item><c>{"int": n}</c>: a number.</item>
/// <item><c>{"record": {"&lt;key&gt;": value, …}}</c>: a <c>DynamicReference</c> over a
/// <c>Record</c>, keys as decimal <c>uint</c> (FourCC codes are the caller's business).</item>
/// <item><c>{"person": "id:value,…"}</c>: an <c>FM.UI.PersonReference</c> from its persistent
/// identity, checked to report the same identity back.</item>
/// </list>
/// The reply is the dispatch; the caller reads the effect back.
/// </summary>
internal static class SendEvent
{
    private const int MaxNodes = 20000;
    private const int MaxDepth = 8;

    public static object Run(string raw)
    {
        if (JsonNode.Parse(raw) is not JsonObject request)
        {
            throw new FormatException("send_event takes a JSON object");
        }
        var eventId = request["event_id"]?.GetValue<uint>()
            ?? throw new ArgumentException("send_event needs event_id, a uint");
        var targetType = request["target"]?["bound"]?.GetValue<string>();
        if (string.IsNullOrWhiteSpace(targetType))
        {
            throw new ArgumentException("send_event needs target.bound, a reference type name such as FM.UI.TeamTacticReference");
        }
        var (target, candidates) = Bound(targetType);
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
                ["type"] = targetType,
                ["id_hash"] = target.m_idHash,
                ["candidates"] = candidates,
            },
        };
    }

    /// <summary>The single bound value of <paramref name="typeName"/> with id pairs, and how many
    /// distinct ones (by id hash) the tree held.</summary>
    private static (InteropReference Reference, int Candidates) Bound(string typeName)
    {
        var root = Inbox.BindingsInstance()?.RootNode
            ?? throw new InvalidOperationException("the bindings tree is unavailable");
        InteropReference found = null;
        var hashes = new HashSet<int>();
        var pending = new Stack<IReadOnlyNode>();
        if (root.FirstChild is { } first) pending.Push(first);
        for (var visited = 0; pending.Count > 0 && visited < MaxNodes; visited++)
        {
            var node = pending.Pop();
            if (node.NextSibling is { } sibling) pending.Push(sibling);
            if (node.FirstChild is { } child) pending.Push(child);
            try
            {
                var value = node.Value;
                if (value == null || value.IsNull) continue;
                var raw = Inbox.Raw(value);
                if (raw == null) continue;
                if (value.DataType?.FullName != typeName && raw.GetIl2CppType().FullName != typeName) continue;
                var reference = raw.TryCast<InteropReference>();
                if (reference == null || reference.m_idHash == 0) continue;
                hashes.Add(reference.m_idHash);
                found ??= reference;
            }
            catch
            {
                // a node whose value will not unwrap is not the target
            }
        }
        if (pending.Count != 0)
        {
            throw new InvalidOperationException("the bindings scan is incomplete; refusing to choose a target");
        }
        return (hashes.Count == 1 ? found : null, hashes.Count);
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
            throw new ArgumentException("a send_event value is null or an object with one of int, record, person: " + spec.ToJsonString());
        }
        if (node["int"] is { } number)
        {
            return TypedValue.Create(number.GetValue<int>());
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
        throw new ArgumentException("a send_event value is null or an object with one of int, record, person: " + spec.ToJsonString());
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
