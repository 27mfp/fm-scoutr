using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using FM.UI;
using SI.Bindable;
using SI.Core;
using UnityEngine.UIElements;

namespace FmAgent;

// Observed view shapes; every typed value and identity in this test is synthetic.
internal static class EmbeddedNames
{
    private static TypedValue Person(string id) => new(new PersonReference(id));

    private static VisualElement Table(NationalNameScope layout)
    {
        UiControl.Elements.Clear();
        GameState.Panels.Clear();
        GameState.Panels.Add(layout.Panel);
        var anchor = new VisualElement { name = layout.Anchor };
        return UiControl.Elements["0/4"] = new VisualElement
            { name = layout.Table, type = "StreamedTable", parent = anchor };
    }

    private static SIText Label(VisualElement parent, string path, string template, string id)
    {
        var control = new VisualElement { name = template, parent = parent };
        var expectation = new VisualElement { name = "BindingExpect", parent = control };
        var link = new VisualElement { type = "NavigableLink", parent = expectation };
        var label = new SIText { parent = link };
        label.Values.AddRange(new TypedValue[] { new(0), new("opaque"), Person(id), new(new object()) });
        UiControl.Elements.Add(path, label);
        return label;
    }

    private static JsonElement Read(string filter = null) =>
        JsonSerializer.SerializeToElement(SquadRead.Run(filter));

    private static bool Refused(JsonElement reply) => !reply.GetProperty("complete").GetBoolean()
        && reply.GetProperty("people").GetArrayLength() == 0;

