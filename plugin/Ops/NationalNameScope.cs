using System;
using System.Collections.Generic;

namespace FmAgent;

internal sealed record NationalNameScope(string Panel, string Anchor, string Table, string Template)
{
    internal static readonly NationalNameScope[] Layouts =
    {
        new("InternationalSquadScreen", "FirstTeamOverview", "playertable", "player-name-button-template"),
        new("NationalPoolScreen", "VisualElement-NationalTeam", "table", "player-name-nation-shortlisted-button-template"),
    };

    // Names from the visible SIText up to but excluding its table. If ShowPerson wraps the
    // template, inspect it only when separated by the expected binding wrappers.
    internal int CellScope(IReadOnlyList<string> names)
    {
        if (names.Count == 0 || names[0] != "primary-text") return -1;
        var template = -1;
        for (var i = 1; i < names.Count; i++)
        {
            if (names[i] == "column-headers" || names[i] == "NationLink") return -1;
            if (template < 0 && names[i] == Template) template = i;
        }
        if (template < 0) return -1;
        for (var i = template + 1; i < names.Count; i++)
        {
            if (names[i] == "ShowPerson") return i;
            if (names[i] is not (null or "" or "BindingExpect" or "TemplateContainer")) break;
        }
        return template;
    }

    internal sealed class Identity
    {
        private string id;
        // A small fixed vocabulary only: never copy payloads, names, ids or exception text.
        private readonly SortedSet<string> steps;
        internal Identity(bool diagnose = false)
        {
            if (diagnose) steps = new(StringComparer.Ordinal);
        }
        internal bool Incomplete;
        internal void Note(string code) => steps?.Add(code);
        internal void Reject(string code)
        {
            Incomplete = true;
            Note(code);
        }
        internal object Sample(string path) => new { path, steps };
        internal void Add(string value)
        {
            if (string.IsNullOrWhiteSpace(value)) { Reject("blank_identity"); return; }
            if (id == null) id = value;
            else if (!string.Equals(id, value, StringComparison.Ordinal)) Reject("identity_conflict");
        }
        internal string Value => Incomplete ? null : id;
    }
}
