using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using FM.UI;
using SI.Bindable;
using SI.Core;
using UnityEngine.UIElements;

namespace FmAgent;

// Synthetic layouts from the three observed views. IDs and markup text are fixtures.
internal static class DirectEmbeddedData
{
    private static NationalNameScope Squad => NationalNameScope.Layouts[0];
    private static NationalNameScope Pool => NationalNameScope.Layouts[1];
    private const string Markup = "<color=\"#FFFFFF\"><link=\"0\"><style=\"Norml\">Fixture</style></link></color>";
    private static TypedValue Person(string id) => new(new PersonReference(id));
    private static JsonElement Read() => JsonSerializer.SerializeToElement(SquadRead.Run(null));
    private static int Count(JsonElement json, string tag) =>
        json.GetProperty("national_embedded_diagnostics").TryGetProperty(tag, out var value) ? value.GetInt32() : 0;
    private static bool Refused(JsonElement json) => !json.GetProperty("complete").GetBoolean()
        && json.GetProperty("people").GetArrayLength() == 0;
    private static VisualElement Node(VisualElement parent, string name = null, string type = null) =>
        new() { name = name, type = type, parent = parent };

    private static VisualElement Open(NationalNameScope layout)
    {
        UiControl.Elements.Clear();
        GameState.Panels.Clear();
        GameState.Panels.Add(layout.Panel);
        var screen = Node(null, layout.Panel);
        return UiControl.Elements["0/4"] = Node(Node(screen, layout.Anchor), layout.Table, "StreamedTable");
    }

    private static SIText Label(VisualElement table, string path, NationalNameScope layout)
    {
        var row = Node(table, "Cell");
        var shape = layout == Squad ? Node(row, "BindingExpect", "BindingExpect")
            : Node(row, null, "ComponentElement");
        if (layout == Squad)
        {
            shape = Node(shape, "ShowPerson", "SIVisible");
            shape = Node(shape, null, "VisualElement");
            // A neighbouring portrait explicitly cannot supply a person.
            UiControl.Elements[path + "/0"] = new SIText
            {
                name = "person-portrait",
                parent = Node(shape, "PersonPicture", "TemplateContainer"),
                ThrowOnEmbeddedData = true,
                ThrowOnRead = true,
            };
            shape = Node(Node(Node(shape, null, "ComponentElement"), null, "TemplateContainer"),
                "BindingExpect", "BindingExpect");
            shape = Node(Node(shape, null, "ComponentElement"), layout.Template, "TemplateContainer");
        }
        else
        {
            shape = Node(shape, null, "BindableSwitchElement");
            shape = Node(shape, layout.Template, "TemplateContainer");
            shape = Node(Node(Node(shape, null, "ComponentElement"), null, "BindingRemapper"),
                null, "SIStyleSetter");
        }
        var link = Node(Node(Node(shape, null, "TemplateContainer"), null, "BindingExpect"), null, "NavigableLink");
        var label = new SIText { parent = link, text = Markup };
        UiControl.Elements.Add(path + "/1", label);
        return label;
    }

    private static (SIText Label, TypedValue Slot) One()
    {
        var label = Label(Open(Squad), "0/4/0", Squad);
        var slot = Person("scoutr-fixture-identity");
        label.EmbeddedRecords.Add(new Record { { 1, slot } });
        return (label, slot);
    }