    public static void Run(Action<bool, string> check)
    {
        var squad = NationalNameScope.Layouts[0];
        var pool = NationalNameScope.Layouts[1];
        RunDiagnostics(squad, check);
        foreach (var layout in NationalNameScope.Layouts)
        {
            var table = Table(layout);
            var expected = layout == squad ? 22 : 12;
            var portraits = new List<SIText>();
            for (var i = 0; i < expected; i++)
            {
                var cell = new VisualElement { name = "Cell", parent = table };
                if (layout == squad)
                    cell = new VisualElement { name = "ShowPerson", parent = cell };
                var portrait = new SIText { name = "person-portrait", parent = cell, ThrowOnRead = true };
                portraits.Add(portrait);
                UiControl.Elements.Add($"0/4/{i}/0", portrait);
                Label(cell, $"0/4/{i}/1", layout.Template, "national-" + i);
            }
            var reply = Read();
            var people = reply.GetProperty("people").EnumerateArray().ToArray();
            check(reply.GetProperty("complete").GetBoolean() && reply.GetProperty("visited").GetInt32() == 0
                && reply.GetProperty("national_name_cells").GetInt32() == expected
                && reply.GetProperty("national_unresolved").GetInt32() == 0 && people.Length == expected
                && people.Select(p => p.GetProperty("person").GetString()).ToHashSet()
                    .SetEquals(Enumerable.Range(0, expected).Select(i => "national-" + i))
                && portraits.All(p => p.Reads == 0), layout.Panel + ": names only, direct typed slots");
        }

        var source = Table(squad);
        var row = new BindingRoot { name = "ShowPerson", parent = source };
        var label = Label(row, "0/4/0", squad.Template, "fixture-a");
        check(Read("different-source").GetProperty("people").GetArrayLength() == 0 && label.Reads == 0,
            "filter excludes label before the context read");
        GameState.Panels.Add("GenericModalDialog");
        check(Refused(Read()) && label.Reads == 0, "modal does not authorise background squad names");
        GameState.Panels.Remove("GenericModalDialog");
        GameState.Panels.Add(pool.Panel);
        check(Refused(Read()) && label.Reads == 0, "overlapping squad and pool are not a combined roster");
        GameState.Panels.Remove(pool.Panel);
        label.parent.type = "other";
        check(Refused(Read()) && label.Reads == 0, "an unrelated primary label is not an embedded name link");
        label.parent.type = "NavigableLink";
        var wrapper = row.m_core.ValueProperties;
        wrapper.Add(new(new(Person("fixture-b"))));
        check(Refused(Read()), "conflicting wrapper vetoes the embedded reference");
        wrapper.Clear();
        label.Values.Add(Person("fixture-b"));
        check(Refused(Read()), "distinct embedded references conflict");
        label.Values.Clear();
        label.Values.Add(new(new Record { { 1, Person("nested") } }));
        label.Values.Add(new("fixture-a"));
        label.Values.Add(new(0));
        check(Refused(Read()), "no embedded record search, string identity or link-index inference");
        label.Values.Add(Person("fixture-a"));
        label.Values.Add(Person(" "));
        check(Refused(Read()), "blank direct person vetoes an otherwise valid identity");
        label.Values[^1] = new TypedValue(null, typeof(PersonReference));
        check(Refused(Read()), "null typed person cannot be hidden behind a good identity");
        label.Values[^1] = new TypedValue("opaque", typeof(PersonReference));
        check(Refused(Read()), "declared person with an unreadable payload is not evidence");
        label.Values.RemoveAt(label.Values.Count - 1);
        label.EmbeddedLinkCount = 2;
        check(Refused(Read()), "multiple links cannot identify one name");
        label.EmbeddedLinkCount = 1;
        label.ThrowOnRead = true;
        var error = Read();
        check(Refused(error) && error.ToString().Contains("binding_read_failed")
            && !error.ToString().Contains("private-fixture-data") && !error.ToString().Contains("fixture-a"),
            "embedded exception is a bounded diagnostic, never a payload");
        label.ThrowOnRead = false;
        label.Values.AddRange(Enumerable.Repeat(new TypedValue(0), 33));
        check(Refused(Read()), "over-budget context cannot certify an identity");

        var tableWithDuplicates = Table(pool);
        var first = Label(tableWithDuplicates, "0/4/0", pool.Template, "recycled");
        var second = Label(tableWithDuplicates, "0/4/1", pool.Template, "recycled");
        var duplicates = Read();
        check(Refused(duplicates) && duplicates.GetProperty("national_unresolved").GetInt32() == 2,
            "a recycled reference on two distinct visible names rejects both");
        second.Values[2] = Person("other");
        second.parent = first.parent;
        check(Refused(Read()), "two primary labels on one template cannot identify two players");
        second.ThrowOnRead = true;
        check(Refused(Read()), "an unreadable duplicate label still invalidates its template");
        UiControl.Elements.Remove("0/4/1");
        first.parent.parent.name = squad.Template;
        check(Refused(Read()), "mixed templates are not a national row");
        first.parent.parent.name = "BindingExpect";
        first.parent.parent.type = "StreamedTable";
        check(Refused(Read()), "a separate nested streamed table does not belong to the pool");
        first.parent.parent.type = "broken";
        check(Refused(Read()), "throwing ancestry fails closed");
        first.parent.parent.type = null;
        UiControl.Elements["0/4"] = new VisualElement
            { name = pool.Table, type = "StreamedTable", parent = tableWithDuplicates.parent };
        check(Refused(Read()), "a reused path is not a match for the original table");

        var background = Table(pool);
        var behind = Label(background, "0/4/1", pool.Template, "background");
        var report = new VisualElement { name = "ReportBody" };
        var overlay = new VisualElement { name = "NationalShortlistTool", parent = report };
        var list = new VisualElement { name = "playertableshortlist", type = "StreamedTable", parent = overlay };
        UiControl.Elements.Add("0/7/0", overlay);
        UiControl.Elements.Add("0/7/0/1", list);
        var visible = Label(list, "0/7/0/1/1", pool.Template, "front");
        var current = Read();
        var rows = current.GetProperty("people");
        check(current.GetProperty("complete").GetBoolean() && rows.GetArrayLength() == 1
            && rows[0].GetProperty("person").GetString() == "front"
            && rows[0].GetProperty("bound_at")[0].GetString()
                == "NationalPoolScreen.NationalShortlistTool.StreamedTable." + pool.Template
            && visible.Reads == 1 && behind.Reads == 0, "ReportBody shortlist only; no background pool");
        visible.visible = false;
        check(Refused(Read()) && behind.Reads == 0, "empty overlay never falls back to pool rows");
        visible.visible = true;
        list.name = "table";
        check(Refused(Read()), "a generic overlay table cannot displace the pool");
        list.name = "playertableshortlist";
        report.name = "other";
        check(Refused(Read()), "two disjoint surfaces without ReportBody are ambiguous");
        report.name = "ReportBody";
        UiControl.Elements.Add("0/7/0/2", new VisualElement { type = "ListView", parent = overlay });
        check(Refused(Read()), "a sibling shortlist list is ambiguous");
        UiControl.Elements.Remove("0/7/0/2");
        var inner = new VisualElement { type = "ListView", parent = list };
        UiControl.Elements.Add("0/7/0/1/0", inner);
        var nested = Label(inner, "0/7/0/1/0/1", pool.Template, "nested");
        var scoped = Read();
        check(scoped.GetProperty("complete").GetBoolean() && scoped.GetProperty("people").GetArrayLength() == 1
            && scoped.GetProperty("people")[0].GetProperty("person").GetString() == "nested"
            && nested.Reads == 1 && behind.Reads == 0, "wrapped list belongs to the streamed shortlist");
        inner.parent = overlay;
        check(Refused(Read()) && nested.Reads == 1, "stale nested path cannot authorise a sibling list");
        UiControl.Elements.Remove("0/7/0/1/0/1");
        UiControl.Elements.Remove("0/7/0/1/0");
        UiControl.Elements.Add("0/8/0", new VisualElement { name = overlay.name, parent = report });
        check(Refused(Read()), "two visible shortlist roots are ambiguous");
        UiControl.Elements.Remove("0/8/0");
        list.parent = new VisualElement { name = overlay.name, parent = report };
        check(Refused(Read()), "a recycled same-name shortlist cannot authorise a stale table");
        list.parent = overlay;
        UiControl.Elements.Remove("0/4");
        UiControl.Elements.Add("10/4", background);
        check(Refused(Read()), "a shortlist in another document cannot override the pool");
        UiControl.Elements.Remove("10/4");
        UiControl.Elements.Add("0/4", background);
        GameState.Panels.Add("PlayerSearchReport");
        check(Refused(Read()), "a national player database cannot reveal underlying players");
        GameState.Panels.Remove("PlayerSearchReport");
        GameState.Panels.Add(overlay.name);
        overlay.visible = false;
        check(Refused(Read()), "an open but unmounted shortlist cannot authorise the pool");
        GameState.Panels.Remove(pool.Panel);
        var orphan = Read();
        check(Refused(orphan) && orphan.GetProperty("visited").GetInt32() == 0,
            "an orphaned shortlist cannot fall back to the global inbox tree");
    }

