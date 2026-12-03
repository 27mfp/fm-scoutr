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
    // -------------------------------------------------------------- records

    /// <summary>
    /// A response row is a plain <c>SI.Core.Record</c> keyed by property id. Scalars and
    /// dates are not records (same guard as the upstream <c>Record(TypedValue)</c>).
    /// </summary>
    private static SI.Core.Record RecordOf(TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            var type = value.DataType?.FullName ?? string.Empty;
            if (type == "SI.Core.DynamicNumber" || type == "FM.GamePlugin.GameDate" ||
                type.StartsWith("System.", StringComparison.Ordinal))
            {
                return null;
            }
            return value.Get()?.TryCast<SI.Core.Record>();
        }
        catch
        {
            return null;
        }
    }

    /// <summary>Name -> id, or null when this build does not register the name.</summary>
    private static uint? TryPropertyId(string name)
    {
        try
        {
            return PropertyId(name);
        }
        catch
        {
            return null;
        }
    }

    private static TypedValue RecordValue(SI.Core.Record record, uint id)
    {
        if (record == null)
        {
            return null;
        }
        try
        {
            return record.TryGetValue(id, out var value) ? value : null;
        }
        catch
        {
            return null;
        }
    }

    /// <summary>Raw text of a named record field; null when the name or value is absent.</summary>
    internal static string RecordScalar(SI.Core.Record record, string name)
    {
        var id = TryPropertyId(name);
        if (!id.HasValue)
        {
            return null;
        }
        var value = RecordValue(record, id.Value);
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            return value.AsString();
        }
        catch
        {
            return null;
        }
    }

    /// <summary>Display text of a named record field; every label passes StructuredText.</summary>
    private static string RecordText(SI.Core.Record record, string name)
    {
        var raw = RecordScalar(record, name);
        return raw == null ? null : StructuredText.Unpack(raw);
    }

    private static int? RecordInt(SI.Core.Record record, string name)
    {
        var id = TryPropertyId(name);
        return id.HasValue ? RecordInt(record, id.Value) : null;
    }

    private static int? RecordInt(SI.Core.Record record, uint id)
    {
        var value = RecordValue(record, id);
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            return int.TryParse(value.AsString(), NumberStyles.Integer, CultureInfo.InvariantCulture,
                out var parsed) ? parsed : (int?)null;
        }
        catch
        {
            return null;
        }
    }

    /// <summary>An absent or malformed flag is false, never an error.</summary>
    private static bool RecordFlag(SI.Core.Record record, string name)
    {
        var text = RecordScalar(record, name);
        return text != null && bool.TryParse(text, out var flag) && flag;
    }

    /// <summary>Whether a named record field exists and holds a non-null value.</summary>
    private static bool HasRecordField(SI.Core.Record record, string name)
    {
        var id = TryPropertyId(name);
        if (!id.HasValue)
        {
            return false;
        }
        var value = RecordValue(record, id.Value);
        return value != null && !value.IsNull;
    }

    // -------------------------------------------------------------- scalars

    private static string CleanString(TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        string raw;
        try { raw = value.AsString(); } catch { return null; }
        return raw == null ? null : StructuredText.Unpack(raw);
    }

    private static bool? ParseBool(TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            return bool.TryParse(value.AsString(), out var parsed) ? parsed : (bool?)null;
        }
        catch
        {
            return null;
        }
    }

    private static int? ParseInt(TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            if (!long.TryParse(value.AsString(), NumberStyles.Integer, CultureInfo.InvariantCulture, out var parsed))
            {
                return null;
            }
            if (parsed < int.MinValue || parsed > int.MaxValue)
            {
                return null;
            }
            return (int)parsed;
        }
        catch
        {
            return null;
        }
    }

    private static string IdentityOf(TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            var reference = Raw(value)?.TryCast<InteropReference>();
            return reference?.GetPersistentIdentity();
        }
        catch
        {
            return null;
        }
    }

    private static bool? AttachmentPresence(TypedValue value)
    {
        if (value == null)
        {
            return null;
        }
        if (value.IsNull)
        {
            return false;
        }
        try
        {
            var raw = Raw(value);
            var list = raw?.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
            if (list != null)
            {
                return list.Count > 0;
            }
            var record = raw?.TryCast<SI.Core.Record>();
            if (record != null)
            {
                return record.Count > 0;
            }
        }
        catch { }
        return true;
    }

    private static int CountOf(TypedValue value)
    {
        var raw = Raw(value);
        if (raw == null)
        {
            throw new InvalidOperationException("the complete inbox is not a container");
        }
        var list = raw.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
        if (list != null)
        {
            return list.Count;
        }
        var record = raw.TryCast<SI.Core.Record>();
        if (record != null)
        {
            return record.Count;
        }
        throw new InvalidOperationException("the complete inbox has unexpected type " + TypeName(raw));
    }

    private static TypedValue ResolveRow(TypedValue value, int index)
    {
        var raw = Raw(value);
        if (raw == null)
        {
            throw new InvalidOperationException("the complete inbox is empty");
        }
        var record = raw.TryCast<SI.Core.Record>();
        if (record != null && record.TryGetValue((uint)index, out var item))
        {
            return item;
        }
        var list = raw.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
        if (list != null && index >= 0 && index < list.Count)
        {
            return list[index];
        }
        throw new InvalidOperationException("inbox row " + index + " is not present");
    }

    /// <summary>
    /// Walks into a value along a '/'-separated path, as the upstream <c>ResolveValue</c> does:
    /// each part is a record property id (0x hex or decimal) or a list index. A part that does
    /// not fit the value's shape is an error, never a guess.
    /// </summary>
    private static TypedValue ResolveValue(TypedValue value, string path)
    {
        foreach (var part in (path ?? string.Empty).Split('/', StringSplitOptions.RemoveEmptyEntries))
        {
            var raw = Raw(value);
            var record = raw?.TryCast<SI.Core.Record>();
            if (record != null)
            {
                var key = ParseId(part);
                if (!record.TryGetValue(key, out value))
                {
                    throw new ArgumentException("Record property not found: " + part);
                }
                continue;
            }
            var list = raw?.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
            if (list != null && int.TryParse(part, NumberStyles.Integer, CultureInfo.InvariantCulture, out var index) &&
                index >= 0 && index < list.Count)
            {
                value = list[index];
                continue;
            }
            throw new ArgumentException("Path is not a record property or list index: " + part);
        }
        return value;
    }

    /// <summary>The same walk from an opened channel: a channel awaiting the game has no value.</summary>
    private static TypedValue ResolveValue(Channel channel, string path)
    {
        if (channel == null || !channel.Ready)
        {
            throw new InvalidOperationException("the channel is awaiting a native response");
        }
        var value = channel.Value;
        if (value == null)
        {
            throw new InvalidOperationException("the channel is awaiting a native response");
        }
        return ResolveValue(value, path);
    }

    /// <summary>A record path part: 0x-prefixed hex or decimal, invariant culture.</summary>
    private static uint ParseId(string text)
    {
        text ??= string.Empty;
        return text.StartsWith("0x", StringComparison.OrdinalIgnoreCase)
            ? uint.Parse(text.Substring(2), NumberStyles.HexNumber, CultureInfo.InvariantCulture)
            : uint.Parse(text, CultureInfo.InvariantCulture);
    }

    // ----------------------------------------------------------- value text

    private static string DescribeValue(TypedValue value, int depth = 2)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            var type = value.DataType?.FullName ?? "unknown";
            if (IsScalar(type))
            {
                return Clip(value.AsString());
            }
            var raw = Raw(value);
            if (raw == null)
            {
                return Clip(value.AsString());
            }
            var reference = raw.TryCast<InteropReference>();
            if (reference != null)
            {
                var identity = null as string;
                try { identity = reference.GetPersistentIdentity(); } catch { }
                return Clip(TypeName(reference) + (identity == null ? "" : "@" + identity));
            }
            if (depth <= 0)
            {
                return Clip("<" + type + ">");
            }
            var record = raw.TryCast<SI.Core.Record>();
            if (record != null)
            {
                var text = new StringBuilder("{");
                var keys = record.Keys.GetEnumerator();
                var count = 0;
                while (keys.MoveNext() && count < 16)
                {
                    var key = keys.Current;
                    if (count > 0) text.Append(',');
                    text.Append("0x").Append(key.ToString("x8")).Append('=').Append(DescribeValue(record[key], depth - 1));
                    count++;
                }
                if (record.Count > count) text.Append(",...");
                text.Append('}');
                return Clip(text.ToString());
            }
            var list = raw.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
            if (list != null)
            {
                var text = new StringBuilder("[");
                for (var i = 0; i < list.Count && i < 16; i++)
                {
                    if (i > 0) text.Append(',');
                    text.Append(DescribeValue(list[i], depth - 1));
                }
                if (list.Count > 16) text.Append(",...");
                text.Append(']');
                return Clip(text.ToString());
            }
            return Clip(value.AsString());
        }
        catch
        {
            return null;
        }
    }

    private static bool IsScalar(string type)
    {
        return type == "SI.Core.DynamicNumber" || type == "FM.GamePlugin.GameDate" ||
               type == "System.String" || type == "System.Boolean" ||
               type.StartsWith("System.Int", StringComparison.Ordinal) ||
               type.StartsWith("System.UInt", StringComparison.Ordinal) ||
               type == "System.Single" || type == "System.Double" ||
               type == "System.Byte" || type == "System.SByte" || type == "System.Char";
    }

    private static string Clip(string text)
    {
        if (text == null || text.Length <= MaxTextChars)
        {
            return text;
        }
        return text.Substring(0, MaxTextChars) + "…";
    }

    private static string TypeName(Il2CppSystem.Object value)
    {
        try { return value.GetIl2CppType().FullName; } catch { return "?"; }
    }
}
