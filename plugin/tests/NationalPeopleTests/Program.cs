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
    template.m_core.ValueProperties.Add(new(new(new SI.Core.TypedValue(new FM.UI.PersonReference("another-id")))));
    var conflict = NationalPeople.Read(null,(id,path)=>found.Add(id));
    Check(!conflict.Complete && conflict.Unresolved == 1 && found.Count == 1, "conflict fails closed in actual reader");
    table.visible = false;
    var hidden = NationalPeople.Read(null,(id,path)=>found.Add(id));
    Check(!hidden.Complete && hidden.Observed == 0 && found.Count == 1,"hidden table not read");
}
