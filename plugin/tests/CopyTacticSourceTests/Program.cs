using System;
using System.Text.Json;
using System.Text.Json.Nodes;
using FmAgent;
using SI.UI;
using UnityEngine.UIElements;

static void Check(bool yes, string label)
{
    if (!yes) throw new Exception(label);
    Console.WriteLine("ok: " + label);
}
static JsonElement Call(JsonObject request) => JsonSerializer.SerializeToElement(UiControl.PressCopyTacticSource(request));

var en = new UiFixture();
var probe = Call(new JsonObject { ["id"] = 1, ["op"] = "ui_press_copy_tactic_source", ["probe"] = true });
Check(probe.GetProperty("supported").GetBoolean() && probe.GetProperty("capability").GetString() == "copy-tactic-source-v1"
    && en.Actions == 0, "positive capability probe never submits a row");
var copied = Call(en.Proof());
Check(copied.GetProperty("row_path").GetString() == en.RowPath(0)
    && copied.GetProperty("control").GetString() == "self"
    && copied.GetProperty("via").GetString() == "NavigatableVisualElement.Submit"
    && en.Rows[0].Submits == 1 && en.Rows[1].Submits == 0 && en.Nested.Submits == 0 && en.Actions == 1,
    "select name, not active slot number or row order; press only the owned native row");

var pt = new UiFixture(portuguese: true, sourceFirst: false);
pt.Rows[1].CanSubmit = false;
var submitted = Call(pt.Proof());
Check(submitted.GetProperty("row_path").GetString() == pt.RowPath(1)
    && submitted.GetProperty("via").GetString() == "NavigationSubmitEvent"
    && pt.Rows[1].ControllerSubmits == 1 && pt.Actions == 1, "PT row's own navigation submit with no ancestor fallback");

foreach (var (description, change) in new (string, Action<UiFixture, JsonObject>)[]
{
    ("wrong picker slot", (_, q) => q["active_slot"] = 1),
    ("wrong occupied set", (_, q) => q["slots"] = new JsonArray(2, 3)),
    ("recycled active name", (f, _) => f.ActiveName.Caption = "Changed name"),
    ("duplicate active name cell", (f, _) => f.AddDuplicateActiveName()),
    ("competing visible tactic picker", (f, _) => f.AddCompetingPicker()),
    ("wrong copy menu role", (f, _) => f.Primary[2].Caption = "Rename"),
    ("duplicate menu role", (f, _) => f.Primary[0].Caption = "Copy Tactic"),
    ("menu title without its typed row", (f, _) => f.Primary[2].parent.Kind = "NotDropdownRow"),
    ("changed exact source caption", (f, _) => f.Labels[0].Caption = "<b>" + f.Source + "</b>"),
    ("changed sibling exact caption", (f, _) => f.Labels[1].Caption = "Recycled sibling"),
    ("same display name in both rows", (f, q) =>
    {
        f.Labels[1].Caption = f.Source;
        ((JsonArray)q["rows"])[1]["caption"] = f.Source;
    }),
    ("foreign caption path", (f, q) => ((JsonArray)q["rows"])[0]["label_path"] = f.RowPath(1) + "/1/0/0/0/0/1"),
    ("label reparented to other row", (f, _) => f.Labels[0].Attach(f.Rows[1])),
    ("row in another View", (f, _) => f.Rows[0].Attach(new VisualElement("View", "DropTarget"))),
    ("wrong View type", (f, _) => f.View.Kind = "NotDropTarget"),
    ("wrong View ancestry", (f, _) => f.View.parent.name = "other-scroll"),
    ("wrong native row type", (f, _) => f.Rows[0].Kind = "OtherNavigatable"),
    ("disabled source", (f, _) => f.Rows[0].enabledInHierarchy = false),
    ("hidden source", (f, _) => f.Rows[0].Visible = false),
    ("replaced exact owner", (f, _) => f.Menu.name = "DifferentOverlay"),
    ("source covered", (f, _) => f.Rows[0].panel.Hit = f.Rows[1]),
    ("unknown modal in front", (_, _) => GameState.Panels.Add("GenericModalDialog")),
    ("competing floating host", (f, _) => f.AddCompetingMenu()),
    ("extra direct child", (f, _) => new VisualElement("anotherControl").Attach(f.View)),
    ("unreadable picker traversal", (_, _) => UiControl.Complete = false),
    ("no mixed-mode probe or write", (_, q) => q["probe"] = true),
})
{
    var f = new UiFixture();
    var q = f.Proof();
    change(f, q);
    var refused = false;
    try { Call(q); }
    catch (InvalidOperationException) { refused = true; }
    Check(refused && f.Actions == 0, "zero native writes: " + description);
}

var literal = new UiFixture(title: "Plan > Counter");
Check(Call(literal.Proof()).GetProperty("row_path").GetString() == literal.RowPath(0),
    "literal greater-than in the tactic title is preserved");

var tips = new UiFixture();
tips.AddTooltip();
Check(Call(tips.Proof()).GetProperty("row_path").GetString() == tips.RowPath(0) && tips.Actions == 1,
    "a passive tooltip host does not masquerade as an action menu");

