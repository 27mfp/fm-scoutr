using System;
using System.Text.Json.Nodes;

namespace FmAgent;

/// <summary>
/// Pure option parsing, clamping and filter matching for the read-only discovery bridge ops
/// (<c>dump_ui</c>, <c>list_subtabs</c>, <c>bound_reference_fields</c>). Dependency-free so it
/// can be unit-tested outside Unity/IL2CPP.
/// </summary>
internal static class DiscoveryOptions
{
    internal sealed class DumpUi
    {
        public const int DefaultMaxDepth = 16;
        public const int MinMaxDepth = 1;
        public const int MaxMaxDepth = 32;

        public const int DefaultMaxNodes = 2500;
        public const int MinMaxNodes = 100;
        public const int MaxMaxNodes = 10000;

        public string Under { get; init; }
        public int MaxDepth { get; init; } = DefaultMaxDepth;
        public int MaxNodes { get; init; } = DefaultMaxNodes;

        public static DumpUi Parse(string raw)
        {
            if (string.IsNullOrWhiteSpace(raw))
            {
                return new DumpUi();
            }
            if (JsonNode.Parse(raw) is not JsonObject obj)
            {
                throw new ArgumentException("dump_ui needs a JSON object");
            }

            var under = TrimOrNull(ReadString(obj, "under"));
            var maxDepth = ClampInt(ReadInt(obj, "max_depth"), DefaultMaxDepth, MinMaxDepth, MaxMaxDepth);
            var maxNodes = ClampInt(ReadInt(obj, "max_nodes"), DefaultMaxNodes, MinMaxNodes, MaxMaxNodes);

            return new DumpUi
            {
                Under = under,
                MaxDepth = maxDepth,
                MaxNodes = maxNodes,
            };
        }

        /// <summary>
        /// True when <paramref name="value"/> has the <c>ui_find</c> element path shape
        /// (<c>docIndex</c>, <c>docIndex/child</c>, <c>docIndex/h0/2</c>).
        /// </summary>
        public static bool IsElementPath(string value)
        {
            if (string.IsNullOrWhiteSpace(value))
            {
                return false;
            }
            var parts = value.Trim().Split('/');
            if (parts.Length == 0 || !IsNonNegativeInt(parts[0]))
            {
                return false;
            }
            for (var i = 1; i < parts.Length; i++)
            {
                var seg = parts[i];
                if (seg.Length > 1 && seg[0] == 'h')
                {
                    if (!IsNonNegativeInt(seg.Substring(1))) return false;
                }
                else if (!IsNonNegativeInt(seg))
                {
                    return false;
                }
            }
            return true;
        }
    }

    internal sealed class Subtabs
    {
        public const int DefaultLimit = 1000;
        public const int MinLimit = 1;
        public const int MaxLimit = 2000;

        public string Scope { get; init; } = "all";
        public string Filter { get; init; }
        public int Limit { get; init; } = DefaultLimit;

        public bool Includes(string section) =>
            Scope == "all" || string.Equals(Scope, section, StringComparison.Ordinal);

        public static Subtabs Parse(string raw)
        {
            if (string.IsNullOrWhiteSpace(raw))
            {
                return new Subtabs();
            }
            if (JsonNode.Parse(raw) is not JsonObject obj)
            {
                throw new ArgumentException("list_subtabs needs a JSON object");
            }

            var scope = (TrimOrNull(ReadString(obj, "scope")) ?? "all").ToLowerInvariant();
            if (scope is not ("all" or "current" or "main_tabs" or "entity_tabs" or "bookmarks" or "panels"))
            {
                throw new ArgumentException(
                    "list_subtabs scope must be one of: all, current, main_tabs, entity_tabs, bookmarks, panels");
            }
            var filter = TrimOrNull(ReadString(obj, "filter"));
            var limit = ClampInt(ReadInt(obj, "limit"), DefaultLimit, MinLimit, MaxLimit);

            return new Subtabs
            {
                Scope = scope,
                Filter = filter,
                Limit = limit,
            };
        }
    }

    internal sealed class BoundReferences
    {
        public const int DefaultLimit = 500;
        public const int MinLimit = 1;
        public const int MaxLimit = 2000;

        public string TypeFilter { get; init; }
        public string Under { get; init; }
        public int Limit { get; init; } = DefaultLimit;

        public static BoundReferences Parse(string raw)
        {
            if (string.IsNullOrWhiteSpace(raw))
            {
                return new BoundReferences();
            }
            if (JsonNode.Parse(raw) is not JsonObject obj)
            {
                throw new ArgumentException("bound_reference_fields needs a JSON object");
            }

            var typeFilter = TrimOrNull(ReadString(obj, "type"));
            var under = TrimOrNull(ReadString(obj, "under"));
            var limit = ClampInt(ReadInt(obj, "limit"), DefaultLimit, MinLimit, MaxLimit);

            return new BoundReferences
            {
                TypeFilter = typeFilter,
                Under = under,
                Limit = limit,
            };
        }

        public static bool MatchesType(string fullName, string typeFilter)
        {
            if (string.IsNullOrEmpty(fullName))
            {
                return false;
            }
            if (string.IsNullOrEmpty(typeFilter))
            {
                return true;
            }
            return fullName.IndexOf(typeFilter, StringComparison.OrdinalIgnoreCase) >= 0;
        }

        public static bool MatchesBindingPath(string path, string under)
        {
            if (string.IsNullOrEmpty(under))
            {
                return true;
            }
            if (string.IsNullOrEmpty(path))
            {
                return false;
            }
            return path.IndexOf(under, StringComparison.OrdinalIgnoreCase) >= 0;
        }
    }

    public static bool MatchesAny(string filter, params string[] candidates)
    {
        if (string.IsNullOrEmpty(filter))
        {
            return true;
        }
        if (candidates == null)
        {
            return false;
        }
        foreach (var candidate in candidates)
        {
            if (!string.IsNullOrEmpty(candidate) &&
                candidate.IndexOf(filter, StringComparison.OrdinalIgnoreCase) >= 0)
            {
                return true;
            }
        }
        return false;
    }

    private static string ReadString(JsonObject obj, string key)
    {
        if (obj[key] is not JsonValue value) return null;
        return value.TryGetValue<string>(out var text) ? text : null;
    }

    private static int? ReadInt(JsonObject obj, string key)
    {
        if (obj[key] is not JsonValue value) return null;
        if (value.TryGetValue<int>(out var n)) return n;
        if (value.TryGetValue<long>(out var l)) return (int)Math.Clamp(l, int.MinValue, int.MaxValue);
        return null;
    }

    private static int ClampInt(int? value, int fallback, int min, int max) =>
        Math.Clamp(value ?? fallback, min, max);

    private static string TrimOrNull(string value)
    {
        var trimmed = value?.Trim();
        return string.IsNullOrEmpty(trimmed) ? null : trimmed;
    }

    private static bool IsNonNegativeInt(string seg)
    {
        if (string.IsNullOrEmpty(seg)) return false;
        for (var i = 0; i < seg.Length; i++)
        {
            if (seg[i] < '0' || seg[i] > '9') return false;
        }
        return int.TryParse(seg, out var parsed) && parsed >= 0;
    }
}
