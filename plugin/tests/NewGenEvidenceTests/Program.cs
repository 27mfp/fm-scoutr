using System;
using System.Text.Json;
using FmAgent;
using SI.Bindable;
using SI.Core;
using UnityEngine.UIElements;

static TypedValue Flag(bool value) => new(value);
static TypedValue Person(string id) => new(new FM.UI.PersonReference(id));
static TypedValue DynNumber(string text) => new(null, "SI.Core.DynamicNumber", text);
static void Put(BindingRoot root, string name, TypedValue value) => root.m_core.ValueProperties.Add(new(name, new(value)));
static VisualElement Attach(VisualElement node, VisualElement parent, string path)
{
    UiControl.Elements[path] = node;
    node.hierarchy.parent = parent;
    return node;
}

static IReadOnlyNode Chain(TypedValue leaf, params string[] names)
{
    IReadOnlyNode node = null;
    for (var i = names.Length - 1; i >= 0; i--)
    {
        node = new IReadOnlyNode
        {
            Name = names[i],
            Value = i == names.Length - 1 ? leaf : null,
            FirstChild = node,
        };
    }
    return node;
}

static Record PortraitRecord(TypedValue uid, TypedValue regen, TypedValue female)
{
    Inbox.Names[10] = "UniqueId";
    Inbox.Names[11] = "Regenerated";
    Inbox.Names[12] = "IsPersonFemale";
    var rec = new Record();
    if (uid != null) rec.Add(10, uid);
    if (regen != null) rec.Add(11, regen);
    if (female != null) rec.Add(12, female);
    return rec;
}

static (BindingRoot Header, BindingRoot Name) Profile()
{
    UiControl.Elements.Clear();
    UiControl.Complete = true;
    Inbox.Names.Clear();
    Inbox.Tree.RootNode = null;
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
    // Even if a valid RootNode portrait record exists, an unresolved direct PersonReference fails closed.
    var rec = PortraitRecord(new TypedValue(2_000_000_101), Flag(true), Flag(false));
    Inbox.Tree.RootNode = new IReadOnlyNode
    {
        FirstChild = Chain(new TypedValue(rec), "report_root_unresolved",
            "PlayerReportHeaderRemapperA", "newgen-portrait-source2", "person-portrait1", "personBind")
    };
    foreach (var expected in new[] { null, "person:first" })
    {
        response = Call(expected);
        Assert(GetStatus(response) == "person_binding_unavailable"
            && response.GetProperty("person").ValueKind == JsonValueKind.Null
            && Value(response, "is_newgen_binding").ValueKind == JsonValueKind.Null,
            $"unresolved {(nested ? "record" : "direct")} person cannot inherit another scope's identity");
    }
}

// FM27 build 27314995: PlayerReportHeaderRemapper*.newgen-portrait-source*.person-portrait*.personBind
(header, name) = Profile();
var portalBg = PortraitRecord(new TypedValue(10_001), Flag(false), Flag(false));
var activeNewgen = PortraitRecord(DynNumber("2000000202"), Flag(true), Flag(true));
var portalNode = Chain(new TypedValue(portalBg), "PortalScreen42", "BindingVariables0",
    "newgen-portrait-source2", "person-portrait1", "personBind");
var reportNode = Chain(new TypedValue(activeNewgen), "report_root_01",
    "ComponentElement4", "SpeakToVariables3", "BindingVariables4", "PlayerReportHeaderRemapperA",
    "PictureTeamRemapper3", "newgen-portrait-source2", "person-portrait1", "personBind");
portalNode.NextSibling = reportNode;
Inbox.Tree.RootNode = new IReadOnlyNode { FirstChild = portalNode };

