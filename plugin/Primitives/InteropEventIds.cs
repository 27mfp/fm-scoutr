using System;
using System.Collections.Generic;
using System.Reflection;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace FmAgent;

/// <summary>
/// The bridge's read-only <c>interop_event_ids</c> primitive: resolve requested
/// <c>FM.GamePlugin.InteropEventIDs</c> enum field names to their numeric ids. It carries no
/// football meaning; the caller decides which events to dispatch and their payloads.
/// </summary>
internal static class InteropEventIds
{
    private const int MaxNames = 64;

    public static object Run(string raw)
    {
        if (JsonNode.Parse(raw) is not JsonObject request)
            throw new FormatException("interop_event_ids takes a JSON object");
        var names = new List<string>();
        if (request["names"] is JsonArray array)
        {
            foreach (var item in array)
            {
                if (names.Count >= MaxNames) break;
                var name = item?.GetValue<string>()?.Trim();
                if (!string.IsNullOrEmpty(name)) names.Add(name);
            }
        }
        if (names.Count == 0)
            throw new ArgumentException("interop_event_ids needs names (up to 64 event names)");

        var known = new Dictionary<string, uint>(StringComparer.Ordinal);
        foreach (var field in typeof(FM.GamePlugin.InteropEventIDs).GetFields(
            BindingFlags.Public | BindingFlags.Static))
        {
            try
            {
                var value = field.GetValue(null);
                if (value != null) known[field.Name] = Convert.ToUInt32(value);
            }
            catch { }
        }

        var ids = new Dictionary<string, object>(StringComparer.Ordinal);
        foreach (var name in names)
            ids[name] = known.TryGetValue(name, out var id) ? (object)id : null;
        return new Dictionary<string, object> { ["ids"] = ids };
    }
}
