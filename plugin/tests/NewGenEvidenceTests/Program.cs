using System;
using System.Text.Json;
using FmAgent;
using SI.Bindable;
using SI.Core;
using UnityEngine.UIElements;

static TypedValue Flag(bool value) => new(value);
static TypedValue Person(string id) => new(new FM.UI.PersonReference(id));
static void Put(BindingRoot root, string name, TypedValue value) => root.m_core.ValueProperties.Add(new(name, new(value)));
static VisualElement Attach(VisualElement node, VisualElement parent, string path)
{
    UiControl.Elements[path] = node;
    node.hierarchy.parent = parent;
    return node;
}

static (BindingRoot Header, BindingRoot Name) Profile()
{
    UiControl.Elements.Clear();
    UiControl.Complete = true;
    Inbox.Names.Clear();
    GameState.Panels = new() { "PlayerReport" };
    var top = Attach(new VisualElement("Root"), null, "0");
    var report = Attach(new VisualElement("PlayerReport"), top, "0/2");
    var header = new BindingRoot("ReportHeader");
    Attach(header, report, "0/2/0");
    var name = new BindingRoot("PlayerName");
    Attach(name, header, "0/2/0/0");
    name.panel = new Panel { Hit = name };
    return (header, name);
}

static JsonElement Call(string id = "person:first", string path = "0/2/0/0") =>
    JsonSerializer.SerializeToElement(NewGenEvidence.Run(id == null
        ? JsonSerializer.Serialize(new { path })
        : JsonSerializer.Serialize(new { path, person = id })));

static void Assert(bool ok, string description)
{
    if (!ok) throw new Exception(description);
    Console.WriteLine("ok: " + description);
}
static string GetStatus(JsonElement response) => response.GetProperty("status").GetString();
static JsonElement Value(JsonElement response, string key) => response.GetProperty(key).GetProperty("value");

var (header, name) = Profile();
Put(header, "Person", Person("person:first"));
Put(header, "Person.UniqueId", new TypedValue(2_000_100_100u));
Put(header, "Index", new TypedValue(2));
Put(header, "PlayerIndex", new TypedValue(18));
Put(header, "PrivateAbility", new TypedValue(199));
Put(header, "IsNewGen", Flag(true));
Put(header, "Person.IsPersonFemale", Flag(false));
Put(header, "PortraitAddress", new TypedValue("newgen_2000100100"));

var response = Call();
Assert(GetStatus(response) == "subject_bound", "owned visible PlayerReport header and typed expected person");
Assert(Value(response, "candidate_graphic_id").GetUInt32() == 2_000_100_100u, "typed person UID differs from table and lineup indices");
Assert(Value(response, "is_newgen_binding").GetBoolean(), "observed true is preserved");
Assert(Value(response, "is_person_female_binding").ValueKind == JsonValueKind.False, "observed false is not unavailable");
Assert(Value(response, "portrait_hint").GetString() == "generated_texture", "portrait is a restricted hint, not a classifier");
Assert(!response.GetProperty("calibrated").GetBoolean() && !response.GetProperty("eligible_for_manifest").GetBoolean(),
    "native probe can never certify a manifest");
Assert(!response.GetRawText().Contains("PrivateAbility") && !response.GetRawText().Contains("PlayerIndex")
    && !response.GetRawText().Contains("newgen_2000100100"), "no arbitrary properties, row indices or asset address leak");

response = Call(null);
Assert(GetStatus(response) == "subject_only" && Value(response, "is_newgen_binding").ValueKind == JsonValueKind.Null,
    "initial explicit path may reveal one opaque identity, no candidate fields until requested identity is echoed");
response = Call("person:retired");
Assert(GetStatus(response) == "person_binding_mismatch" && response.GetProperty("person").ValueKind == JsonValueKind.Null,
    "stale or different requested person neither proves nor returns another identity");
Assert(GetStatus(Call(path: "0/../../2")) == "invalid_request", "only bounded UI tree paths accepted");
Assert(GetStatus(JsonSerializer.SerializeToElement(NewGenEvidence.Run("{\"path\":\"0/2/0/0\",\"include_hidden\":true}"))) == "invalid_request",
    "no general-purpose property selector or hidden data switch");
Assert(GetStatus(JsonSerializer.SerializeToElement(NewGenEvidence.Run("{\"path\":\"0/2/0/0\",\"path\":\"0/2/1/1\"}"))) == "invalid_request",
    "duplicate request keys refused");

name.Visible = false;
Assert(GetStatus(Call()) == "target_not_visible", "hidden targets rejected");
name.Visible = true;
name.panel.Hit = UiControl.Elements["0"];
Assert(GetStatus(Call()) == "target_not_visible", "covered or non-pickable header rejected");
name.panel.Hit = name;
GameState.Panels.Add("GenericModalDialog");
Assert(GetStatus(Call()) == "player_report_not_active", "active modal blocks the background profile");
GameState.Panels.Remove("GenericModalDialog");
Attach(new VisualElement("OverviewTitleBar"), UiControl.Elements["0/2"], "0/2/8");
Assert(GetStatus(Call()) == "report_header_not_unique", "second report header rejected rather than guessed");
UiControl.Elements.Remove("0/2/8");
Attach(new VisualElement("PlayerReport"), UiControl.Elements["0"], "0/3");
Assert(GetStatus(Call()) == "player_report_not_unique", "second visible profile never merged");

