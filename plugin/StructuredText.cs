using System;
using System.Linq;
using System.Text;

namespace FmAgent;

/// <summary>
/// FM27 text properties return "structured strings": a control-marked blob (base64 of
/// UTF-16 rich text) followed by a separator and the plain display text, e.g.
/// "<c>\u0001BAAAAC…\u0002Ricardo De Alberto</c>". This unpacks them once, centrally, so
/// no control marker ever reaches the JSON. The marker stripping mirrors the upstream
/// client's <c>clean()</c> (mcp/inbox-tools.mjs); the empty-tail base64 fallback is ours.
///
/// Rules:
///  1. zero-width characters (\u200b-\u200d, \ufeff) are never content and are removed;
///  2. an effectively empty value is returned as-is;
///  3. a value containing control markers yields the segment after the LAST control
///     character (tab/newline/carriage return are content, not markers);
///  4. if that segment is empty, the blob before the separator is tried: when it starts
///     with "BAAAAC" and is base64 of UTF-16 that decodes to readable text, the decoded
///     text is preferred;
///  5. otherwise the raw value is kept.
/// </summary>
public static class StructuredText
{
    private const string BlobPrefix = "BAAAAC";

    /// <summary>
    /// Drops control markers at both ends. A value can carry a closing marker after the display
    /// text ("\u0001blob\u0002Adriana Mairos\u0001"), and without this the "segment after the last
    /// control character" rule would return an empty tail instead of the name.
    /// </summary>
    private static string TrimMarkers(string value)
    {
        var start = 0;
        var end = value.Length - 1;
        while (start <= end && IsMarker(value[start])) start++;
        while (end >= start && IsMarker(value[end])) end--;
        return start == 0 && end == value.Length - 1 ? value : value.Substring(start, end - start + 1);
    }

    private static bool IsMarker(char c) => c < 0x20 && c != '\t' && c != '\n' && c != '\r';

    /// <summary>
    /// Returns the readable text of a game string, or the raw value when there is none.
    ///
    /// The value is marker-separated: a base64 blob of the rich text, the plain display text, and
    /// sometimes a closing marker after it ("\u0001blob\u0002Adriana Mairos\u0001"). Closing markers
    /// are ignored, the segment after the last real marker is the answer, and when that segment is
    /// the blob itself it is decoded.
    /// </summary>
    public static string Unpack(string raw)
    {
        if (string.IsNullOrEmpty(raw))
        {
            return raw;
        }

        var text = StripInvisible(raw);
        if (text.Trim().Length == 0)
        {
            return raw; // the whole value is empty: keep it
        }

        var body = text.TrimEnd(_markers);
        var last = LastControl(body);
        if (last < 0)
        {
            return text; // plain string, nothing to unpack
        }

        var tail = body.Substring(last + 1).Trim();
        if (tail.Length > 0 && !tail.StartsWith(BlobPrefix, StringComparison.Ordinal))
        {
            return tail; // the plain display text
        }
        if (tail.Length > 0)
        {
            var fromTail = TryDecodeBase64(tail);
            if (!string.IsNullOrEmpty(fromTail))
            {
                return fromTail; // the blob was the only text and it decodes
            }
            return raw;
        }

        var blob = SegmentBefore(body, last);
        var decoded = blob.Length > 0 && blob.StartsWith(BlobPrefix, StringComparison.Ordinal)
            ? TryDecodeBase64(blob)
            : null;
        return string.IsNullOrEmpty(decoded) ? raw : decoded;
    }

    private static string SegmentBefore(string text, int end)
    {
        var start = 0;
        for (var i = end - 1; i >= 0; i--)
        {
            if (IsControl(text[i]))
            {
                start = i + 1;
                break;
            }
        }
        return text.Substring(start, end - start).Trim();
    }

    private static readonly char[] _markers = BuildMarkers();

    private static char[] BuildMarkers()
    {
        var markers = new System.Collections.Generic.List<char>();
        for (var c = (char)0; c < 0x20; c++)
        {
            if (c != '\t' && c != '\n' && c != '\r')
            {
                markers.Add(c);
            }
        }
        markers.Add('\u007f');
        return markers.ToArray();
    }

    /// <summary>True when the value still carries control markers (used to prefer cleaner fallbacks).</summary>
    public static bool HasControl(string text)
    {
        if (string.IsNullOrEmpty(text))
        {
            return false;
        }
        return LastControl(text) >= 0;
    }

    // The game's own markers are C0 controls; tab/newline/return are real content.
    private static bool IsControl(char character) =>
        char.IsControl(character) && character != '\t' && character != '\n' && character != '\r';

    private static int LastControl(string text)
    {
        for (var i = text.Length - 1; i >= 0; i--)
        {
            if (IsControl(text[i]))
            {
                return i;
            }
        }
        return -1;
    }

    private static string StripInvisible(string text)
    {
        if (text.IndexOf('\u200b') < 0 && text.IndexOf('\u200c') < 0 &&
            text.IndexOf('\u200d') < 0 && text.IndexOf('\ufeff') < 0)
        {
            return text;
        }
        var builder = new StringBuilder(text.Length);
        foreach (var character in text)
        {
            if (character != '\u200b' && character != '\u200c' && character != '\u200d' && character != '\ufeff')
            {
                builder.Append(character);
            }
        }
        return builder.ToString();
    }

    /// <summary>Decodes the base64-of-UTF-16 blob the game embeds before the display text.</summary>
    private static string TryDecodeBase64(string blob)
    {
        try
        {
            var bytes = Convert.FromBase64String(blob);
            if (bytes.Length < 4)
            {
                return null;
            }
            // The blob starts with a small binary header; drop every control character at both
            // ends so the header cannot lead the decoded name.
            var decoded = Encoding.Unicode.GetString(bytes).Trim(_markers).Trim();
            return decoded.Length > 0 && decoded.Any(char.IsLetter) ? decoded : null;
        }
        catch
        {
            return null;
        }
    }
}
