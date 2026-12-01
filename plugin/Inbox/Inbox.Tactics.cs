// A partial of the Inbox class, whose inbox reader is ported from MadDogFG/fm27-assistant-mcp (MIT); see THIRD_PARTY_NOTICES.md.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Reflection;
using System.Text;
using System.Threading.Tasks;
using Il2CppInterop.Runtime;
using Il2CppInterop.Runtime.InteropTypes;
using SI.Bindable;
using SI.Bindable.Reference.Core;
using SI.Core;
using SI.Interop;

namespace FmAgent;

internal static partial class Inbox
{
    // ---------------------------------------------------------- tactics walk

    /// <summary>The schema's formation names and this build's Formation enum members.</summary>
    private static int? FormationFromSchema(string value) => value switch
    {
        "4-4-2" => (int)FM.UI.Formation.Formation442,
        "4-4-1-1" => (int)FM.UI.Formation.Formation4411,
        "4-2-3-1" => (int)FM.UI.Formation.Formation4231Wide,
        "4-3-3" => (int)FM.UI.Formation.Formation433DMWide,
        "4-1-4-1" => (int)FM.UI.Formation.Formation4141DM,
        "4-1-2-1-2" => (int)FM.UI.Formation.Formation442DiamondNarrow,
        "4-3-1-2" => (int)FM.UI.Formation.Formation4312Narrow,
        "3-5-2" => (int)FM.UI.Formation.Formation352,
        "3-4-3" => (int)FM.UI.Formation.Formation343,
        "3-1-4-2" => (int)FM.UI.Formation.Formation3142DM,
        "5-3-2" => (int)FM.UI.Formation.Formation532WB,
        "5-2-1-2" => (int)FM.UI.Formation.Formation5212WB,
        _ => null,
    };

    /// <summary>The schema's mentality names and this build's TacticMentalities members.</summary>
    private static int? MentalityFromSchema(string value) => value switch
    {
        "very_defensive" => (int)FM.UI.TacticMentalities.VeryDefensive,
        "defensive" => (int)FM.UI.TacticMentalities.Defensive,
        "cautious" => (int)FM.UI.TacticMentalities.Cautious,
        "balanced" => (int)FM.UI.TacticMentalities.Balanced,
        "positive" => (int)FM.UI.TacticMentalities.Positive,
        "attacking" => (int)FM.UI.TacticMentalities.Attacking,
        "very_attacking" => (int)FM.UI.TacticMentalities.VeryAttacking,
        _ => null,
    };

    private const int TacticsVerifyWindowMs = 1500; // one quiet read-back ends the verify honestly

    private static void LogTactics(string message)
    {
        try { Plugin.Instance?.Log.LogInfo("[FmAgent] tactics: " + message); } catch { }
    }

    private static bool TacticsSourceStep(Job job)
    {
        if (job.TacticsSourceTried)
        {
            return false; // waiting never happens here: the source is one call
        }
        job.TacticsSourceTried = true;
        job.Budget--;
        try
        {
            var tactic = FM.UI.TacticReference.GetInstance();
            if (tactic == null)
            {
                return TacticsFail(job,
                    "no TacticReference instance is bound: is the tactics screen or the game world open?");
            }
            job.TacticsCursor = tactic.TryCast<Il2CppSystem.Object>();
            LogTactics("source ready");
            job.Step = Step.TacticsWrite;
            return true;
        }
        catch (Exception error)
        {
            return TacticsFail(job, "resolving the tactic instance failed: " + Plugin.Describe(error));
        }
    }