var firstStep = Call(null);
var scopedPerson = firstStep.GetProperty("person").GetString();
var secondFirstStep = Call(null).GetProperty("person").GetString();
Assert(GetStatus(firstStep) == "subject_only"
    && scopedPerson != null
    && scopedPerson.StartsWith("player_report_portrait:", StringComparison.Ordinal)
    && scopedPerson == secondFirstStep
    && !scopedPerson.Contains("2000000202", StringComparison.Ordinal)
    && !scopedPerson.Contains("report_root_01", StringComparison.Ordinal)
    && Value(firstStep, "is_newgen_binding").ValueKind == JsonValueKind.Null
    && Value(firstStep, "candidate_graphic_id").ValueKind == JsonValueKind.Null,
    "FM27 portrait record requires two-step opaque handshake without leaking UniqueId and ignores PortalScreen records");

response = Call("player_report_portrait:other:1");
Assert(GetStatus(response) == "person_binding_mismatch",
    "FM27 portrait record rejects mismatched expected identity");

response = Call(scopedPerson);
Assert(GetStatus(response) == "subject_bound"
    && Value(response, "candidate_graphic_id").GetUInt32() == 2_000_000_202u
    && Value(response, "is_newgen_binding").GetBoolean()
    && response.GetProperty("is_newgen_binding").GetProperty("source").GetString() == "Regenerated"
    && Value(response, "is_person_female_binding").GetBoolean()
    && !response.GetProperty("calibrated").GetBoolean()
    && !response.GetProperty("eligible_for_manifest").GetBoolean(),
    "FM27 portrait record reads DynamicNumber UniqueId, Regenerated=true and IsPersonFemale=true");

// Real player control with >2B UniqueId preserves explicit false on Regenerated & IsPersonFemale.
(header, name) = Profile();
var realHighId = PortraitRecord(new TypedValue(2_000_000_303), Flag(false), Flag(false));
Inbox.Tree.RootNode = new IReadOnlyNode
{
    FirstChild = Chain(new TypedValue(realHighId), "report_root_02",
        "PlayerReportHeaderRemapperB", "newgen-portrait-source2", "person-portrait1", "personBind")
};
scopedPerson = Call(null).GetProperty("person").GetString();
response = Call(scopedPerson);
Assert(GetStatus(response) == "subject_bound"
    && Value(response, "candidate_graphic_id").GetUInt32() == 2_000_000_303u
    && Value(response, "is_newgen_binding").ValueKind == JsonValueKind.False
    && Value(response, "is_person_female_binding").ValueKind == JsonValueKind.False,
    "real player with >2B UniqueId yields explicit Regenerated=false and IsPersonFemale=false");

// PortalScreen subtrees are explicitly excluded even if they contain a PlayerReportHeaderRemapper branch.
(header, name) = Profile();
Inbox.Tree.RootNode = new IReadOnlyNode
{
    FirstChild = Chain(new TypedValue(portalBg), "PortalScreen42",
        "PlayerReportHeaderRemapperA", "newgen-portrait-source2", "person-portrait1", "personBind")
};
Assert(GetStatus(Call(null)) == "person_binding_unavailable",
    "PortalScreen subtree is explicitly skipped even with PlayerReportHeaderRemapper descendant");

// Duplicate PlayerReportHeaderRemapper personBind records (even if second is null) fail closed as ambiguous.
(header, name) = Profile();
var dupA = Chain(new TypedValue(realHighId), "report_root_02",
    "PlayerReportHeaderRemapperA", "newgen-portrait-source2", "person-portrait1", "personBind");
var dupB = Chain(null, "report_root_03",
    "PlayerReportHeaderRemapperB", "newgen-portrait-source2", "person-portrait1", "personBind");
dupA.NextSibling = dupB;
Inbox.Tree.RootNode = new IReadOnlyNode { FirstChild = dupA };
Assert(GetStatus(Call(null)) == "person_binding_ambiguous",
    "two PlayerReportHeaderRemapper portrait records fail closed as ambiguous");

// Null or non-Record personBind value fails closed as person_binding_unavailable.
foreach (var badLeaf in new[] { null, new TypedValue("not-a-record") })
{
    (header, name) = Profile();
    Inbox.Tree.RootNode = new IReadOnlyNode
    {
        FirstChild = Chain(badLeaf, "report_root_bad_leaf",
            "PlayerReportHeaderRemapperA", "newgen-portrait-source2", "person-portrait1", "personBind")
    };
    Assert(GetStatus(Call(null)) == "person_binding_unavailable",
        "null or non-Record personBind fails closed");
}

