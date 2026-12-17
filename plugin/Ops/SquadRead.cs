using System;
using System.Collections.Generic;
using SI.Bindable;
using SI.Core;

namespace FmAgent;

/// <summary>
/// The bridge's <c>squad_read</c> op: every person the screens have bound, read from the bindings
/// tree without opening a channel. Every record that carries an <c>FM.UI.PersonReference</c> entry
/// adds to that person's row: the identity (what <c>lineup_set</c> takes), the record's text and
/// number entries by property name, and the node names that bound him. With the team selection
/// screen open that is the eleven and the bench, <c>Index</c> numbering them.
/// </summary>
internal static class SquadRead
{
    private const int MaxNodes = 40000;
    private const int MaxRows = 400;

    public static object Run(string filter)
    {
        var open = GameState.OpenPanels();
        var nationalOnly = NationalPeople.IsActive(open);
        // One person is bound in many records (the pitch slot, the drag payload, the table row…):
        // their entries are merged, the first record to name an entry winning.
        var people = new Dictionary<string, (SortedDictionary<string, string> Entries, SortedSet<string> BoundAt)>(StringComparer.Ordinal);
        var pending = new Stack<(IReadOnlyNode Node, string Path)>();
        // A person's appearance in an inbox task is not evidence that they belong to the
        // open national roster. The national view is sourced exclusively from its table.
        if (!nationalOnly)
        {
            var root = Inbox.BindingsInstance()?.RootNode
                ?? throw new InvalidOperationException("the bindings tree is unavailable");
            if (root.FirstChild is { } first) pending.Push((first, ""));
        }
        var visited = 0;
        var truncated = false;
        for (; pending.Count > 0 && visited < MaxNodes; visited++)
        {
            var (node, parentPath) = pending.Pop();
            if (node.NextSibling is { } sibling) pending.Push((sibling, parentPath));
            var name = node.Name;
            if (name?.StartsWith("FmAgent", StringComparison.Ordinal) == true) continue;
            var path = string.IsNullOrEmpty(name) ? parentPath : parentPath.Length == 0 ? name : parentPath + "." + name;
            if (node.FirstChild is { } child) pending.Push((child, path));
            if (filter != null && path.IndexOf(filter, StringComparison.OrdinalIgnoreCase) < 0) continue;

            Record record;
            try
            {
                record = Inbox.Raw(node.Value)?.TryCast<Record>();
            }
            catch
            {
                continue;
            }
            if (record == null) continue;
            var row = ReadRecord(record);
            if (row.Person == null) continue;
            if (!people.TryGetValue(row.Person, out var known))
            {
                if (people.Count == MaxRows)
                {
                    truncated = true;
                    break;
                }
                known = (new SortedDictionary<string, string>(StringComparer.Ordinal), new SortedSet<string>(StringComparer.Ordinal));
                people[row.Person] = known;
            }
            foreach (var (key, value) in row.Entries) known.Entries.TryAdd(key, value);
            known.BoundAt.Add(string.IsNullOrEmpty(name) ? row.PersonKey : name);
        }

        // Club selection bindings are unchanged. Some national rows exist only as controls:
        // their rendered name button binds the person, not a row Record in the global tree.
        var unresolvedPaths = new List<string>();
        var samples = new List<object>();
        var embeddedDiagnostics = nationalOnly ? new SortedDictionary<string, int>(StringComparer.Ordinal) : null;
        var national = NationalPeople.Read(filter, (id, source) =>
        {
            if (!people.TryGetValue(id, out var known))
            {
                if (people.Count >= MaxRows) { truncated = true; return; }
                known = (new SortedDictionary<string, string>(StringComparer.Ordinal), new SortedSet<string>(StringComparer.Ordinal));
                people.Add(id, known);
            }
            known.BoundAt.Add(source);
        }, open, path => { if (unresolvedPaths.Count < 3) unresolvedPaths.Add(path); }, samples, embeddedDiagnostics);
        var list = new List<Dictionary<string, object>>();
        foreach (var (person, (entries, boundAt)) in people)
        {
            int? index = entries.TryGetValue("Index", out var text) && int.TryParse(text, out var parsed) ? parsed : null;
            int? playerIndex = entries.TryGetValue("PlayerIndex", out var pText) && int.TryParse(pText, out var pParsed) ? pParsed : null;
            list.Add(new Dictionary<string, object>
            {
                ["person"] = person,
                ["player_index"] = playerIndex,
                ["selection_index"] = index,
                ["entries"] = entries,
                ["bound_at"] = boundAt,
            });
        }
        list.Sort((x, y) => ((int?)x["selection_index"] ?? int.MaxValue).CompareTo((int?)y["selection_index"] ?? int.MaxValue));
        var reply = new Dictionary<string, object>
        {
            ["people"] = list,
            ["visited"] = visited,
            ["complete"] = pending.Count == 0 && !truncated && national.Complete,
            ["national_name_cells"] = national.Observed,
            ["national_unresolved"] = national.Unresolved,
            ["national_unresolved_paths"] = unresolvedPaths,
            ["national_binding_samples"] = samples,
            ["note"] = !national.Complete
                ? "national player bindings are partial: the table or an unambiguous bound person reference is unavailable"
                : nationalOnly ? "only typed references from rendered national player rows; no global/task records or inferred selection indices"
                : list.Count == 0
                ? "no bound record carried a person; open a squad or team selection screen"
                : "selection_index is the record's Index: 0-10 the pitch slots, 11 and up the bench, as the team selection screen numbers them",
        };
        if (nationalOnly) reply.Add("national_embedded_diagnostics", embeddedDiagnostics);
        return reply;
    }

    private static (string Person, string PersonKey, SortedDictionary<string, string> Entries) ReadRecord(Record record)
    {
        string person = null;
        string personKey = null;
        var entries = new SortedDictionary<string, string>(StringComparer.Ordinal);
        var keys = record.Keys.GetEnumerator();
        for (var i = 0; i < 96 && keys.MoveNext(); i++)
        {
            var key = keys.Current;
            if (!record.TryGetValue(key, out var value) || value == null || value.IsNull) continue;
            var keyName = Inbox.PropertyName(key) ?? key.ToString();
            var type = value.DataType?.FullName;
            if (type == "FM.UI.PersonReference")
            {
                try
                {
                    var identity = Inbox.Raw(value)?.TryCast<FM.UI.PersonReference>()?.GetPersistentIdentity();
                    if (!string.IsNullOrEmpty(identity) && person == null)
                    {
                        person = identity;
                        personKey = keyName;
                    }
                }
                catch { }
                continue;
            }
            if (type is "SI.Core.DynamicNumber" or "System.String" or "System.Boolean" or "System.Int32")
            {
                try
                {
                    var text = value.AsString();
                    if (text != null) entries[keyName] = text.Length <= 80 ? text : text[..80];
                }
                catch { }
            }
        }
        return (person, personKey, entries);
    }
}
