using System;
using System.Collections.Generic;
using System.Text.Json.Nodes;

namespace FmAgent;

/// <summary>
/// The bridge's <c>translations</c> op: the game's own string table, so a tool can name a label by
/// its translation id and match it in whatever language the client runs.
///
/// <list type="bullet">
/// <item><c>{"ids": [n, …]}</c> answers each id's text in the current language
/// (<c>SI.Translation.TranslationManager.Translate</c>, what a bound label shows).</item>
/// <item><c>{"find": ["text", …], "from": a, "to": b}</c> walks ids <c>a</c> to <c>b</c> and answers,
/// for each text, the ids whose current-language string equals it (ignoring case and surrounding
/// space). This is how a Portuguese label is turned into the id a tool keeps.</item>
/// <item><c>{"show_ids": true|false}</c> sets the game's ShowIDs switch, a capture aid
/// (tools/lang/README.md): labels built while it is on show as <c>id:text</c>, and
/// <c>ui_find</c> then reports that id as <c>tid</c> and the text without it. It changes what
/// the player sees, so a tool never sets it.</item>
/// </list>
/// The reply always names the current language.
/// </summary>
internal static class Translations
{
    /// <summary>Most ids one walk may visit, so a request cannot hold the game thread for long.</summary>
    private const int MaxWalk = 400_000;

    /// <summary>Whether labels carry their id prefix; read once per request from the game.</summary>
    public static bool ShowingIds
    {
        get
        {
            try { return SI.Translation.TranslationManager.ShowIDs; } catch { return false; }
        }
    }

    public static object Run(string raw)
    {
        if (JsonNode.Parse(raw) is not JsonObject request)
        {
            throw new ArgumentException("translations needs a JSON object");
        }
        var reply = new Dictionary<string, object>
        {
            ["language"] = SI.Translation.TranslationManager.CurrentLanguage,
        };
        if (request["show_ids"] is JsonNode show)
        {
            SI.Translation.TranslationManager._ShowIDs_k__BackingField = show.GetValue<bool>();
        }
        reply["show_ids"] = SI.Translation.TranslationManager.ShowIDs;
        if (request["ids"] is JsonArray ids)
        {
            var strings = new Dictionary<string, object>();
            foreach (var node in ids)
            {
                var id = node.GetValue<int>();
                strings[id.ToString()] = Text(id);
            }
            reply["strings"] = strings;
        }
        if (request["find"] is JsonArray find)
        {
            var from = request["from"]?.GetValue<int>() ?? 0;
            var to = request["to"]?.GetValue<int>() ?? 200_000;
            if (to < from || to - from > MaxWalk)
            {
                throw new ArgumentException("from..to must be a range of at most " + MaxWalk + " ids");
            }
            var wanted = new Dictionary<string, List<int>>();
            var keys = new Dictionary<string, string>();
            foreach (var node in find)
            {
                var text = node.GetValue<string>();
                keys[Key(text)] = text;
                wanted[text] = new List<int>();
            }
            var empty = 0;
            var last = from;
            for (var id = from; id <= to; id++)
            {
                last = id;
                var text = Text(id);
                if (string.IsNullOrEmpty(text))
                {
                    empty++;
                    continue;
                }
                if (keys.TryGetValue(Key(text), out var original))
                {
                    wanted[original].Add(id);
                }
            }
            var found = new Dictionary<string, object>();
            foreach (var pair in wanted)
            {
                found[pair.Key] = pair.Value;
            }
            reply["found"] = found;
            reply["walked"] = new[] { from, last };
            reply["empty"] = empty;
        }
        return reply;
    }

    private static string Key(string text) => (text ?? "").Trim().ToLowerInvariant();

    private static string Text(int id)
    {
        try
        {
            string text = SI.Translation.TranslationManager.Translate(id);
            return text;
        }
        catch (Exception)
        {
            return null;
        }
    }
}