// Non-boolean Regenerated & mismatched declared type rejected; System.Object declared bool accepted.
(header, name) = Profile();
var objAndMismatch = PortraitRecord(
    new TypedValue(42_001),
    new TypedValue(true, "System.Object"),
    new TypedValue(false, "System.String"));
Inbox.Tree.RootNode = new IReadOnlyNode
{
    FirstChild = Chain(new TypedValue(objAndMismatch), "report_root_04",
        "PlayerReportHeaderRemapperA", "newgen-portrait-source2", "person-portrait1", "personBind")
};
scopedPerson = Call(null).GetProperty("person").GetString();
response = Call(scopedPerson);
Assert(Value(response, "is_newgen_binding").GetBoolean()
    && response.GetProperty("is_person_female_binding").GetProperty("status").GetString() == "wrong_type_or_value"
    && Value(response, "is_person_female_binding").ValueKind == JsonValueKind.Null,
    "System.Object declared bool is accepted while mismatched declared type is rejected");

// Portrait record with objectID only (missing UniqueId) fails closed.
(header, name) = Profile();
Inbox.Names[20] = "objectID";
Inbox.Names[21] = "Regenerated";
var objectIdOnly = new Record();
objectIdOnly.Add(20, new TypedValue(42_002));
objectIdOnly.Add(21, Flag(true));
Inbox.Tree.RootNode = new IReadOnlyNode
{
    FirstChild = Chain(new TypedValue(objectIdOnly), "report_root_05",
        "PlayerReportHeaderRemapperA", "newgen-portrait-source2", "person-portrait1", "personBind")
};
Assert(GetStatus(Call(null)) == "person_binding_unavailable",
    "portrait record with objectID only and missing UniqueId fails closed");

// Invalid DynamicNumber strings fail closed.
foreach (var badDyn in new[] { "0", "-1", " 42", "4294967296", "abc", "" })
{
    (header, name) = Profile();
    var badUidRec = PortraitRecord(DynNumber(badDyn), Flag(true), Flag(false));
    Inbox.Tree.RootNode = new IReadOnlyNode
    {
        FirstChild = Chain(new TypedValue(badUidRec), "report_root_dyn",
            "PlayerReportHeaderRemapperA", "newgen-portrait-source2", "person-portrait1", "personBind")
    };
    Assert(GetStatus(Call(null)) == "person_binding_unavailable",
        $"invalid DynamicNumber '{badDyn}' fails closed");
}

// Portrait record exceeding MaxProperties (65 keys) fails closed with binding_budget_exceeded.
(header, name) = Profile();
var hugeRec = new Record();
for (uint k = 0; k < 65; k++)
{
    Inbox.Names[100 + k] = k == 0 ? "UniqueId" : $"Extra{k}";
    hugeRec.Add(100 + k, new TypedValue(42_003));
}
Inbox.Tree.RootNode = new IReadOnlyNode
{
    FirstChild = Chain(new TypedValue(hugeRec), "report_root_huge",
        "PlayerReportHeaderRemapperA", "newgen-portrait-source2", "person-portrait1", "personBind")
};
Assert(GetStatus(Call(null)) == "binding_budget_exceeded",
    "portrait record past MaxProperties budget fails closed");

// Exceeding MaxTreeNodes returns binding_budget_exceeded.
(header, name) = Profile();
IReadOnlyNode tail = null;
for (var i = 0; i < 40005; i++)
    tail = new IReadOnlyNode { Name = "n", NextSibling = tail };
Inbox.Tree.RootNode = new IReadOnlyNode { FirstChild = tail };
Assert(GetStatus(Call(null)) == "binding_budget_exceeded",
    "bindings tree walk past budget fails closed with binding_budget_exceeded");