    private static bool TacticsWriteStep(Job job)
    {
        if (job.TacticsWriteCursor >= job.TacticWrites.Count)
        {
            // All fields answered, each read back directly (TryGetValue — no channels, no
            // timing). The reply says verified per field and never claims more.
            job.Reply = BuildTacticsReply(job);
            job.ReplyError = null;
            job.Step = Step.Cleanup;
            return true;
        }

        job.Budget--;
        var row = (Dictionary<string, object>)job.TacticWrites[job.TacticsWriteCursor];
        var property = (string)row["property"];
        var value = (string)row["value"];

        int? enumValue = (string)row["field"] switch
        {
            "formation" => FormationFromSchema(value),
            "mentality" => MentalityFromSchema(value),
            "pressing_intensity" => null,
            "passing_directness" => null,
            "tempo" => null,
            _ => null,
        };
        if (enumValue == null)
        {
            row["note"] = (string)row["field"] switch
            {
                "pressing_intensity" => "not mapped yet: the game's PressingTrigger carries a value " +
                                        "vocabulary this build has not observed, so no write is attempted",
                "passing_directness" => "the property exists but the value vocabulary is not mapped yet",
                "tempo" => "no Tempo property was discovered on the tactic reference (issue #20)",
                _ => "the value is not one the mapping covers",
            };
            job.TacticsWriteCursor++;
            return true;
        }

        var field = new Field { Key = property, Kind = FieldKind.Value };
        var ownId = SourcePropertyId(job.TacticsCursor, property);
        if (ownId.HasValue)
        {
            field.Id = ownId.Value;
        }
        else if (!TryProperty(field))
        {
            row["note"] = "the property is not registered";
            job.TacticsWriteCursor++;
            return true;
        }
        try
        {
            if (!ReferenceAccepts(job.TacticsCursor, field.Id))
            {
                row["note"] = "the tactic does not accept the property";
                job.TacticsWriteCursor++;
                return true;
            }
            var reference = ReferenceOfCursor(job.TacticsCursor);
            if (reference == null)
            {
                row["note"] = "the tactic instance is not an interop reference";
                job.TacticsWriteCursor++;
                return true;
            }
            reference.SetValue(field.Id, enumValue.Value);
            row["written"] = enumValue.Value;
            if (reference.TryGetValue(field.Id, out var readback))
            {
                row["readback"] = readback;
                row["verified"] = readback == enumValue.Value;
            }
            else
            {
                row["verified"] = false;
                row["note"] = "the game returned no value for the read-back (TryGetValue false)";
            }
            LogTactics(property + " written as " + enumValue.Value + ", read back " + readback);
        }
        catch (Exception error)
        {
            row["note"] = "SetValue failed: " + Plugin.Describe(error);
        }
        job.TacticsWriteCursor++;
        return true;
    }

    private static bool ReferenceAccepts(Il2CppSystem.Object source, uint id)
    {
        try
        {
            var reference = source?.TryCast<SI.Interop.InteropReference>();
            return reference != null && reference.AcceptsProperty(id);
        }
        catch
        {
            return true; // the accept check is a courtesy; SetValue itself will fail honestly
        }
    }

    private static SI.Interop.InteropReference ReferenceOfCursor(Il2CppSystem.Object source) =>
        source?.TryCast<SI.Interop.InteropReference>();

    private static string ReadbackText(TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        try { return value.AsString(); } catch { return null; }
    }

    private static bool TacticsFail(Job job, string reason)
    {
        foreach (var row in job.TacticWrites)
        {
            var entry = (Dictionary<string, object>)row;
            if (entry["note"] == null)
            {
                entry["note"] = reason;
            }
        }
        job.Reply = BuildTacticsReply(job);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    private static Dictionary<string, object> BuildTacticsReply(Job job)
    {
        var verified = true;
        var wrote = false;
        foreach (var row in job.TacticWrites)
        {
            var entry = (Dictionary<string, object>)row;
            if (entry["written"] != null)
            {
                wrote = true;
                if (entry["verified"] is not true)
                {
                    verified = false;
                    entry["note"] = "the write ran, but the read-back channel does not deliver " +
                                    "without the tactics screen bound, so it stays unverified";
                }
            }
        }
        return new Dictionary<string, object>
        {
            ["writes"] = new List<object>(job.TacticWrites),
            ["verified"] = wrote && verified,
        };
    }

    /// <summary>True when at least one write happened and every written field read back equal.</summary>
    private static bool TacticWritesVerified(Job job)
    {
        var wrote = false;
        foreach (var row in job.TacticWrites)
        {
            var entry = (Dictionary<string, object>)row;
            if (entry["written"] != null)
            {
                wrote = true;
                if (entry["verified"] is not true)
                {
                    return false;
                }
            }
        }
        return wrote;
    }
}
