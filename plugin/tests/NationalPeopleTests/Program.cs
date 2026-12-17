using System;
using FmAgent;

var squad = NationalNameScope.Layouts[0];
var pool = NationalNameScope.Layouts[1];
void Check(bool ok, string description)
{
    if (!ok) throw new Exception(description);
    Console.WriteLine("ok: " + description);
}
Check(squad.Panel == "InternationalSquadScreen" && squad.Anchor == "FirstTeamOverview" && squad.Table == "playertable", "squad table");
Check(pool.Panel == "NationalPoolScreen" && pool.Anchor == "VisualElement-NationalTeam" && pool.Table == "table", "pool table");
foreach (var screen in NationalNameScope.Layouts)
{
    var t = screen.Template;
    Check(screen.CellScope(new[]{"primary-text","ShowPerson","BindingExpect", t}) == 3, "ShowPerson inside name template");
    Check(screen.CellScope(new[]{"primary-text", t,"BindingExpect","ShowPerson"}) == 3, "ShowPerson immediately wraps name template");
    Check(screen.CellScope(new[]{"primary-text", t,"OtherCell","ShowPerson"}) == 1, "do not collect sibling or page references");
    Check(screen.CellScope(new[]{"primary-text", t, "column-headers"}) < 0, "header is not a player");
    Check(screen.CellScope(new[]{"primary-text", "NationLink",t}) < 0, "nation link is not a player");
    Check(screen.CellScope(new[]{"primary-text", "ShowPerson"}) < 0, "unrelated name control");
}
Check(pool.CellScope(new[]{"primary-text",squad.Template}) < 0, "wrong template for pool");

var identity = new NationalNameScope.Identity();
Check(identity.Value == null, "visible name/link index alone cannot confer identity");
identity.Add("825307168:28,1198877028:1,1685218662:16779581");
var actual = identity.Value;
Check(actual != null, "one typed reference");
identity.Add(actual);
Check(identity.Value == actual, "repeat on the same row is safe");
identity.Add("825307168:28,1198877028:1,1685218662:16779582");
Check(identity.Value == null, "different references on one name control are ambiguous");
var truncated = new NationalNameScope.Identity { Incomplete = true };
truncated.Add(actual);
Check(truncated.Value == null, "truncation cannot certify a unique reference");

// Exercise the actual reader with one shown name cell in each #261/#263 table.
// Evidence contains the rendered hierarchy, not the live typed payload; exercise both
// declared payload variants and confirm that a label alone is insufficient.
foreach (var screen in NationalNameScope.Layouts)
{
    UiControl.Elements.Clear();
    GameState.Panels.Clear();
    GameState.Panels.Add(screen.Panel);
    var anchor = new UnityEngine.UIElements.VisualElement { name = screen.Anchor };
    var table = new UnityEngine.UIElements.VisualElement { name = screen.Table, type = "StreamedTable", parent = anchor };
    UiControl.Elements.Add("0/2",table);
    var template = new SI.Bindable.BindingRoot { name = screen.Template,parent = table };
    var button = new UnityEngine.SIButton { name = "ShowPerson",parent = template };
    UiControl.Elements.Add("0/2/5/1", new UnityEngine.UIElements.VisualElement { name = "primary-text", type = "SIText", parent = button });
    var found = new System.Collections.Generic.List<string>();
    var noId = NationalPeople.Read(null,(id,path)=>found.Add(id));
    Check(!noId.Complete && noId.Observed == 1 && noId.Unresolved == 1 && found.Count == 0, "missing reference: partial, not fabricated");
    var person = new FM.UI.PersonReference("typed-fixture-id");
    var typed = new SI.Core.TypedValue(person);
    if (screen == squad)
    {
        Inbox.Tree.Nodes[17] = new SI.Bindable.Bindings.Node { Value = typed };
        button.Events.Add(new UnityEngine.Context { SourceKey = 17 });
    }
    else
    {
        var record = new SI.Core.Record {{1,typed}};
        template.m_core.ValueProperties.Add(new(new(new SI.Core.TypedValue(record))));
    }
    var read = NationalPeople.Read(null,(id,path)=>found.Add(id));
    Check(read == (true,1,0) && found.Count == 1 && found[0] == person.Id, "bound identity from visible " + screen.Table);
    if (screen == pool)
    {
        anchor.name = "ListViewFrame";
        var unrelated = NationalPeople.Read(null, (id, path) => found.Add(id));
        Check(!unrelated.Complete && unrelated.Observed == 0 && found.Count == 1,
            "a generic list frame alone is not the national pool owner");
        anchor.name = screen.Anchor;
    }
    template.m_core.ValueProperties.Add(new(new(new SI.Core.TypedValue(new FM.UI.PersonReference("another-id")))));
    var conflict = NationalPeople.Read(null,(id,path)=>found.Add(id));
    Check(!conflict.Complete && conflict.Unresolved == 1 && found.Count == 1, "conflict fails closed in actual reader");
    table.visible = false;
    var hidden = NationalPeople.Read(null,(id,path)=>found.Add(id));
    Check(!hidden.Complete && hidden.Observed == 0 && found.Count == 1,"hidden table not read");
}

