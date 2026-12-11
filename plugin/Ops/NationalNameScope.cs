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
        internal bool Incomplete;
        internal void Add(string value)
        {
            if (string.IsNullOrWhiteSpace(value)) return;
            if (id == null) id = value;
            else if (!string.Equals(id, value, StringComparison.Ordinal)) Incomplete = true;
        }
        internal string Value => Incomplete ? null : id;
    }
}