    private static void RunDiagnostics(NationalNameScope layout, Action<bool, string> check)
    {
        static JsonElement Counts(JsonElement reply) => reply.GetProperty("national_embedded_diagnostics");
        static int Seen(JsonElement diagnostics, string tag) =>
            diagnostics.TryGetProperty(tag, out var count) ? count.GetInt32() : 0;

        var table = Table(layout);
        var opaque = Label(table, "0/4/0", layout.Template, "unused-opaque");
        var empty = Label(table, "0/4/1", layout.Template, "unused-empty");
        Label(table, "0/4/2", layout.Template, "fixture-person");
        var invalid = Label(table, "0/4/3", layout.Template, "unused-invalid");
        var broken = Label(table, "0/4/4", layout.Template, "unused-broken");
        var oversized = Label(table, "0/4/5", layout.Template, "unused-oversized");

        var record = new TypedValue(new Record { { 1, Person("private-record-person") } }) { ThrowOnRawRead = true };
        var boxed = new TypedValue(new PersonReference("private-boxed-person"), typeof(object))
            { ThrowOnRawRead = true };
        var missing = new TypedValue(new PersonReference("private-no-type"))
            { HideDeclaredType = true, ThrowOnRawRead = true };
        var scalar = new TypedValue(17) { ThrowOnRawRead = true };
        opaque.Values.Clear();
        opaque.Values.AddRange(new[] { record, boxed, missing, scalar, scalar });
        empty.Values.Clear();
        invalid.Values.Clear();
        invalid.Values.Add(new(null, typeof(PersonReference)));
        broken.Values.Clear();
        broken.Values.Add(new(new PersonReference("private-broken")) { ThrowOnRawRead = true });
        oversized.Values.AddRange(Enumerable.Repeat(scalar, 33));
        var read = Read();
        var counts = Counts(read);
        check(!read.GetProperty("complete").GetBoolean() && read.GetProperty("national_name_cells").GetInt32() == 6
            && read.GetProperty("national_unresolved").GetInt32() == 5
            && read.GetProperty("people")[0].GetProperty("person").GetString() == "fixture-person"
            && read.GetProperty("people").GetArrayLength() == 1,
            "diagnostics neither promote opaque references nor change the resolved person");
        check(Seen(counts, "embedded_context") == 6 && Seen(counts, "embedded_empty") == 1
            && Seen(counts, "embedded_other_value") == 2 && Seen(counts, "embedded_no_type") == 1
            && Seen(counts, "embedded_declared_record") == 1 && Seen(counts, "embedded_declared_object") == 2,
            "diagnostics separate empty, opaque, missing-type, record and object labels");
        check(Seen(counts, "embedded_declared_person") == 3 && Seen(counts, "embedded_person") == 1
            && Seen(counts, "embedded_person_unavailable") == 1 && Seen(counts, "embedded_read_failed") == 1
            && Seen(counts, "embedded_budget_exceeded") == 1,
            "diagnostics separate declared, readable, unavailable, failing and over-budget contexts");
        check(new[] { record, boxed, missing, scalar }.All(slot => slot.RawReads == 0)
            && !read.ToString().Contains("private-"),
            "no opaque value access, nested record walk, dynamic type name, or private data in diagnostics");
        check(read.GetProperty("national_binding_samples").GetArrayLength() == 3
            && read.GetProperty("national_binding_samples").ToString().Contains("embedded_empty"),
            "bounded row samples retain diagnostic tags");
        check(!Counts(Read("excluded-source")).EnumerateObject().Any(),
            "a source filtered out of the result contributes no diagnostics");

        GameState.Panels.Clear();
        check(!Read().TryGetProperty("national_embedded_diagnostics", out _),
            "no diagnostic field for non-national contexts");
    }
}