// #285: same names/markup as a club page are not a licence to enumerate every person
// in the global tree. A matchday inbox task is not one of the squad's 21 visible players.
{
    var global = new SI.Bindable.IReadOnlyNode { Name = "ImmediateUserRequiredTask", Value = new(new SI.Core.Record {
        { 1, new(new FM.UI.PersonReference("task-only")) } }) };
    Inbox.Tree.RootNode = new SI.Bindable.IReadOnlyNode { FirstChild = global };
    UiControl.Elements.Clear();
    GameState.Panels.Clear();
    GameState.Panels.Add(squad.Panel);
    var root = new UnityEngine.UIElements.VisualElement { name = squad.Anchor };
    var table = new UnityEngine.UIElements.VisualElement { name = squad.Table, type = "StreamedTable", parent = root };
    UiControl.Elements.Add("0/2",table);
    for (var i = 0; i < 21; i++)
    {
        var template = new SI.Bindable.BindingRoot { name = squad.Template,parent = table };
        var cell = new UnityEngine.UIElements.VisualElement { name = "primary-text",type = "SIText",parent = template };
        UiControl.Elements.Add("0/2/" + i + "/1",cell);
        // ShowPerson and the label are siblings. Event source is a nested typed record,
        // not an id in the hyperlink. Each row has a separate owner, including homonyms.
        var button = new UnityEngine.SIButton { name = "ShowPerson",parent = template };
        button.Events.Add(new UnityEngine.Context { SourceKey = 100+i });
        var nested = new SI.Core.Record {{1,new SI.Core.TypedValue(new FM.UI.PersonReference("player:"+i))}};
        Inbox.Tree.Nodes[100+i] = new SI.Bindable.Bindings.Node { Value = new(new SI.Core.Record {{2,new(nested)}}) };
    }
    var reply = (System.Collections.Generic.Dictionary<string,object>)SquadRead.Run(null);
    var rows = (System.Collections.Generic.List<System.Collections.Generic.Dictionary<string,object>>)reply["people"];
    Check(rows.Count == 21 && rows.TrueForAll(r=>((string)r["person"]).StartsWith("player:",StringComparison.Ordinal)), "21 visible squad references, no unrelated global task");
    Check((bool)reply["complete"] && (int)reply["national_unresolved"]==0, "all 21 rows resolved");
    Inbox.Tree.Nodes.Remove(106);
    reply = (System.Collections.Generic.Dictionary<string,object>)SquadRead.Run(null);
    rows = (System.Collections.Generic.List<System.Collections.Generic.Dictionary<string,object>>)reply["people"];
    var missing = (System.Collections.Generic.List<string>)reply["national_unresolved_paths"];
    Check(rows.Count == 20 && !(bool)reply["complete"] && missing.Count==1 && missing[0]=="0/2/6/1","unresolved row exposes its own path, not a task record");
    GameState.Panels.Clear();
    reply = (System.Collections.Generic.Dictionary<string,object>)SquadRead.Run(null);
    rows = (System.Collections.Generic.List<System.Collections.Generic.Dictionary<string,object>>)reply["people"];
    Check(rows.Count==1 && ((string)rows[0]["person"])=="task-only","outside national screens legacy binding traversal is unchanged");
}

