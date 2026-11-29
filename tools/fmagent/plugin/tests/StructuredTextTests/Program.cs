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

Console.WriteLine();
Console.WriteLine(failures == 0 ? "all " + (cases.Count + 1) + " checks passed" : failures + " check(s) failed");
return failures == 0 ? 0 : 1;

static string BlobOf(string text)
{
    var header = new byte[] { 0x04, 0x00, 0x00, 0x00, 0x20, 0x00 };
    return Convert.ToBase64String(header.Concat(Encoding.Unicode.GetBytes(text)).ToArray());
}

static string Show(string value) =>
    value == null ? "<null>" : "\"" + value.Replace("\u0001", "\\u0001").Replace("\u0002", "\\u0002") + "\"";