    public static void Run(Action<bool, string> check)
    {
        foreach (var (layout, owner, size, overlay) in new[]
        {
            (Squad, "FirstTeamOverview", 22, false),
            (Pool, "VisualElement-NationalTeam", 12, false),
            (Pool, "NationalShortlistTool", 16, true),
        })
        {
            var table = Open(layout);
            var background = new List<SIText>();
            var path = "0/4";
            if (overlay)
            {
                for (var i = 0; i < 12; i++)
                    background.Add(Label(table, "0/4/" + i, layout));
                var report = Node(null, "ReportBody");
                var shortlist = Node(report, owner);
                UiControl.Elements.Add("0/7/0", shortlist);
                path = "0/7/0/1";
                UiControl.Elements.Add(path, table = Node(shortlist, "playertableshortlist", "StreamedTable"));
                GameState.Panels.Add(owner);
            }
            // Opaque fields can accompany the direct typed slot, but cannot be unboxed.
            var opaque = new TypedValue(new PersonReference("not-a-person-slot"), typeof(object))
                { ThrowOnRawRead = true };
            var scalar = new TypedValue(17) { ThrowOnRawRead = true };
            var text = new TypedValue("opaque") { ThrowOnRawRead = true };
            var expected = new HashSet<string>();
            var slots = new List<TypedValue>();
            for (var i = 0; i < size; i++)
            {
                var label = Label(table, path + "/" + i, layout);
                var id = "exact-fixture-" + i;
                expected.Add(id);
                var slot = Person(id);
                slots.Add(slot);
                label.EmbeddedRecords.Add(new Record
                    { { 1, opaque }, { 2, slot }, { 3, scalar }, { 4, text } });
            }
            var json = Read();
            var people = json.GetProperty("people").EnumerateArray().ToArray();
            check(json.GetProperty("complete").GetBoolean() && json.GetProperty("visited").GetInt32() == 0
                && json.GetProperty("national_name_cells").GetInt32() == size
                && json.GetProperty("national_unresolved").GetInt32() == 0
                && Count(json, "embedded_empty") == size && Count(json, "embedded_data_person") == size
                && people.Length == size
                && people.Select(p => p.GetProperty("person").GetString()).ToHashSet().SetEquals(expected)
                && people.All(p => p.GetProperty("bound_at")[0].GetString()
                    == layout.Panel + "." + owner + "." + (overlay ? "StreamedTable" : layout.Table) + "." + layout.Template)
                && slots.All(s => s.RawReads == 1) && opaque.RawReads == 0 && scalar.RawReads == 0 && text.RawReads == 0
                && background.All(l => l.Reads == 0 && l.EmbeddedReads == 0)
                && UiControl.Elements.Values.OfType<SIText>().Where(l => l.name == "person-portrait")
                    .All(l => l.Reads == 0 && l.EmbeddedReads == 0),
                owner + ": exactly the visible linked names resolve, without background, portrait or opaque reads");
        }

        foreach (var markup in new[] {
            null, "plain label", "<link=\"1\">Fixture</link>", "</link>" + Markup,
            Markup + "</link>", Markup + Markup, "<link=\"0\"></link>", Markup + "</link-extra>",
            "<LINK=\"0\">Fixture</link>", "<link=\"0\">" + new string('x', 1024) + "</link>" })
        {
            var (label, slot) = One();
            label.text = markup;
            var badLink = Read();
            check(Refused(badLink) && Count(badLink, "embedded_data_link_shape") == 1
                && label.EmbeddedReads == 0 && slot.RawReads == 0, "malformed or competing name link is not opened");
        }

        var (good, person) = One();
        good.EmbeddedLinkCount = 2;
        check(Refused(Read()) && good.EmbeddedReads == 0 && person.RawReads == 0, "native link count must be exactly one");
        good.EmbeddedLinkCount = 1;
        good.EmbeddedRecords.Add(new Record());
        check(Refused(Read()) && person.RawReads == 0, "a second record is not a competing identity source");
        good.EmbeddedRecords.Clear();
        check(Refused(Read()) && person.RawReads == 0, "no record is unresolved");
        good.EmbeddedRecords.Add(null);
        check(Refused(Read()) && person.RawReads == 0, "a null record is unresolved");
        good.EmbeddedRecords[0] = new Record { { 1, new TypedValue(new PersonReference("opaque"), typeof(object))
            { ThrowOnRawRead = true } } };
        var onlyOpaque = Read();
        check(Refused(onlyOpaque) && Count(onlyOpaque, "embedded_data_no_direct_person") == 1,
            "a boxed opaque value cannot substitute for a direct slot");
        var record = good.EmbeddedRecords[0] = new Record { { 1, person }, { 2, Person("scoutr-fixture-identity") } };
        check(Refused(Read()) && person.RawReads == 0,
            "two typed slots are ambiguous even when they represent the same ID");
        record[2] = new TypedValue(null, typeof(PersonReference));
        check(Refused(Read()) && person.RawReads == 0, "a nil typed slot vetoes a valid neighbour");
        record[2] = new TypedValue(new Record { { 1, person } }) { ThrowOnRawRead = true };
        check(Refused(Read()) && person.RawReads == 0 && record[2].RawReads == 0,
            "a nested record is not searched or unboxed");
        record[2] = new TypedValue("private-malformed-slot", typeof(PersonReference));
        record.Remove(1);
        var unavailable = Read();
        check(Refused(unavailable) && Count(unavailable, "embedded_data_person_unavailable") == 1
            && record[2].RawReads == 1 && !unavailable.ToString().Contains("private-"),
            "declared type must pass the native cast, without leaking the payload");
        record.Clear();
        record.Add(1, person);
        for (var i = 2; i <= 65; i++) record[(uint)i] = new TypedValue(i) { ThrowOnRawRead = true };
        var over = Read();
        check(Refused(over) && Count(over, "embedded_data_budget_exceeded") == 1 && person.RawReads == 0,
            "verify the bounded record before unboxing an early candidate");

        foreach (var bad in new[] { "", "  ", "identity\nother", new string('a', 161) })
        {
            (good, person) = One();
            good.EmbeddedRecords[0][1] = Person(bad);
            var invalid = Read();
            check(Refused(invalid) && Count(invalid, "embedded_data_invalid_identity") == 1
                && good.EmbeddedRecords[0][1].RawReads == 1, "invalid persistent identity stays unresolved");
        }

        (good, person) = One();
        good.Values.Add(new TypedValue("private-nonempty") { ThrowOnRawRead = true });
        check(Refused(Read()) && good.EmbeddedReads == 0 && person.RawReads == 0,
            "do not fall back after a nonempty getter, even if opaque");
        good.Values.Clear();
        good.ThrowOnRead = true;
        check(Refused(Read()) && good.EmbeddedReads == 0 && person.RawReads == 0,
            "do not fall back after a getter exception");
        good.ThrowOnRead = false;
        good.Values.Add(Person("from-getter"));
        check(Read().GetProperty("people")[0].GetProperty("person").GetString() == "from-getter"
            && good.EmbeddedReads == 0, "existing successful getter is unchanged");
        good.Values.Clear();
        good.ThrowOnEmbeddedData = true;
        var failed = Read();
        check(Refused(failed) && Count(failed, "embedded_data_read_failed") == 1
            && person.RawReads == 0 && !failed.ToString().Contains("private-"),
            "an EmbeddedData error is bounded, payload-free and unresolved");

        (good, person) = One();
        good.OnEmbeddedRead = l =>
        {
            if (l.EmbeddedReads == 2) l.EmbeddedRecords[0] = new Record { { 1, person } };
        };
        check(Refused(Read()) && person.RawReads == 0,
            "replacement record with the same person is vetoed before Raw");
        (good, person) = One();
        person.OnRawRead = () => good.visible = false;
        check(Refused(Read()) && person.RawReads == 1,
            "do not expose an identity when the label is hidden during Raw");
        (good, person) = One();
        good.OnEmbeddedRead = l =>
        {
            if (l.EmbeddedReads == 3) l.text = "<link=\"0\">different-fixture</link>";
        };
        check(Refused(Read()) && person.RawReads == 1, "same record but recycled label is vetoed");
        (good, person) = One();
        person.OnRawRead = () => good.parent.parent.parent.parent = Node(null, "external", "StreamedTable");
        check(Refused(Read()) && person.RawReads == 1,
            "do not expose a label reparented to another table even if its own link remains");

        (good, person) = One();
        var binding = new BindingRoot { name = "BindingExpect", parent = good.parent.parent.parent };
        binding.m_core.ValueProperties.Add(new(new(Person("another-person"))));
        good.parent.parent = binding;
        check(Refused(Read()) && person.RawReads == 1,
            "the independent existing wrapper can veto a conflicting fallback identity");

        (good, person) = One();
        var newLabel = Label(UiControl.Elements["0/4"], "0/4/1", Squad);
        newLabel.EmbeddedRecords.Add(new Record { { 1, person } });
        var recycled = Read();
        check(Refused(recycled) && recycled.GetProperty("national_unresolved").GetInt32() == 2,
            "same fallback identity on distinct rendered names rejects both");

        (good, person) = One();
        SquadRead.Run("other-owner");
        check(good.Reads == 0 && good.EmbeddedReads == 0 && person.RawReads == 0,
            "out-of-filter labels are not consulted");
    }
}