// #263/#285: the active National Shortlist is a different owner from
// VisualElement-NationalTeam. Exercise both #289 name templates, a renamed
// list and nested wrappers. A club list alongside it must not leak a person.
foreach (var templateName in new[] { pool.Template, squad.Template })
{
    UiControl.Elements.Clear();
    GameState.Panels.Clear();
    GameState.Panels.Add(pool.Panel);
    var national = new UnityEngine.UIElements.VisualElement { name = pool.Anchor };
    var root = new UnityEngine.UIElements.VisualElement { name = "NationalShortlistTool", parent = national };
    var wrapper = new UnityEngine.UIElements.VisualElement {
        name = templateName == squad.Template ? pool.Table : "renamed", type = "StreamedTable", parent = root };
    var list = new UnityEngine.UIElements.VisualElement { name = "list", type = "ListView", parent = wrapper };
    UiControl.Elements.Add("0/2", root);
    UiControl.Elements.Add("0/2/0", wrapper);
    UiControl.Elements.Add("0/2/0/1", list);
    void Person(string path, UnityEngine.UIElements.VisualElement owner, string id)
    {
        var template = new SI.Bindable.BindingRoot { name = templateName, parent = owner };
        template.m_core.ValueProperties.Add(new(new(new SI.Core.TypedValue(new FM.UI.PersonReference(id)))));
        UiControl.Elements.Add(path, new UnityEngine.UIElements.VisualElement {
            name = "primary-text", type = "SIText", parent = template });
    }
    Person("0/2/0/1/1", list, "national:1");
    var other = new UnityEngine.UIElements.VisualElement { name = "list", type = "ListView" };
    UiControl.Elements.Add("0/9", other);
    Person("0/9/0", other, "club:1");
    var seen = new System.Collections.Generic.List<string>();
    var got = NationalPeople.Read(null, (id, path) => seen.Add(id + "@" + path));
    Check(got == (true, 1, 0) && seen.Count == 1 &&
        seen[0] == "national:1@NationalPoolScreen.NationalShortlistTool.ListView." + templateName,
        "scoped shortlist reference, never a global task or foreign list");
    root.visible = false;
    Check(!NationalPeople.Read(null, (id, path) => seen.Add(id)).Complete && seen.Count == 1,
        "hidden shortlist cannot supply a player");
    root.visible = true;
    UiControl.Elements.Add("0/2/01", new UnityEngine.UIElements.VisualElement {
        name = "second-list", type = "ListView", parent = root });
    Check(!NationalPeople.Read(null, (id, path) => seen.Add(id)).Complete && seen.Count == 1,
        "independent shortlist lists cannot be combined");
}

// #263/#285: a typed reference with no usable identity must not disappear behind
// another valid reference on the same name control.
{
    var pair = new NationalNameScope.Identity();
    pair.Add("fixture:player");
    pair.Add(" ");
    Check(pair.Value == null, "an unreadable person identity vetoes the entire cell");
}

// The live observation was 22 name cells, 0 people. The binding payloads below
// are deliberately synthetic: the point is to distinguish failure stages, not
// to claim knowledge of a live action or infer a person from its display label.
{
    UiControl.Elements.Clear();
    GameState.Panels.Clear();
    GameState.Panels.Add(squad.Panel);
    var root = new UnityEngine.UIElements.VisualElement { name = squad.Anchor };
    var table = new UnityEngine.UIElements.VisualElement { name = squad.Table, type = "StreamedTable", parent = root };
    UiControl.Elements.Add("0/2", table);
    for (var i = 0; i < 22; i++)
    {
        var template = new SI.Bindable.BindingRoot { name = squad.Template, parent = table };
        var show = new UnityEngine.SIButton { name = "ShowPerson", parent = template };
        UiControl.Elements.Add("0/2/" + i + "/1",
            new UnityEngine.UIElements.VisualElement { name = "primary-text", type = "SIText", parent = show });
        show.Events.Add(new UnityEngine.Context { SourceKey = 800 + i });
        if (i == 1) Inbox.Tree.Nodes[801] = new() { Value = new("private-label") };
        if (i == 2) Inbox.Tree.Nodes[802] = new() { Value = new(new SI.Core.Record {
            { 1, new(new FM.UI.PersonReference("private-a")) }, { 2, new(new FM.UI.PersonReference("private-b")) }
        }) };
    }
    var reply = (System.Collections.Generic.Dictionary<string, object>)SquadRead.Run(null);
    var rows = (System.Collections.Generic.List<System.Collections.Generic.Dictionary<string, object>>)reply["people"];
    Check(!(bool)reply["complete"] && (int)reply["national_name_cells"] == 22 &&
        (int)reply["national_unresolved"] == 22 && rows.Count == 0, "22 unresolved names are not people");
    var samples = System.Text.Json.JsonSerializer.SerializeToElement(reply["national_binding_samples"]);
    Check(samples.GetArrayLength() == 3 && samples[0].GetProperty("path").GetString() == "0/2/0/1",
        "only first three unresolved paths sampled");
    Check(samples[0].ToString().Contains("show_person") && samples[0].ToString().Contains("missing_source") &&
        samples[1].ToString().Contains("other_value") && samples[2].ToString().Contains("identity_conflict") &&
        !samples.ToString().Contains("private-"), "source, wrong type and conflict distinguished, no payload disclosed");
    var filtered = (System.Collections.Generic.Dictionary<string, object>)SquadRead.Run("other-owner");
    Check(System.Text.Json.JsonSerializer.Serialize(filtered["national_binding_samples"]) == "[]",
        "no disclosure of rows outside the filter");
}