internal sealed class UiFixture
{
    private const string PickerPath = "0/2";
    private const string MenuPath = "0/22";
    private const string ViewPath = "0/22/1/0/1/0/0/0/0";
    private readonly VisualElement picker;
    public string Source { get; }
    public VisualElement Menu { get; }
    public VisualElement View { get; }
    public VisualElement ActiveName { get; }
    public VisualElement[] Primary { get; } = new VisualElement[3];
    public NavigatableVisualElement[] Rows { get; } = new NavigatableVisualElement[2];
    public VisualElement[] Labels { get; } = new VisualElement[2];
    public NavigatableVisualElement Nested { get; }
    public int Actions => Rows[0].Submits + Rows[1].Submits + Rows[0].ControllerSubmits
        + Rows[1].ControllerSubmits + Nested.Submits + Nested.ControllerSubmits;
    public string RowPath(int index) => ViewPath + "/" + index;

    public UiFixture(bool portuguese = false, bool sourceFirst = true, string title = null)
    {
        UiControl.Elements.Clear();
        UiControl.Complete = true;
        GameState.Panels.Clear();
        GameState.Panels.Add("TacticalPlannerTool");
        Source = title ?? (portuguese ? "4-3-3 MD Com Extremos" : "4-3-3 DM Wide - Gegenpress");
        var root = Add("0", null, new VisualElement("Document"));
        picker = Add(PickerPath, root, new VisualElement("tactics-picker"));
        var active = Add(PickerPath + "/0", picker, new VisualElement("active"));
        var number = Add(PickerPath + "/0/0", active, new VisualElement("number"));
        var name = Add(PickerPath + "/0/1", active, new VisualElement("text-icon"));
        Add(PickerPath + "/0/0/0", number, new VisualElement("text", "SIText", "2"));
        ActiveName = Add(PickerPath + "/0/1/0", name, new VisualElement("text", "SIText", "<b>" + Source + "</b>"));
        Add(PickerPath + "/1", picker, new VisualElement("text", "SIText", "1"));
        Menu = Add(MenuPath, root, new VisualElement("FloatingElement"));
        var main = Add(MenuPath + "/0", Menu, new VisualElement());
        var names = portuguese ? new[] { "Criar Nova Táctica", "Carregar Táctica", "Copiar Táctica" }
            : new[] { "Create New Tactic", "Load Tactic", "Copy Tactic" };
        for (var i = 0; i < names.Length; i++)
        {
            var mainRowPath = MenuPath + "/0/" + i;
            var mainRow = Add(mainRowPath, main, new NavigatableVisualElement());
            Primary[i] = Add(mainRowPath + "/0", mainRow, new VisualElement("text", "SIText", names[i]));
        }
        var floating = Add(MenuPath + "/1", Menu, new VisualElement("floating-element-root"));
        var scroll = Add(MenuPath + "/1/0", floating, new VisualElement("unity-content-and-vertical-scroll-container"));
        var viewport = Add(MenuPath + "/1/0/1", scroll, new VisualElement("unity-content-viewport"));
        var content = Add(MenuPath + "/1/0/1/0", viewport, new VisualElement("unity-content-container"));
        View = Add(ViewPath, content, new VisualElement("View", "DropTarget"));
        var source = sourceFirst ? 0 : 1;
        for (var i = 0; i < 2; i++)
        {
            var path = RowPath(i);
            Rows[i] = Add(path, View, new NavigatableVisualElement());
            Labels[i] = Add(path + "/1/0/0/0/0/1", Rows[i],
                new VisualElement("text", "SIText", i == source ? "<i>" + Source + "</i>" : "Another tactic"));
            Rows[i].panel = new Panel { Hit = Labels[i] };
        }
        var nestedPath = RowPath(source) + "/1";
        Nested = Add(nestedPath, Rows[source], new NavigatableVisualElement("BindingCompetingAncestor"));
        Labels[source].Attach(Nested);
    }

    private static T Add<T>(string path, VisualElement parent, T node) where T : VisualElement
    {
        UiControl.Elements[path] = node;
        node.Attach(parent);
        return node;
    }

    public JsonObject Proof() => new()
    {
        ["id"] = 1, ["op"] = "ui_press_copy_tactic_source",
        ["picker_path"] = PickerPath, ["menu_path"] = MenuPath, ["view_path"] = ViewPath,
        ["source"] = Source, ["active_slot"] = 2, ["slots"] = new JsonArray(1, 2),
        ["rows"] = new JsonArray(RowProof(0), RowProof(1)),
    };

    private JsonObject RowProof(int i) => new()
    {
        ["path"] = RowPath(i), ["label_path"] = RowPath(i) + "/1/0/0/0/0/1", ["caption"] = Labels[i].Caption,
    };
    public void AddDuplicateActiveName() =>
        Add(PickerPath + "/0/1/1", ActiveName.parent, new VisualElement("text", "SIText", Source));
    public void AddCompetingPicker() =>
        Add("0/29", UiControl.Elements["0"], new VisualElement("tactics-picker"));
    public void AddCompetingMenu() =>
        Add("0/28/0", Add("0/28", UiControl.Elements["0"], new VisualElement("FloatingElement")),
            new NavigatableVisualElement());
    public void AddTooltip()
    {
        var host = Add("0/28", UiControl.Elements["0"], new VisualElement("FloatingElement"));
        var frame = Add("0/28/0", host, new VisualElement("Frame"));
        Add("0/28/0/0", frame, new VisualElement("TooltipLabel", "SIText", "Fixture tooltip"));
    }
}
