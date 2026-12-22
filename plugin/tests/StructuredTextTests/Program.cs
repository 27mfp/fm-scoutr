using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using FmAgent;

// Unit tests for StructuredText.Unpack. The first three inputs are the person-name values
// observed in BepInEx/LogOutput.log (the "…" is the log's own elision of the base64 blob).

var blobNotBaaaac = Convert.ToBase64String(Encoding.Unicode.GetBytes("Juan Mesa"));
var headerOnly = Convert.ToBase64String(new byte[] { 0x04, 0x00, 0x00, 0x00, 0x20, 0x00 });

var cases = new List<(string Name, string Input, string Expected)>
{
    ("log value 1: Ricardo De Alberto",
        "\u0001BAAAACAxMTEBIg…QWxiZXJ0bw==\u0002Ricardo De Alberto",
        "Ricardo De Alberto"),
    ("log value 2: Juan Mesa",
        "\u0001BAAAAC…\u0002Juan Mesa",
        "Juan Mesa"),
    ("log value 3: Adriana Mairos",
        "\u0001BAAAAC…\u0002Adriana Mairos",
        "Adriana Mairos"),
    ("the game's current name value, with a closing marker",
        "\u0001BAAAACAxMTEBIgMgMDExHAAAAGRpdUdkPwsAZmVyZNKqAAFwV3NkAQMAZnYxYgEDAFljT08BAwA=\u0002Adriana Mairos\u0001",
        "Adriana Mairos"),
    ("leading and trailing markers only",
        "\u0001\u0002Juan Mesa\u0001\u0001",
        "Juan Mesa"),
    ("plain job text is untouched",
        "Treinador Adjunto Principal",
        "Treinador Adjunto Principal"),
    ("empty tail decodes the UTF-16 blob",
        "\u0001" + BlobOf("Ricardo De Alberto") + "\u0002",
        "Ricardo De Alberto"),
    // Policy: a value that carries markers never leaks them. When the only segment is not a
    // decodable blob, the cleaned segment is returned rather than the raw marker-laden value.
    ("empty tail, segment not a BAAAAC blob returns the clean segment",
        "\u0001" + blobNotBaaaac + "\u0002",
        blobNotBaaaac),
    ("empty tail, segment not base64 returns the clean segment",
        "\u0001not base64!\u0002",
        "not base64!"),
    ("empty tail, blob decodes to nothing keeps raw",
        "\u0001" + headerOnly + "\u0002",
        "\u0001" + headerOnly + "\u0002"),
    ("no markers returns the text",
        "08:53",
        "08:53"),
    ("empty value is kept",
        "",
        ""),
    ("whitespace-only value is kept",
        "   ",
        "   "),
    ("null stays null",
        null,
        null),
    ("zero-width characters are removed",
        "Ricardo\u200b De\u200c Alberto\ufeff",
        "Ricardo De Alberto"),
    ("the stated rule keeps the segment after the last control character",
        "\u0001a\u0002T1\u0001b\u0002T2",
        "T2"),
};

var failures = 0;
if (!BlobOf("x").StartsWith("BAAAAC", StringComparison.Ordinal))
{
    failures++;
    Console.WriteLine("FAIL  fixture: BlobOf must start with BAAAAC, got " + BlobOf("x"));
}
else
{
    Console.WriteLine("ok    fixture: BlobOf starts with BAAAAC");
}

foreach (var test in cases)
{
    string actual;
    try
    {
        actual = StructuredText.Unpack(test.Input);
    }
    catch (Exception error)
    {
        failures++;
        Console.WriteLine("FAIL  " + test.Name + ": threw " + error.GetType().Name + ": " + error.Message);
        continue;
    }

    if (!string.Equals(actual, test.Expected, StringComparison.Ordinal))
    {
        failures++;
        Console.WriteLine("FAIL  " + test.Name + "\n      expected: " + Show(test.Expected) + "\n      actual:   " + Show(actual));
    }
    else
    {
        Console.WriteLine("ok    " + test.Name);
    }
}

// PointerPath: the geometry of a synthetic click or drag.
var helperChecks = 0;
void Check(string name, bool ok)
{
    helperChecks++;
    if (!ok) failures++;
    Console.WriteLine((ok ? "ok    " : "FAIL  ") + name);
}
var centre = PointerPath.Centre(10f, 20f, 100f, 40f);
Check("centre of a world bound", centre == (60f, 40f));
var moves = PointerPath.Moves((0f, 0f), (100f, 50f), 4);
Check("a drag takes the asked number of moves", moves.Count == 4);
Check("the moves are evenly spaced", moves[0] == (25f, 12.5f) && moves[1] == (50f, 25f));
Check("the last move lands exactly on the target", moves[3] == (100f, 50f));
Check("one step goes straight to the target", PointerPath.Moves((1f, 1f), (9f, 9f), 1)[0] == (9f, 9f));
var refused = 0;
foreach (var bad in new[] { 0, -1, PointerPath.MaxSteps + 1 })
{
    try { PointerPath.Moves((0f, 0f), (1f, 1f), bad); }
    catch (ArgumentException) { refused++; }
}
Check("a step count out of range is refused", refused == 3);

// 800 fps: 600 frames do not consume even one second of the 10-second watchdog.
const long deadline = 10000;
Check("inbox work survives its 600th fast frame",
    Enumerable.Range(1, 600).All(frame => !InboxWatchdog.Expired(false, frame * 1000L / 800, deadline)));
Check("inbox collection runs at deadline and expires after it",
    !InboxWatchdog.Expired(false, deadline, deadline) && InboxWatchdog.Expired(false, deadline + 1, deadline));