// #263 live PT: 19 rows, template under BindingExpect -> ShowPerson -> DragObject.
// Names and containment follow the observed trace; event and value types are synthetic.
{
    UiControl.Elements.Clear();
    GameState.Panels.Clear();
    GameState.Panels.Add(squad.Panel);
    var top = new UnityEngine.UIElements.VisualElement { name = "GridLayoutElementContent" };
    foreach (var name in new[] { squad.Anchor, "frame-1000002298", "framebox" })
        top = new() { name = name, parent = top };
    var table = new UnityEngine.UIElements.VisualElement { name = squad.Table, type = "StreamedTable", parent = top };
    UiControl.Elements.Add("0/3", table);
    var container = table;
    foreach (var name in new[] { "unity-content-and-vertical-scroll-container", "unity-content-viewport",
        "unity-content-container", "View" })
        container = new() { name = name, parent = container };
    for (var i = 0; i < 19; i++)
    {
        var drag = new SI.Bindable.BindingRoot { name = "DragObject", parent = container };
        drag.m_core.ValueProperties.Add(new(new(new SI.Core.TypedValue(new FM.UI.PersonReference("wrong-owner")))));
        var show = new UnityEngine.SIButton { name = "ShowPerson", parent = drag };
        var binding = new SI.Bindable.BindingRoot { name = "BindingExpect", parent = show };
        var template = new UnityEngine.UIElements.VisualElement {
            name = squad.Template, type = "TemplateContainer", parent = binding };
        UiControl.Elements.Add("0/3/" + i + "/1",
            new UnityEngine.UIElements.VisualElement { name = "primary-text", type = "SIText", parent = template });
    }
    var samples = new System.Collections.Generic.List<object>();
    var partial = NationalPeople.Read(null, (_, _) => throw new Exception("crossed into DragObject"), samples: samples);
    var evidence = System.Text.Json.JsonSerializer.Serialize(samples);
    Check(partial == (false,19,19) && samples.Count == 3 && evidence.Contains("show_person_button") &&
        evidence.Contains("binding_expect_root") && !evidence.Contains("wrong-owner"),
        "19 unresolved PT rows report wrapper roles, never DragObject identities");

    // Overview and Player Database are not the national shortlist.
    UiControl.Elements.Clear();
    GameState.Panels.Clear();
    GameState.Panels.Add(pool.Panel);
    Check(NationalPeople.Read(null, (_, _) => throw new Exception()) == (false,0,0),
        "pool overview with no player table is not a complete empty list");
    GameState.Panels.Add("PlayerSearchReport");
    var report = new UnityEngine.UIElements.VisualElement { name = "PlayerSearchReport" };
    table = new() { name = pool.Table, type = "StreamedTable", parent = report };
    UiControl.Elements.Add("0/3", table);
    var unrelated = new SI.Bindable.BindingRoot { name = pool.Template, parent = table };
    unrelated.m_core.ValueProperties.Add(new(new(new SI.Core.TypedValue(new FM.UI.PersonReference("database-only")))));
    UiControl.Elements.Add("0/3/0", new UnityEngine.UIElements.VisualElement {
        name = "primary-text", type = "SIText", parent = unrelated });
    Check(NationalPeople.Read(null, (_, _) => throw new Exception()) == (false,0,0),
        "national player database is not a source of squad or pool identities");
}

EmbeddedNames.Run(Check);
DirectEmbeddedData.Run(Check);