(header, name) = Profile();
Put(header, "Person", Person("person:first"));
Put(header, "SelectionIndex", new TypedValue(42));
Put(header, "IsNewGen", new TypedValue("false"));
Put(header, "Person.IsPersonFemale", Flag(true));
Put(header, "PortraitAddress", new TypedValue("person_default_female"));
response = Call();
Assert(response.GetProperty("is_newgen_binding").GetProperty("status").GetString() == "wrong_type_or_value"
    && Value(response, "is_newgen_binding").ValueKind == JsonValueKind.Null, "string false is not a typed negative");
Assert(Value(response, "candidate_graphic_id").ValueKind == JsonValueKind.Null, "selection index is never promoted to person UID");
Assert(Value(response, "is_person_female_binding").GetBoolean(), "observed female true");
Assert(Value(response, "portrait_hint").GetString() == "default_silhouette"
    && Value(response, "is_newgen_binding").ValueKind == JsonValueKind.Null, "a missing picture does not identify a real or generated player");

(header, name) = Profile();
Put(header, "Person", Person("person:first"));
Put(header, "IsNewgen", Flag(false));
Put(name, "Person", Person("person:first"));
Put(name, "IsNewGen", Flag(true));
response = Call();
Assert(response.GetProperty("is_newgen_binding").GetProperty("status").GetString() == "conflicting"
    && Value(response, "is_newgen_binding").ValueKind == JsonValueKind.Null, "contradictory typed markers fail closed");
Put(name, "AlsoPerson", Person("person:second"));
response = Call();
Assert(GetStatus(response) == "person_binding_ambiguous" && response.GetProperty("person").ValueKind == JsonValueKind.Null,
    "two typed people on the selected binding path fail closed");

(header, name) = Profile();
Put(name, "Heading", new TypedValue("An abbreviated name"));
Put(name, "PlayerIndex", new TypedValue(0));
Assert(GetStatus(Call()) == "person_binding_unavailable", "a rendered name or numeric selection alone is not identity");

(header, name) = Profile();
var visible = new Record();
Inbox.Names[1] = "Person";
Inbox.Names[2] = "IsNewgen";
visible.Add(1, Person("person:first"));
visible.Add(2, Flag(false));
Put(header, "HeaderPerson", new TypedValue(visible));
var unscoped = new Record();
unscoped.Add(2, Flag(true));
Put(header, "UnrelatedRecord", new TypedValue(unscoped));
response = Call();
Assert(Value(response, "is_newgen_binding").ValueKind == JsonValueKind.False, "independent unscoped record cannot override an explicit observed negative");
Assert(Value(response, "is_person_female_binding").ValueKind == JsonValueKind.Null, "absent gender is unknown");
(header, name) = Profile();
Put(header, "Person", Person("person:first"));
Put(header, "PersonUniqueId", new TypedValue((ulong)uint.MaxValue + 1));
Put(header, "PortraitAddress", new TypedValue("/unrelated/local/file.png"));
response = Call();
Assert(response.GetProperty("candidate_graphic_id").GetProperty("status").GetString() == "wrong_type_or_value"
    && Value(response, "candidate_graphic_id").ValueKind == JsonValueKind.Null, "out-of-range typed integer is not evidence");
Assert(Value(response, "portrait_hint").GetString() == "other" && !response.GetRawText().Contains("file.png"),
    "portrait output never contains a local path");

for (var index = 0; index < 65; index++) Put(header, "unused", new TypedValue(index));
Assert(GetStatus(Call()) == "binding_budget_exceeded", "capped binding enumeration never returns partial evidence");

// #286: a sibling title is outside PlayerReport, even if it carries the expected person.
(header, name) = Profile();
var overview = Attach(new VisualElement("OverviewTitleBar"), UiControl.Elements["0"], "0/3");
var external = new BindingRoot("PlayerName");
Attach(external, overview, "0/3/0");
external.panel = new Panel { Hit = external };
Put(external, "Person", Person("person:first"));
Put(external, "IsNewGen", Flag(true));
foreach (var expected in new[] { null, "person:first" })
{
    response = Call(expected, "0/3/0");
    Assert(GetStatus(response) == "target_not_report_header"
        && response.GetProperty("person").ValueKind == JsonValueKind.Null
        && Value(response, "is_newgen_binding").ValueKind == JsonValueKind.Null,
        "an external overview title cannot attest the report subject");
}

foreach (var nested in new[] { true, false })
{
    (header, name) = Profile();
    Put(header, "Person", Person("person:first"));
    Put(header, "IsNewGen", Flag(true));
    Put(name, "MissingCaption", new TypedValue(null, "System.String"));
    Assert(GetStatus(Call()) == "subject_bound", "unrelated empty caption does not block the probe");
    var unresolved = new TypedValue(null, "FM.UI.PersonReference");
    if (nested)
    {
        var pending = new Record();
        Inbox.Names[1] = "Person";
        pending.Add(1, unresolved);
        Put(name, "Pending", new TypedValue(pending));
    }
    else Put(name, "Person", unresolved);
    foreach (var expected in new[] { null, "person:first" })
    {
        response = Call(expected);
        Assert(GetStatus(response) == "person_binding_unavailable"
            && response.GetProperty("person").ValueKind == JsonValueKind.Null
            && Value(response, "is_newgen_binding").ValueKind == JsonValueKind.Null,
            $"unresolved {(nested ? "record" : "direct")} person cannot inherit another scope's identity");
    }
}