Check("inbox result assembly completes after the deadline",
    !InboxWatchdog.Expired(true, deadline + 1, deadline));

// DiscoveryOptions: option parsing, clamping and filter matching for Wave A bridge ops (#404).
var dumpDefault = DiscoveryOptions.DumpUi.Parse(null);
Check("dump_ui defaults are backwards-compatible",
    dumpDefault.Under == null
    && dumpDefault.MaxDepth == 16
    && dumpDefault.MaxNodes == 2500);
var dumpEmpty = DiscoveryOptions.DumpUi.Parse("{}");
Check("dump_ui empty object uses defaults",
    dumpEmpty.Under == null && dumpEmpty.MaxDepth == 16 && dumpEmpty.MaxNodes == 2500);
var dumpClampedLow = DiscoveryOptions.DumpUi.Parse("{\"under\": \"  TacticsPanel  \", \"max_depth\": 0, \"max_nodes\": 10}");
Check("dump_ui clamps low bounds and trims under",
    dumpClampedLow.Under == "TacticsPanel" && dumpClampedLow.MaxDepth == 1 && dumpClampedLow.MaxNodes == 100);
var dumpClampedHigh = DiscoveryOptions.DumpUi.Parse("{\"under\": \"   \", \"max_depth\": 99, \"max_nodes\": 99999}");
Check("dump_ui clamps high bounds and drops blank under",
    dumpClampedHigh.Under == null && dumpClampedHigh.MaxDepth == 32 && dumpClampedHigh.MaxNodes == 10000);
Check("dump_ui IsElementPath accepts valid element paths",
    DiscoveryOptions.DumpUi.IsElementPath("0")
    && DiscoveryOptions.DumpUi.IsElementPath("0/1/2")
    && DiscoveryOptions.DumpUi.IsElementPath("0/h0/2"));
Check("dump_ui IsElementPath rejects names and malformed paths",
    !DiscoveryOptions.DumpUi.IsElementPath("TacticsPanel")
    && !DiscoveryOptions.DumpUi.IsElementPath("0/-1")
    && !DiscoveryOptions.DumpUi.IsElementPath("0/h")
    && !DiscoveryOptions.DumpUi.IsElementPath("0/")
    && !DiscoveryOptions.DumpUi.IsElementPath(""));
var dumpBadJson = false;
try { DiscoveryOptions.DumpUi.Parse("[]"); } catch (ArgumentException) { dumpBadJson = true; }
Check("dump_ui rejects non-object JSON", dumpBadJson);

var subtabsDefault = DiscoveryOptions.Subtabs.Parse(null);
Check("list_subtabs defaults cover all scopes with limit 1000",
    subtabsDefault.Scope == "all" && subtabsDefault.Filter == null && subtabsDefault.Limit == 1000
    && subtabsDefault.Includes("current") && subtabsDefault.Includes("bookmarks"));
var subtabsScoped = DiscoveryOptions.Subtabs.Parse("{\"scope\": \"Main_Tabs\", \"filter\": \" tactics \", \"limit\": 5000}");
Check("list_subtabs normalizes scope, trims filter and clamps limit",
    subtabsScoped.Scope == "main_tabs" && subtabsScoped.Filter == "tactics" && subtabsScoped.Limit == 2000
    && subtabsScoped.Includes("main_tabs") && !subtabsScoped.Includes("bookmarks"));
var subtabsBadScope = false;
try { DiscoveryOptions.Subtabs.Parse("{\"scope\": \"bogus\"}"); } catch (ArgumentException) { subtabsBadScope = true; }
Check("list_subtabs rejects unknown scope", subtabsBadScope);

var boundDefault = DiscoveryOptions.BoundReferences.Parse(null);
Check("bound_reference_fields defaults",
    boundDefault.TypeFilter == null && boundDefault.Under == null && boundDefault.Limit == 500);
var boundOpts = DiscoveryOptions.BoundReferences.Parse("{\"type\": \"Tactic\", \"under\": \"0/1/2\", \"limit\": 0}");
Check("bound_reference_fields parses filters and clamps low limit",
    boundOpts.TypeFilter == "Tactic" && boundOpts.Under == "0/1/2" && boundOpts.Limit == 1);
Check("bound_reference_fields type/path matchers are case-insensitive substrings",
    DiscoveryOptions.BoundReferences.MatchesType("FM.UI.TeamTacticReference", "tactic")
    && !DiscoveryOptions.BoundReferences.MatchesType("FM.UI.ClubReference", "tactic")
    && DiscoveryOptions.BoundReferences.MatchesBindingPath("TacticsPanel.TeamTactic", "tacticspanel")
    && !DiscoveryOptions.BoundReferences.MatchesBindingPath("", "tacticspanel")
    && DiscoveryOptions.MatchesAny("guid-1", null, "prefix-GUID-1-suffix")
    && !DiscoveryOptions.MatchesAny("missing", "alpha", "beta"));

Console.WriteLine();
Console.WriteLine(failures == 0 ? "all " + (cases.Count + 1 + helperChecks) + " checks passed" : failures + " check(s) failed");
return failures == 0 ? 0 : 1;

static string BlobOf(string text)
{
    var header = new byte[] { 0x04, 0x00, 0x00, 0x00, 0x20, 0x00 };
    return Convert.ToBase64String(header.Concat(Encoding.Unicode.GetBytes(text)).ToArray());
}

static string Show(string value) =>
    value == null ? "<null>" : "\"" + value.Replace("\u0001", "\\u0001").Replace("\u0002", "\\u0002") + "\"";