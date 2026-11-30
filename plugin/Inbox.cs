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

/// <summary>
/// Read-only reader for the manager's inbox, ported from the MIT upstream
/// (MadDogFG/fm27-assistant-mcp): the list is a native property channel opened on the
/// active <c>human</c> reference, and each row is a <c>FM.UI.NewsItemReference</c> whose
/// fields are further property channels keyed by row index.
///
/// The hard rule is that the game must never stall because of this class:
///  * <see cref="Tick"/> returns immediately when no job is pending (a null check only);
///  * every tick performs at most <see cref="MaxActionsPerTick"/> channel operations
///    (counted, never timed with sleeps) and never loops over rows or properties;
///  * at most <see cref="MaxOpenChannels"/> channels exist at any moment;
///  * every channel is closed before a reply is produced, on success, deadline,
///    cancellation or exception;
///  * a watchdog aborts at <see cref="JobTimeoutMs"/> or <see cref="MaxFrames"/> frames and
///    the page is returned with <c>"partial": true</c>;
///  * the game's own <c>Bindings.Update()</c> is never called: callbacks arrive from the
///    game's update loop and only a read of our own private subscription nodes happens.
/// </summary>
internal static class Inbox
{
    // Per-frame and lifetime budgets. These are deliberately small and counted, not timed:
    // a "counted" budget cannot be fooled by a fast or slow frame, and it never sleeps.
    private const int MaxActionsPerTick = 8;    // channel open/close/read units per Update
    // Hard wall-clock bound. One channel open can cost a few milliseconds, so counting actions
    // alone let a tick reach 23 ms on a transition; the frame budget is what matters.
    private const long MaxMillisecondsPerTick = 4;
    private const int MaxOpenChannels = 12;     // hard cap on channels we may hold at once
    private const int ChunkSize = 8;            // fields opened per chunk (keeps the cap)
    private const int MaxMessages = 200;
    private const int MaxValueProperties = 8;  // named channels per club_values call (cap 12 total)
    private const int ValuesTimeoutMs = 4000;  // a named value that never arrives is reported, not awaited forever
    private const int MaxProperties = 100;
    private const int MaxSenderFields = 12;     // name+job candidates opened per sender
    private const int MaxTextChars = 500;
    private const int MaxBodyChars = 4000;      // inbox_message body cap
    private const int MaxAttachments = 5;       // inbox_message attachment cap

    // The action record's numeric identifier key, observed in the upstream client
    // (NewsCommands.cs). A record is a property-keyed map, so this is just a key.
    private const uint ActionIdKey = 0x37755247;

    private static readonly string[] ActionBuckets =
    {
        "RequiredActions", "OptionalActions", "AdviceActions", "ExitActions",
    };

    // The news-reply chain, opened one link at a time from the row:
    //   row -> "SpeakTo" -> "Actions" -> "PrimaryNpcWithActions" -> "Actions"
    //       -> "RequiredActions" (the bucket of offered responses).
    private static readonly string[] OptionLinks =
    {
        "Actions", "PrimaryNpcWithActions", "Actions", "RequiredActions",
    };

    // The board chain, opened one link at a time from the manager:
    //   human -> "Club" -> FM.UI.ClubReference -> "BoardRequests" (the list of offered requests).
    // The names come from the game itself (reference_fields, issue #17); nothing is guessed.
    private static readonly string[] BoardLinks =
    {
        "Club", "BoardRequests",
    };

    // The fields a board request carries (reference_fields, issue #17), read as record keys.
    private static readonly string[] BoardEntryFields =
    {
        "Name", "StartDate", "EndDate", "Status", "Outcome",
    };

    // The response record's flags/fields, all read through the live property registry.
    private const string ActionTitleField = "ActionTitle";
    private const string ActionResponseIdField = "ActionResponseId";
    private const string ActionResponseValueField = "ActionResponseValue";
    private const string ActionEventField = "Event";
    // The payload the native event 27 consumes (upstream NewsCommands.Prepare).
    private const uint ActionResponseIdKey = 0x7a637056;
    private const uint ActionResponseValueKey = 0x73663370;
    private const string NewsActionField = "NewsAction";
    private const string DynamicCardIdField = "DynamicCardId";
    private const string ConfirmationDialogField = "ConfirmationDialogData";
    private const string OkDialogField = "OKDialogData";
    private const string IsDisabledField = "IsDisabled";
    private const string IsSimpleButtonField = "IsSimpleButton";
    private const string IsPopupButtonField = "IsPopupButton";
    private const string IsExitButtonField = "IsExitButton";
    private const string IsContinueMatchFlowButtonField = "IsContinueMatchFlowButton";
    private const string IsOpenPanelActionField = "IsOpenPanelAction";

    // A silent news reply is protocol event 27 (upstream NewsCommands.Offered).
    private const string SilentNewsReplyEvent = "27";

    // Property names used for one attachment (same names as the message itself).
    private static readonly string[] AttachmentFields =
    {
        "ManagerTaskTitle", "DynamicTitle", "NewsTitleString",
        "NewsFirstBubbleSpeechString", "NewsBodyString",
    };

    private const int ChunkTimeoutMs = 1500;    // wait for a chunk's callbacks
    private const int LinkTimeoutMs = 1500;     // wait for one chained reply reference
    private const int ColdGraceMs = 400;        // never-delivered fields get less patience
    private const int TeamTimeoutMs = 1200;
    private const int ListTimeoutMs = 4000;
    private const int StallTimeoutMs = 6000;    // unmaterialised rows end the page as partial
    private const int JobTimeoutMs = 10000;     // watchdog
    private const int MaxFrames = 600;
    private const long StaleJobMilliseconds = 15000;          // watchdog

    private const int MaxWalkNodes = 2048;      // one-time bounded fallback when finding human
    private const int MaxWalkDepth = 32;

    private static readonly string SessionId = Guid.NewGuid().ToString("N");
    private static readonly Dictionary<string, uint> PropertyIdsByName = new(StringComparer.Ordinal);
    private static readonly Dictionary<uint, string> PropertyNamesById = new();
    private static readonly Dictionary<string, uint> PropertyIdCache = new(StringComparer.Ordinal);
    private static readonly Dictionary<string, string[]> ContextCache = new(StringComparer.Ordinal);
    private static readonly Dictionary<ulong, Channel> Channels = new();

    private static Bindings _bindings;
    private static PropertyIdentifierSet _registry;
    private static Bindings.ValueChangedCallback _callback;
    private static ulong _nextRoot;
    private static ulong _humanKey;             // cached "Human" binding node key
    private static bool _teardownFailureLogged;
    private static Job _job;

    private enum FieldKind
    {
        Value,       // a row field, reported in the message object
        SenderName,  // candidate property for the sender's display name
        SenderJob,   // candidate property for the sender's job
    }

    private enum Mode
    {
        List,
        Fields,
        Options,
        Respond,
        Board,
        Values,
        Tactics,
        SlotSet,
        Lineup,
        LineupSet,
    }

    private enum Step
    {
        Start,
        Team,
        List,
        Unread,
        Rows,
        Senders,
        Build,
        Cleanup,
        // inbox_options: resolve the row, read its state, walk the reply chain one link
        // per budgeted action, then read the offered records.
        OptionsRow,
        OptionsMeta,
        OptionsChain,
        OptionsBuild,
        // inbox_respond: the chosen option was sent; re-read the row's state on fresh channels.
        OptionsVerify,
        // board_requests: the club chain, one channel per link, then the entries read a few
        // per tick as records.
        BoardChain,
        BoardBuild,
        // club_values: the same club link, then one named-value channel at a time.
        ValuesClub,
        ValuesOpen,
        ValuesCollect,
        // tactics_set: the bound TacticReference, one SetValue per field, then one
        // verification channel per written field.
        TacticsSource,
        TacticsWrite,
        SlotSetIdentity,
        SlotSetWalk,
        SlotSetWrite,
        TacticsVerify,
        // lineup_read: the bound TacticReference's slot lists, one property channel at a
        // time, then the single-value slot properties read directly.
        LineupSource,
        LineupLists,
        LineupScalars,
        LineupPitch,
        // lineup_set: the picked player and the selected slot, the channel the slot's Player
        // is delivered on (its key is the write's key), then the write and its read-back.
        LineupSetSlot,
        LineupSetChannel,
        LineupSetWrite,
        LineupSetVerify,
    }

    /// <summary>One private root node plus its bound property leaf.</summary>
    private sealed class Channel
    {
        public Bindings.Key Key;
        public Bindings.Key Root;
        public string Name;
        public TypedValue Value;
        public bool Ready;
        public Field Field;
        public readonly List<TypedValue> Retired = new();
    }

    private sealed class Field
    {
        public string Key;
        public uint Id;
        public FieldKind Kind;
        public int Priority;      // sender candidates: lower wins
        public bool Delivered;    // has returned a value in this request
    }

    private sealed class Row
    {
        public int Index;
        public InteropReference Reference;
        public string Identity;
        public string SenderIdentity;
        public readonly Dictionary<string, object> Values = new(StringComparer.Ordinal);
        public Dictionary<string, object> Data;
    }

    private sealed class Job
    {
        public Mode Mode;
        public bool IncludeSender;
        public bool IncludeDetail;
        public TaskCompletionSource<object> Completion;
        public long Deadline;
        public long StartedAt;
        public int Frames;
        public int Budget;
        public Step Step = Step.Start;

        public InteropReference Human;
        public InteropReference Team;
        public bool TeamTried;
        public Channel TeamChannel;
        public long TeamStartedAt;

        public Channel ListChannel;
        public int Total;
        public long ListStartedAt;

        public Channel UnreadChannel;
        public int? Unread;

        public readonly List<Field> Fields = new();   // row fields (list mode) / enumerated (fields mode)
        public int NextIndex;
        public int Index;
        public Row CurrentRow;
        public int FieldCursor;
        public long ChunkStartedAt;

        // Channels that belong to this job. Owned is everything currently open; Sweep is the
        // subset waiting to be torn down. Both are drained before the reply is produced.
        public readonly List<Channel> Owned = new();
        public readonly List<Channel> Sweep = new();
        public readonly List<Channel> Chunk = new();

        public readonly List<Row> Rows = new();
        public readonly List<object> Properties = new();

        // Sender phase (only when the request asked for it).
        public readonly List<string> PendingSenders = new();
        public readonly HashSet<string> SenderQueued = new(StringComparer.Ordinal);
        public readonly Dictionary<string, InteropReference> SenderRefs = new(StringComparer.Ordinal);
        public readonly Dictionary<string, TypedValue> SenderValues = new(StringComparer.Ordinal);
        public readonly Dictionary<string, Dictionary<string, object>> SenderCache = new(StringComparer.Ordinal);
        public List<Field> SenderFields;
        public Row SenderRow;
        public string SenderIdentity;

        // Options phase: the row, the state flags, then one chained source per link. Only
        // SpeakTo is an InteropReference; every link after it is a plain data reference.
        public InteropReference OptionTarget;
        public InteropReference OptionSpeakTo;
        public bool OptionSpeakToReady;
        public Il2CppSystem.Object OptionCursor;
        public Channel OptionPending;
        public List<Field> OptionMetaFields;
        public int OptionMetaCursor;
        public int OptionLink;
        public long OptionLinkStartedAt;
        public bool? OptionCanRespond;
        public bool? OptionResponded;
        public Il2CppSystem.Collections.Generic.List<TypedValue> OptionRows;
        public int OptionCursorIndex;
        public string OptionFailure;
        public readonly List<object> Options = new();

        // Slot set probe: the slot's identity to match, the walk queue state, the player to
        // write back, and the walk's own accounting. SlotSetNodeKey is the slot's bindings key
        // however it was learned: lineup_set stores the key its Player channel delivers under
        // (the slot object has no node under the bindings root, so no walk can find one).
        public IntPtr SlotSetPointer;
        public FM.UI.PersonReference SlotSetPlayer;
        public Bindings.Key SlotSetNodeKey;
        public bool SlotSetNodeFound;
        public int SlotSetVisited;
        public bool SlotSetWalkDone;
        public readonly Queue<IReadOnlyNode> SlotSetQueue = new();
        public int SlotSetDepth;

        // Tactics: the bound tactic instance, the writes the caller asked for, and one
        // verification channel per written field.
        public Il2CppSystem.Object TacticsCursor;
        public bool TacticsSourceTried;
        public int TacticsWriteCursor;
        public Channel TacticsPending;
        public int TacticsVerifyCursor;
        public long TacticsStartedAt;
        public readonly List<object> TacticWrites = new();

        // Lineup read: the bound tactic as a property source, the slot-list property whose
        // channel is open, the settled numbers, and the per-property reasons.
        public Il2CppSystem.Object LineupCursor;
        public string LineupTactic;
        public bool LineupSourceTried;
        public int LineupListCursor;
        public Channel LineupPending;
        public long LineupStartedAt;
        public int? LineupFilled;
        public int? LineupTotal;
        public int? LineupPlayers;
        public string LineupSourceName;
        public bool LineupSlotsVerified;
        public string LineupNote;
        public string[] LineupSlotProperties;
        public int LineupScalarCursor;
        public PitchLineup LineupPitch;
        public object LineupPitchReply;
        public readonly List<object> LineupSlots = new();
        public readonly List<object> LineupReads = new();
        public readonly Dictionary<string, object> LineupScalars = new(StringComparer.Ordinal);

        // lineup_set: the pick's player, the selected slot, the channel whose key the slot's
        // Player is delivered under, and the read-back of the write.
        public string LineupSetIdentity;
        public Il2CppSystem.Object LineupSetPerson;
        public Il2CppSystem.Object LineupSetSlot;
        public IntPtr LineupSetSlotPointer;
        public Channel LineupSetChannel;
        public long LineupSetChannelStartedAt;
        public string LineupSetBefore;
        public bool LineupSetSetRan;
        public Channel LineupSetVerifyChannel;
        public long LineupSetVerifyStartedAt;

        // Club values: the club cursor, the caller's property names, one channel per name
        // opened one action at a time, and each settled value rendered as it arrives.
        public Il2CppSystem.Object ValuesCursor;
        public readonly List<string> ValueNames = new();
        public int ValueNamesCursor;
        public Channel ValuePending;
        public readonly List<object> Values = new();
        public string ValuesClubIdentity;
        public long ValuesStartedAt;
        public bool ValuesClubTried;

        // Board walk: one pending channel per link, the settled cursor between links, and the
        // final list of entries (records or references) read a few per tick.
        public Channel BoardPending;
        public long BoardLinkStartedAt;
        public Il2CppSystem.Object BoardCursor;
        public int BoardLink;
        public Il2CppSystem.Collections.Generic.List<TypedValue> BoardRows;
        public int BoardCursorIndex;
        public string BoardFailure;
        public readonly List<object> BoardEntries = new();

        // inbox_respond only: which offered option to dispatch, and the post-dispatch re-read.
        public int OptionPick;
        public bool AcceptConfirmation;
        public bool DispatchSent;
        public long VerifyStartedAt;
        public List<Field> VerifyFields;
        public int VerifyCursor;
        public string VerifyNote;

        public long StallSince;
        public bool ForcedPartial;
        public bool LoggedRowShape;

        // Reply assembly runs a few messages per tick, never the whole page at once.
        public int ReplyCursor;
        public int ReplyCount;
        public readonly List<object> ReplyMessages = new();

        public object Reply;
        public Exception ReplyError;
    }

    // ------------------------------------------------------------------ ops

    public static Task<object> BeginList(bool includeSender, bool includeDetail) =>
        Begin(Mode.List, includeSender, includeDetail);

    public static Task<object> BeginFields(int index = 0) => Begin(Mode.Fields, false, true, index);

    /// <summary>
    /// Read-only: the responses a news message currently offers. Reports only; it never
    /// dispatches an event or writes a property.
    /// </summary>
    public static Task<object> BeginOptions(int index)
    {
        if (index < 0)
        {
            return Task.FromException<object>(
                new ArgumentException("index must be a non-negative inbox row index"));
        }
        return Begin(Mode.Options, false, false, index);
    }

    /// <summary>
    /// Writes: dispatch one offered silent news response, then re-read the message's state.
    /// This is the only inbox path that sends an event, and it is called only after the
    /// bridge has checked <c>confirm=true</c>.
    /// </summary>
    public static Task<object> BeginRespond(int index, int optionIndex, bool acceptConfirmation)
    {
        if (index < 0)
        {
            return Task.FromException<object>(
                new ArgumentException("index must be a non-negative inbox row index"));
        }
        if (optionIndex < 0)
        {
            return Task.FromException<object>(
                new ArgumentException("option_index must be a non-negative offered-option index"));
        }
        return Begin(Mode.Respond, false, false, index, optionIndex, acceptConfirmation);
    }

    /// <summary>
    /// Read-only: the board requests the manager's club currently carries, reached through the
    /// club chain. Reports only; it never sends an event or writes a property.
    /// </summary>
    public static Task<object> BeginBoard() => Begin(Mode.Board, false, false);

    /// <summary>
    /// Read-only: named property values of the manager's club, one channel per name. The names
    /// come from the caller (typically discovered through <c>reference_fields</c>); unknown
    /// names are reported, never guessed.
    /// </summary>
    public static Task<object> BeginValues(IEnumerable<string> properties)
    {
        var names = new List<string>();
        foreach (var name in properties ?? Array.Empty<string>())
        {
            var trimmed = name?.Trim();
            if (!string.IsNullOrEmpty(trimmed))
            {
                names.Add(trimmed);
            }
            if (names.Count >= MaxValueProperties)
            {
                break;
            }
        }
        if (names.Count == 0)
        {
            throw new ArgumentException("club_values needs at least one property name");
        }
        var job = BeginJob(Mode.Values, false, false);
        job.ValueNames.AddRange(names);
        return job.Completion.Task;
    }

    /// <summary>
    /// Writes the tactic fields the caller named (formation, mentality), then verifies each
    /// written property by reading it back through a channel. A field the mapping does not
    /// cover is refused with the reason; nothing is guessed.
    /// </summary>
    public static Task<object> BeginTactics(string formation, string mentality, string pressingIntensity,
        string passingDirectness, string tempo)
    {
        var job = BeginJob(Mode.Tactics, false, false);
        if (!string.IsNullOrEmpty(formation))
        {
            job.TacticWrites.Add(NewTacticWrite("formation", "Formation", formation));
        }
        if (!string.IsNullOrEmpty(mentality))
        {
            job.TacticWrites.Add(NewTacticWrite("mentality", "Mentality", mentality));
        }
        if (!string.IsNullOrEmpty(pressingIntensity))
        {
            job.TacticWrites.Add(NewTacticWrite("pressing_intensity", "PressingTrigger", pressingIntensity));
        }
        if (!string.IsNullOrEmpty(passingDirectness))
        {
            job.TacticWrites.Add(NewTacticWrite("passing_directness", "PassingDirectness", passingDirectness));
        }
        if (!string.IsNullOrEmpty(tempo))
        {
            job.TacticWrites.Add(NewTacticWrite("tempo", "Tempo", tempo));
        }
        if (job.TacticWrites.Count == 0)
        {
            throw new ArgumentException("tactics_set needs at least one field to write");
        }
        return job.Completion.Task;
    }

    private static Dictionary<string, object> NewTacticWrite(string field, string property, string value) =>
        new()
        {
            ["field"] = field,
            ["property"] = property,
            ["value"] = value,
            ["written"] = null,
            ["verified"] = null,
            ["readback"] = null,
            ["note"] = null,
        };

    /// <summary>
    /// The reference-property write probe (issue #21): find the bound selection slot's own
    /// bindings node by value identity, then Bindings.Set the SAME player reference back.
    /// The lineup cannot change; the mechanism is what gets proven.
    /// </summary>
    public static Task<object> BeginSlotSet() => BeginJob(Mode.SlotSet, false, false).Completion.Task;

    /// <summary>
    /// Read-only: how many of the bound team selection's player slots the game reports, and
    /// which player each slot holds where the property channels deliver one. Nothing is sent,
    /// set or clicked; every number in the reply comes from a value the game delivered, and a
    /// shape this build cannot count is reported as unverified instead of guessed.
    /// </summary>
    public static Task<object> BeginLineup() => BeginJob(Mode.Lineup, false, false).Completion.Task;

    /// <summary>
    /// Writes a picked player into the slot the tactics screen has selected. The player is the
    /// identity a pick delivered (the reference itself comes from <see cref="EventLog"/>), and
    /// the write goes through the bindings key the slot's own <c>Player</c> is delivered under.
    /// No key, no write: the slot object is not a node of the bindings tree, so a pointer walk
    /// cannot find one, and guessing a key is what this op refuses to do.
    /// </summary>
    public static Task<object> BeginLineupSet(string identity)
    {
        var trimmed = (identity ?? string.Empty).Trim();
        if (trimmed.Length == 0)
        {
            return Task.FromException<object>(new ArgumentException(
                "lineup_set needs the player's identity string, the one game_events reports as " +
                "value_object.record_entries[…].entries[…].identity"));
        }
        var job = BeginJob(Mode.LineupSet, false, false);
        // The job's first slice runs in the next Inbox.Tick, after this assignment.
        job.LineupSetIdentity = trimmed;
        return job.Completion.Task;
    }

    private static bool SlotSetIdentityStep(Job job)
    {
        job.Budget--;
        try
        {
            var slot = FM.UI.TacticsTeamSelectionIndexReference.GetInstance();
            if (slot == null)
            {
                throw new InvalidOperationException(
                    "no TacticsTeamSelectionIndexReference instance is bound: is the tactics screen open?");
            }
            // The bag exposes no GetPersistentIdentity; the IL2CPP pointer IS the identity:
            // the same object has the same pointer, exactly what the walk matches on.
            job.SlotSetPointer = slot.Pointer;
            job.Reply = new Dictionary<string, object> { ["slot_pointer"] = slot.Pointer.ToString("x") };
            job.Step = Step.SlotSetWalk;
            return true;
        }
        catch (Exception error)
        {
            job.ReplyError = error;
            job.Step = Step.Cleanup;
            return true;
        }
    }

    /// <summary>
    /// The bounded walk, continued one frame slice at a time: find the node whose value is the
    /// bound slot itself (identity match, not name — the name is the game's own).
    /// </summary>
    private static bool SlotSetWalkStep(Job job)
    {
        var bindings = BindingsInstance();
        if (!job.SlotSetWalkDone && job.SlotSetQueue.Count == 0 && job.SlotSetVisited == 0)
        {
            var root = bindings.RootNode;
            if (root == null)
            {
                throw new InvalidOperationException("the binding tree is unavailable");
            }
            job.SlotSetQueue.Enqueue(root);
        }

        var started = Environment.TickCount64;
        while (job.SlotSetQueue.Count > 0 && job.SlotSetVisited < MaxWalkNodes &&
               Environment.TickCount64 - started < MaxMillisecondsPerTick)
        {
            var node = job.SlotSetQueue.Dequeue();
            job.SlotSetVisited++;
            if (node == null)
            {
                continue;
            }
            string name;
            try { name = node.Name; } catch { continue; }
            if (!string.IsNullOrEmpty(name) && name.StartsWith("FmAgent", StringComparison.Ordinal))
            {
                continue;
            }

            TypedValue value = null;
            try { value = node.Value; } catch { }
            var raw = Raw(value);
            FM.UI.TacticsTeamSelectionIndexReference candidate = null;
            try { candidate = raw?.TryCast<FM.UI.TacticsTeamSelectionIndexReference>(); } catch { }
            if (candidate != null)
            {
                if (candidate.Pointer == job.SlotSetPointer)
                {
                    job.SlotSetNodeKey = node.Key;
                    job.SlotSetNodeFound = true;
                    job.SlotSetWalkDone = true;
                    break;
                }
            }

            if (job.SlotSetDepth < MaxWalkDepth)
            {
                IReadOnlyNode child;
                try { child = node.FirstChild; } catch { continue; }
                while (child != null && job.SlotSetQueue.Count < MaxWalkNodes * 2)
                {
                    job.SlotSetQueue.Enqueue(child);
                    try { child = child.NextSibling; } catch { break; }
                }
            }
        }

        if (job.SlotSetQueue.Count == 0 || job.SlotSetVisited >= MaxWalkNodes)
        {
            job.SlotSetWalkDone = true;
        }

        if (!job.SlotSetWalkDone)
        {
            return false; // the walk continues next frame slice
        }

        if (!job.SlotSetNodeFound)
        {
            job.Reply = new Dictionary<string, object>
            {
                ["slot_pointer"] = job.SlotSetPointer.ToString("x"),
                ["nodes_visited"] = job.SlotSetVisited,
                ["note"] = "the bound slot's own bindings node was not found by pointer — " +
                           "the slot may not live in this tree",
            };
            job.ReplyError = null;
            job.Step = Step.Cleanup;
            return true;
        }
        job.Step = Step.SlotSetWrite;
        return true;
    }

    private static bool SlotSetWriteStep(Job job)
    {
        job.Budget--;
        // The player to write back: the slot's own current Player, read through one channel in
        // the same tick family. For the mechanism proof the write is the SAME player, so the
        // lineup cannot change whatever the game does with it.
        try
        {
            var bindings = BindingsInstance();
            var key = job.SlotSetNodeKey;
            var slot = bindings.Get(ref key);
            var rawSlot = Raw(slot);
            var slotRef = rawSlot?.TryCast<FM.UI.TacticsTeamSelectionIndexReference>();
            if (slotRef == null)
            {
                throw new InvalidOperationException("the node no longer holds the slot");
            }
            var player = job.SlotSetPlayer;
            if (player == null)
            {
                // Read the slot's current Player through one channel open is async; for the
                // mechanism proof the Set writes the slot itself back, which is a no-op on the
                // lineup and still exercises the reference-value write path.
                job.Reply = new Dictionary<string, object>
                {
                    ["slot_pointer"] = job.SlotSetPointer.ToString("x"),
                    ["nodes_visited"] = job.SlotSetVisited,
                    ["set_ran"] = false,
                    ["note"] = "the Player reference was not captured; the mechanism probe writes " +
                               "the slot node back to itself in a follow-up pass",
                };
                job.ReplyError = null;
                job.Step = Step.Cleanup;
                return true;
            }
            bindings.Set(ref key, MakeObjectTypedValue(player), Bindings.SetFlags.Default);
            job.Reply = new Dictionary<string, object>
            {
                ["slot_pointer"] = job.SlotSetPointer.ToString("x"),
                ["nodes_visited"] = job.SlotSetVisited,
                ["set_ran"] = true,
                ["note"] = "the same player was set back; the lineup is unchanged by design",
            };
        }
        catch (Exception error)
        {
            job.Reply = new Dictionary<string, object>
            {
                ["slot_pointer"] = job.SlotSetPointer.ToString("x"),
                ["set_error"] = Plugin.Describe(error),
            };
        }
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    private static Task<object> Begin(Mode mode, bool includeSender, bool includeDetail, int index = 0,
        int optionPick = 0, bool acceptConfirmation = false) =>
        BeginJob(mode, includeSender, includeDetail, index, optionPick, acceptConfirmation).Completion.Task;

    private static Job BeginJob(Mode mode, bool includeSender, bool includeDetail, int index = 0,
        int optionPick = 0, bool acceptConfirmation = false)
    {
        Job takeOver = null;
        if (_job != null)
        {
            var stale = _job;
            var age = Environment.TickCount64 - stale.StartedAt;
            if (age < StaleJobMilliseconds)
            {
                // The socket thread turns this exception into the request's error reply, the
                // same reply the failed Task used to carry.
                throw new InvalidOperationException("another inbox request is still running");
            }
            // Bound the damage of any state we have not understood yet: expire it and take over.
            // Fail closed: the abandoned request completes with the same timeout that is in its
            // ReplyError, so an abandoned job can never be reported to the client as a success.
            var abandoned = new TimeoutException(
                "the previous inbox request was abandoned after " + age + " ms");
            try
            {
                stale.ReplyError = abandoned;
                stale.Step = Step.Cleanup;
            }
            catch { }
            try { stale.Completion.TrySetException(abandoned); } catch { }
            _job = null;
            takeOver = stale;
            try { Plugin.Instance?.Log.LogWarning("[FmAgent] abandoned a stale inbox job after " + age + " ms"); } catch { }
        }

        var job = new Job
        {
            Mode = mode,
            IncludeSender = includeSender,
            IncludeDetail = includeDetail,
            Index = index,
            Completion = new TaskCompletionSource<object>(TaskCreationOptions.RunContinuationsAsynchronously),
            Deadline = Environment.TickCount64 + JobTimeoutMs,
            StartedAt = Environment.TickCount64,
            OptionPick = optionPick,
            AcceptConfirmation = acceptConfirmation,
        };

        if (takeOver != null)
        {
            // The abandoned job never ticks again, so its channels would stay bound to the game
            // for the rest of the session. Queue them for this job's budgeted cleanup instead of
            // closing them here: Begin must not do unbounded main-thread work. Owned is a
            // superset of Sweep, so dedupe by reference and let CloseChannel, which removes a
            // channel from Sweep before tearing it down, close each one exactly once. The sweep
            // is drained before any step of the new job runs. This bounds the leak; it does not
            // preempt a blocking native call.
            try
            {
                var handed = new HashSet<Channel>();
                foreach (var channel in takeOver.Owned)
                {
                    if (channel != null && handed.Add(channel))
                    {
                        job.Sweep.Add(channel);
                    }
                }
                foreach (var channel in takeOver.Sweep)
                {
                    if (channel != null && handed.Add(channel))
                    {
                        job.Sweep.Add(channel);
                    }
                }
                takeOver.Owned.Clear();
                takeOver.Sweep.Clear();
            }
            catch { }
        }

        if (mode == Mode.List)
        {
            BuildListFields(job);
        }
        // No work here: the first slice runs in Inbox.Tick later in this same Update, so a
        // frame never gets two budgets of channel work.
        _job = job;
        return job;
    }

    /// <summary>
    /// Advances the current job by a bounded amount (or cleans up and replies).
    /// When no job is pending this is a single null check and nothing else.
    /// </summary>
    public static void Tick()
    {
        var job = _job;
        if (job == null) return;

        // Any tick that takes longer than a frame is a bug we must see, not guess at.
        var startedTick = Environment.TickCount64;
        try
        {
            TickJob(job);
        }
        catch (Exception error)
        {
            // A fault in one step must fail the request, never leave the job pending: a pending
            // job blocks every later request and looks like a frozen bridge.
            try { Abort(job, error); }
            catch (Exception abortError)
            {
                try
                {
                    job.ReplyError = abortError;
                    job.Step = Step.Cleanup;
                }
                catch { }
            }
        }
        finally
        {
            var elapsed = Environment.TickCount64 - startedTick;
            if (elapsed >= 8)
            {
                try { Plugin.Instance?.Log.LogWarning($"[FmAgent] inbox tick took {elapsed} ms (step {job.Step})"); }
                catch { }
            }
        }
    }

    private static void TickJob(Job job)
    {

        if (job.Step == Step.Cleanup)
        {
            ContinueCleanup(job);
            return;
        }

        job.Frames++;
        // The watchdog is the wall deadline (10 s); at very high frame rates the frame count
        // is not a time bound (600 frames at ~800 fps is 0.75 s, which killed legitimate
        // clock waits — the operator approved the clock-first change, issue #20). The frame
        // count stays for the slow-tick log only. Build and cleanup are bounded phases that
        // must finish to produce the reply, so the watchdog does not interrupt them.
        if (job.Step != Step.Build && Environment.TickCount64 > job.Deadline)
        {
            Abort(job, null); // watchdog: partial page with whatever was collected
            return;
        }

        job.Budget = MaxActionsPerTick;
        try
        {
            Advance(job);
        }
        catch (Exception error)
        {
            Abort(job, error);
        }
    }

    private static void Advance(Job job)
    {
        var stopAt = Environment.TickCount64 + MaxMillisecondsPerTick;
        while (job.Budget > 0 && job.Step != Step.Cleanup && Environment.TickCount64 < stopAt)
        {
            if (job.Sweep.Count > 0)
            {
                job.Budget--;
                CloseOne(job);
                continue;
            }

            bool progressed;
            switch (job.Step)
            {
                case Step.Start: progressed = StartStep(job); break;
                case Step.Team: progressed = TeamStep(job); break;
                case Step.List: progressed = ListStep(job); break;
                case Step.Unread: progressed = UnreadStep(job); break;
                case Step.Rows: progressed = RowsStep(job); break;
                case Step.Senders: progressed = SendersStep(job); break;
                case Step.Build: progressed = BuildStep(job); break;
                case Step.OptionsRow: progressed = OptionsRowStep(job); break;
                case Step.OptionsMeta: progressed = OptionsMetaStep(job); break;
                case Step.OptionsChain: progressed = OptionsChainStep(job); break;
                case Step.OptionsBuild: progressed = OptionsBuildStep(job); break;
                case Step.OptionsVerify: progressed = OptionsVerifyStep(job); break;
                case Step.BoardChain: progressed = BoardChainStep(job); break;
                case Step.BoardBuild: progressed = BoardBuildStep(job); break;
                case Step.ValuesClub: progressed = ValuesClubStep(job); break;
                case Step.ValuesOpen: progressed = ValuesOpenStep(job); break;
                case Step.ValuesCollect: progressed = ValuesCollectStep(job); break;
                case Step.TacticsSource: progressed = TacticsSourceStep(job); break;
                case Step.TacticsWrite: progressed = TacticsWriteStep(job); break;
                case Step.SlotSetIdentity: progressed = SlotSetIdentityStep(job); break;
                case Step.SlotSetWalk: progressed = SlotSetWalkStep(job); break;
                case Step.SlotSetWrite: progressed = SlotSetWriteStep(job); break;
                case Step.LineupSource: progressed = LineupSourceStep(job); break;
                case Step.LineupLists: progressed = LineupListsStep(job); break;
                case Step.LineupScalars: progressed = LineupScalarsStep(job); break;
                case Step.LineupPitch: progressed = LineupPitchStep(job, stopAt); break;
                case Step.LineupSetSlot: progressed = LineupSetSlotStep(job); break;
                case Step.LineupSetChannel: progressed = LineupSetChannelStep(job); break;
                case Step.LineupSetWrite: progressed = LineupSetWriteStep(job); break;
                case Step.LineupSetVerify: progressed = LineupSetVerifyStep(job); break;
                default: progressed = false; break;
            }
            if (!progressed)
            {
                return;
            }
        }
    }

    // ------------------------------------------------------------- job steps

    private static bool StartStep(Job job)
    {
        job.Budget--;
        if (job.Mode == Mode.Tactics)
        {
            // The tactic instance comes from the game's own registry, not from the manager's
            // bindings, so no Human is resolved here — and at the main menu there is none.
            job.Step = Step.TacticsSource;
            return true;
        }
        if (job.Mode == Mode.Lineup)
        {
            // Same source, same reason: the bound TacticReference is the read's only anchor.
            job.Step = Step.LineupSource;
            return true;
        }
        if (job.Mode == Mode.LineupSet)
        {
            // The slot and the picked player both come from the game's own registry, so no
            // manager/team context is resolved before them.
            job.Step = Step.LineupSetSlot;
            return true;
        }
        job.Human = FindHuman();
        job.Step = job.Mode switch
        {
            Mode.Board => Step.BoardChain,
            Mode.Values => Step.ValuesClub,
            Mode.SlotSet => Step.SlotSetIdentity,
            _ => Step.Team,
        };
        return true;
    }

    private static bool TeamStep(Job job)
    {
        if (!job.TeamTried)
        {
            job.TeamTried = true;
            job.Budget--;
            var field = new Field { Key = "Team", Kind = FieldKind.Value };
            if (TryProperty(field) && job.Human.AcceptsProperty(field.Id))
            {
                job.TeamChannel = TryOpenChannel(job, job.Human, field, job.Human, null);
                job.TeamStartedAt = Environment.TickCount64;
            }
            if (job.TeamChannel == null)
            {
                job.Step = Step.List;
            }
            return true;
        }

        if (job.TeamChannel != null && job.TeamChannel.Ready)
        {
            job.Team = ReferenceOf(job.TeamChannel);
            job.Step = Step.List;
            return true;
        }

        // Unemployed managers have no Team; the list itself decides whether it is required.
        if (job.TeamChannel == null || Environment.TickCount64 - job.TeamStartedAt >= TeamTimeoutMs)
        {
            if (job.TeamChannel != null)
            {
                job.Sweep.Add(job.TeamChannel);
                job.TeamChannel = null;
            }
            job.Step = Step.List;
            return true;
        }

        return false;
    }

    private static bool ListStep(Job job)
    {
        if (job.ListChannel == null)
        {
            job.Budget--;
            var field = new Field { Key = "HumanPortalFilteredMessages", Kind = FieldKind.Value };
            field.Id = PropertyId(field.Key);
            if (!job.Human.AcceptsProperty(field.Id))
            {
                throw new InvalidOperationException("the active manager does not accept HumanPortalFilteredMessages");
            }
            job.ListChannel = OpenChannel(job, job.Human, field, job.Human, job.Team);
            job.ListStartedAt = Environment.TickCount64;
            return true;
        }

        if (!job.ListChannel.Ready)
        {
            if (Environment.TickCount64 - job.ListStartedAt >= ListTimeoutMs)
            {
                throw new TimeoutException("the complete inbox was not delivered by the game");
            }
            return false;
        }

        job.Total = CurrentTotal(job);
        job.Step = job.Mode switch
        {
            Mode.List => Step.Unread,
            Mode.Fields => Step.Rows,
            _ => Step.OptionsRow,
        };
        return true;
    }

    private static bool UnreadStep(Job job)
    {
        job.Budget--;
        if (job.UnreadChannel == null)
        {
            try
            {
                var field = new Field { Key = "NumberUnreadMessages", Kind = FieldKind.Value };
                field.Id = PropertyId(field.Key);
                if (job.Human.AcceptsProperty(field.Id))
                {
                    job.UnreadChannel = TryOpenChannel(job, job.Human, field, job.Human, job.Team);
                }
            }
            catch
            {
                job.UnreadChannel = null;
            }
        }
        if (job.UnreadChannel != null && job.UnreadChannel.Ready && !job.Unread.HasValue)
        {
            job.Unread = ParseInt(job.UnreadChannel.Value);
        }
        job.Step = Step.Rows;
        return true;
    }

    // ------------------------------------------------------------------ rows

    private static bool RowsStep(Job job)
    {
        if (job.Chunk.Count > 0 && ChunkSettled(job))
        {
            CollectChunk(job);
            return true;
        }

        if (job.CurrentRow == null)
        {
            job.Budget--;
            if (job.Mode == Mode.Fields && job.Total == 0)
            {
                Finish(job, false);
                return true;
            }

            var limit = job.Mode == Mode.Fields ? 1 : Math.Min(CurrentTotal(job), MaxMessages);
            if (job.NextIndex >= limit)
            {
                if (job.Mode == Mode.List && job.IncludeSender && job.PendingSenders.Count > 0)
                {
                    job.Step = Step.Senders;
                    job.SenderRow = null;
                    job.SenderFields = null;
                    job.FieldCursor = 0;
                    job.Chunk.Clear();
                    return true;
                }
                Finish(job, false);
                return true;
            }

            if (job.Mode == Mode.Fields && job.Fields.Count == 0)
            {
                var first = RowAt(job, job.Index);
                if (first == null)
                {
                    return StallOrFinish(job);
                }
                EnumerateFields(job, first.Reference);
                if (job.Fields.Count == 0)
                {
                    Finish(job, false);
                    return true;
                }
                job.CurrentRow = first;
                job.FieldCursor = 0;
                return true;
            }

            var row = RowAt(job, job.Mode == Mode.Fields ? job.Index : job.NextIndex);
            if (row == null)
            {
                return StallOrFinish(job);
            }
            job.CurrentRow = row;
            job.FieldCursor = 0;
            job.StallSince = 0;
            return true;
        }

        if (job.Chunk.Count < ChunkSize && job.FieldCursor < job.Fields.Count)
        {
            job.Budget--;
            var field = job.Fields[job.FieldCursor++];
            if (!Accepts(job.CurrentRow.Reference, field.Id))
            {
                return true;
            }
            var channel = TryOpenChannel(job, job.CurrentRow.Reference, field, job.Human, job.Team);
            if (channel != null)
            {
                job.Chunk.Add(channel);
                if (job.Chunk.Count == 1)
                {
                    job.ChunkStartedAt = Environment.TickCount64;
                }
            }
            return true;
        }

        if (job.FieldCursor >= job.Fields.Count && job.Chunk.Count == 0)
        {
            CompleteRow(job);
            return true;
        }

        return false; // waiting for the current chunk's callbacks
    }

    /// <summary>True once the page cannot progress any further: end partial instead of hanging.</summary>
    private static bool StallOrFinish(Job job)
    {
        if (job.StallSince == 0)
        {
            job.StallSince = Environment.TickCount64;
        }
        if (Environment.TickCount64 - job.StallSince < StallTimeoutMs)
        {
            return false;
        }
        job.ForcedPartial = true;
        Finish(job, true);
        return true;
    }

    private static void CollectChunk(Job job)
    {
        foreach (var channel in job.Chunk)
        {
            if (!channel.Ready)
            {
                continue;
            }
            if (channel.Field != null)
            {
                channel.Field.Delivered = true;
            }
            Extract(job, channel);
        }
        job.Sweep.AddRange(job.Chunk);
        job.Chunk.Clear();
    }

    /// <summary>Managed-only readiness test: no native calls, no looping over the page.</summary>
    private static bool ChunkSettled(Job job, int coldGraceMs = ColdGraceMs)
    {
        var allReady = true;
        var warm = false;
        var cold = false;
        foreach (var channel in job.Chunk)
        {
            if (channel.Ready)
            {
                continue;
            }
            allReady = false;
            if (channel.Field != null && channel.Field.Delivered)
            {
                warm = true;
            }
            else
            {
                cold = true;
            }
        }
        if (allReady)
        {
            return true;
        }
        var elapsed = Environment.TickCount64 - job.ChunkStartedAt;
        if (elapsed >= ChunkTimeoutMs)
        {
            return true;
        }
        if (warm)
        {
            return false;
        }
        return cold && elapsed >= coldGraceMs;
    }

    private static void CompleteRow(Job job)
    {
        var row = job.CurrentRow;
        if (job.Mode == Mode.Fields)
        {
            job.NextIndex = 1;
        }
        else
        {
            row.Data = BuildRowData(row);
            job.Rows.Add(row);
            job.NextIndex++;
            if (job.IncludeSender && !string.IsNullOrEmpty(row.SenderIdentity) &&
                !job.SenderQueued.Contains(row.SenderIdentity))
            {
                job.SenderQueued.Add(row.SenderIdentity);
                job.PendingSenders.Add(row.SenderIdentity);
            }
        }
        job.CurrentRow = null;
        job.FieldCursor = 0;
        job.ChunkStartedAt = 0;
    }

    private static void Extract(Job job, Channel channel)
    {
        if (job.Step == Step.Senders)
        {
            ExtractSender(job, channel);
            return;
        }

        if (job.Mode == Mode.Fields)
        {
            job.Properties.Add(new Dictionary<string, object>
            {
                ["name"] = channel.Field.Key,
                ["value"] = DescribeValue(channel.Value),
            });
            return;
        }

        var row = job.CurrentRow;
        if (row == null)
        {
            return;
        }

        var key = channel.Field.Key;
        object decoded;
        switch (key)
        {
            case "NewsPersonSender":
                var sender = ReferenceOf(channel);
                decoded = null;
                if (sender != null)
                {
                    try { decoded = sender.GetPersistentIdentity(); } catch { decoded = null; }
                    if (decoded is string identity && identity.Length > 0)
                    {
                        row.SenderIdentity = identity;
                        if (!job.SenderRefs.ContainsKey(identity))
                        {
                            job.SenderRefs[identity] = sender;
                            try { job.SenderValues[identity] = TypedValue.CreateCopyFrom(channel.Value); } catch { }
                        }
                    }
                }
                break;
            case "SpeakTo":
                decoded = IdentityOf(channel.Value);
                break;
            case "AttachmentsNewsItem":
                decoded = AttachmentPresence(channel.Value);
                break;
            case "NewsItemAction":
                decoded = ParseInt(channel.Value);
                break;
            case "NewsItemHasBeenRead":
            case "NewsItemIsImportant":
            case "NewsItemIsPriority":
            case "CanRespond":
            case "NewsHasResponded":
                decoded = ParseBool(channel.Value);
                break;
            default:
                decoded = CleanString(channel.Value);
                break;
        }
        row.Values[key] = decoded;
    }

    // ---------------------------------------------------------------- sender

    private static bool SendersStep(Job job)
    {
        if (job.Chunk.Count > 0 && ChunkSettled(job))
        {
            CollectChunk(job);
            return true;
        }

        if (job.SenderRow == null)
        {
            job.Budget--;
            if (job.PendingSenders.Count == 0)
            {
                Finish(job, false);
                return true;
            }

            var identity = job.PendingSenders[0];
            job.PendingSenders.RemoveAt(0);
            job.SenderIdentity = identity;
            if (!job.SenderRefs.TryGetValue(identity, out var reference) || reference == null)
            {
                job.SenderCache[identity] = null;
                job.SenderIdentity = null;
                return true;
            }

            job.SenderFields = BuildSenderFields(reference);
            job.SenderRow = new Row { Reference = reference };
            job.FieldCursor = 0;
            if (job.SenderFields.Count == 0)
            {
                job.SenderCache[identity] = SenderResult(null, null);
                LogSender(identity, null, null, null, null);
                job.SenderRow = null;
                job.SenderIdentity = null;
            }
            return true;
        }

        if (job.Chunk.Count < ChunkSize && job.FieldCursor < job.SenderFields.Count)
        {
            job.Budget--;
            var field = job.SenderFields[job.FieldCursor++];
            if (!Accepts(job.SenderRow.Reference, field.Id))
            {
                return true;
            }
            var channel = TryOpenChannel(job, job.SenderRow.Reference, field, job.Human, job.Team);
            if (channel != null)
            {
                job.Chunk.Add(channel);
                if (job.Chunk.Count == 1)
                {
                    job.ChunkStartedAt = Environment.TickCount64;
                }
            }
            return true;
        }

        if (job.FieldCursor >= job.SenderFields.Count && job.Chunk.Count == 0)
        {
            CompleteSender(job);
            return true;
        }

        return false;
    }

    private static void ExtractSender(Job job, Channel channel)
    {
        var row = job.SenderRow;
        if (row == null || channel.Value == null || channel.Value.IsNull)
        {
            return;
        }

        string text;
        try { text = channel.Value.AsString(); } catch { return; }
        if (text == null)
        {
            return;
        }
        text = StructuredText.Unpack(text);

        var type = channel.Value.DataType?.FullName ?? "";
        if (type != "System.String" && (type == "System.Boolean" || !IsScalar(type)))
        {
            return;
        }
        if (string.IsNullOrEmpty(text) || !HasLetter(text))
        {
            return;
        }

        if (channel.Field.Kind == FieldKind.SenderName)
        {
            if (!row.Values.ContainsKey("name"))
            {
                row.Values["name"] = text;
                row.Values["name_source"] = channel.Field.Key;
            }
        }
        else if (channel.Field.Kind == FieldKind.SenderJob)
        {
            if (!row.Values.ContainsKey("job"))
            {
                row.Values["job"] = text;
                row.Values["job_source"] = channel.Field.Key;
            }
        }
    }

    private static void CompleteSender(Job job)
    {
        var identity = job.SenderIdentity;
        string name = null;
        string jobText = null;
        string nameKey = null;
        string jobKey = null;
        if (job.SenderRow != null)
        {
            if (job.SenderRow.Values.TryGetValue("name", out var n)) name = n as string;
            if (job.SenderRow.Values.TryGetValue("job", out var j)) jobText = j as string;
            if (job.SenderRow.Values.TryGetValue("name_source", out var ns)) nameKey = ns as string;
            if (job.SenderRow.Values.TryGetValue("job_source", out var js)) jobKey = js as string;
        }
        if (identity != null)
        {
            job.SenderCache[identity] = SenderResult(name, jobText);
            LogSender(identity, name, nameKey, jobText, jobKey);
        }
        job.SenderRow = null;
        job.SenderFields = null;
        job.SenderIdentity = null;
        job.FieldCursor = 0;
        job.ChunkStartedAt = 0;
    }

    private static Dictionary<string, object> SenderResult(string name, string job) =>
        new()
        {
            ["name"] = name,
            ["job"] = job,
        };

    /// <summary>
    /// Sender name/job discovery: a PersonReference has no known field names, so its
    /// properties are enumerated and the best name-/job-looking candidates are opened,
    /// the first delivered text winning per kind.
    /// </summary>
    private static List<Field> BuildSenderFields(InteropReference sender)
    {
        var names = new List<Field>();
        var jobs = new List<Field>();
        foreach (var property in EnumerateProperties(sender, 256))
        {
            var lower = property.Value.ToLowerInvariant();
            var namePriority = NamePriority(lower);
            if (namePriority >= 0 && names.Count < 6)
            {
                names.Add(new Field { Key = property.Value, Id = property.Key, Kind = FieldKind.SenderName, Priority = namePriority });
            }
            var jobPriority = JobPriority(lower);
            if (jobPriority >= 0 && jobs.Count < 6)
            {
                jobs.Add(new Field { Key = property.Value, Id = property.Key, Kind = FieldKind.SenderJob, Priority = jobPriority });
            }
        }
        Order(names);
        Order(jobs);
        var fields = names;
        fields.AddRange(jobs);
        if (fields.Count > MaxSenderFields)
        {
            fields.RemoveRange(MaxSenderFields, fields.Count - MaxSenderFields);
        }
        return fields;
    }

    private static void Order(List<Field> fields) =>
        fields.Sort((a, b) => a.Priority != b.Priority
            ? a.Priority.CompareTo(b.Priority)
            : string.CompareOrdinal(a.Key, b.Key));

    private static readonly string[] NotPersonNames =
    {
        "team", "club", "media", "source", "stadium", "city", "nation", "league",
        "competition", "shortlist", "group", "company", "urname",
    };

    private static int NamePriority(string lower)
    {
        if (lower == "name") return 0;
        if (lower == "personname") return 1;
        if (lower == "fullname" || lower == "displayname" || lower == "commonname" || lower == "knownname") return 2;
        if (lower.EndsWith("name", StringComparison.Ordinal) && !ContainsAny(lower, NotPersonNames)) return 3;
        return -1;
    }

    private static int JobPriority(string lower)
    {
        if (lower == "job") return 0;
        if (lower == "jobtitle" || lower == "jobname") return 1;
        if (lower == "jobstring" || lower == "currentjob" || lower == "personjob" || lower == "jobrole") return 2;
        if (lower.IndexOf("job", StringComparison.Ordinal) >= 0) return 3;
        return -1;
    }

    private static bool ContainsAny(string text, string[] parts)
    {
        foreach (var part in parts)
        {
            if (text.IndexOf(part, StringComparison.Ordinal) >= 0)
            {
                return true;
            }
        }
        return false;
    }

    private static bool HasLetter(string text)
    {
        foreach (var character in text)
        {
            if (char.IsLetter(character))
            {
                return true;
            }
        }
        return false;
    }

    private static void LogSender(string identity, string name, string nameProperty, string job, string jobProperty)
    {
        try
        {
            Plugin.Instance?.Log.LogInfo("[FmAgent] inbox sender " + identity + ": name" +
                (nameProperty == null ? "=none" : "='" + name + "' via " + nameProperty) +
                ", job" + (jobProperty == null ? "=none" : "='" + job + "' via " + jobProperty));
        }
        catch
        {
            // Logging is best effort.
        }
    }

    // --------------------------------------------------------------- options

    /// <summary>
    /// One diagnostic line per chain link: the declared data type, the raw object's IL2CPP
    /// type, IsNull, Ready and which reference contracts the raw value satisfies. Only
    /// <c>SpeakTo</c> is expected to be an <c>InteropReference</c>; every link after it is a
    /// plain <c>IDataReference</c> (and the bucket is a <c>List&lt;TypedValue&gt;</c>).
    /// Best effort only — a logging failure must never fail a request.
    /// Callers emit it at open time and again once the link is ready, never per waiting tick.
    /// </summary>
    private static void LogLink(int index, string name, Channel channel, string phase)
    {
        try
        {
            var value = channel?.Value;
            string dataType;
            string rawType;
            bool isNull;
            Il2CppSystem.Object raw = null;
            try { dataType = value?.DataType?.FullName ?? "null"; } catch { dataType = "?"; }
            try { raw = Raw(value); rawType = raw?.GetIl2CppType().FullName ?? "null"; }
            catch { raw = null; rawType = "?"; }
            try { isNull = value == null || value.IsNull; } catch { isNull = true; }

            var interop = false;
            var data = false;
            var record = false;
            var dynamicReference = false;
            if (raw != null)
            {
                try { interop = raw.TryCast<InteropReference>() != null; } catch { }
                try { data = raw.TryCast<SI.Bindable.Reference.Core.IDataReference>() != null; } catch { }
                try { record = raw.TryCast<SI.Core.Record>() != null; } catch { }
                try { dynamicReference = raw.TryCast<SI.Bindable.DynamicReference>() != null; } catch { }
            }

            Plugin.Instance?.Log.LogInfo("[FmAgent] chain " + phase + " link " + index + " '" + name +
                "': dataType=" + dataType + ", rawType=" + rawType +
                ", isNull=" + isNull + ", ready=" + (channel != null && channel.Ready) +
                ", interop=" + interop + ", dataRef=" + data + ", record=" + record +
                ", dynamicRef=" + dynamicReference);
        }
        catch
        {
            // Logging is best effort.
        }
    }

    /// <summary>
    /// Resolves the message row. A row that the game counted but never materialised ends
    /// the request as a note instead of a guess.
    /// </summary>
    private static bool OptionsRowStep(Job job)
    {
        job.Budget--;

        var total = CurrentTotal(job);
        if (job.Index >= total)
        {
            return OptionFail(job, "inbox",
                "message " + job.Index + " is not present (the inbox has " + total + ")");
        }

        var row = RowAt(job, job.Index);
        if (row == null)
        {
            if (job.StallSince == 0)
            {
                job.StallSince = Environment.TickCount64;
            }
            if (Environment.TickCount64 - job.StallSince < StallTimeoutMs)
            {
                return false;
            }
            return OptionFail(job, "inbox",
                "message " + job.Index + " did not resolve from the complete inbox");
        }

        job.OptionTarget = row.Reference;
        job.Step = Step.OptionsMeta;
        return true;
    }

    /// <summary>
    /// Reads the row's own state (<c>CanRespond</c>, <c>NewsHasResponded</c>) and the first
    /// chain link (<c>SpeakTo</c>) in one small chunk. Missing state is null, not an error;
    /// a missing <c>SpeakTo</c> ends the chain with a note.
    /// </summary>
    private static bool OptionsMetaStep(Job job)
    {
        if (job.OptionMetaFields == null)
        {
            job.Budget--;
            job.OptionMetaFields = BuildOptionMetaFields(job.OptionTarget);
            job.OptionMetaCursor = 0;
            return true;
        }

        // One field at a time: on the same row, opening several channels in one batch can
        // leave every channel after the first without a callback.
        if (job.Chunk.Count > 0)
        {
            if (ChunkSettled(job, ChunkTimeoutMs))
            {
                RecordOptionMeta(job);
                return true;
            }
            return false;
        }

        if (job.OptionMetaCursor < job.OptionMetaFields.Count)
        {
            job.Budget--;
            var field = job.OptionMetaFields[job.OptionMetaCursor++];
            var channel = TryOpenChannel(job, job.OptionTarget, field, job.Human, job.Team);
            if (channel != null)
            {
                job.Chunk.Add(channel);
                job.ChunkStartedAt = Environment.TickCount64;
                if (field.Key == "SpeakTo")
                {
                    LogLink(0, field.Key, channel, "open");
                }
            }
            return true;
        }

        CollectOptionMeta(job);
        return true;
    }

    /// <summary>
    /// The three state fields, taken from the row's *own* property list rather than resolved by
    /// name through the global registry: the fields reader, which uses this list, delivers
    /// SpeakTo, while the name lookup did not.
    /// </summary>
    private static List<Field> BuildOptionMetaFields(InteropReference row)
    {
        // SpeakTo first: opening the two state fields before it can leave its callback
        // undelivered on some rows. The order is the same one the list reader uses.
        var names = new[] { "SpeakTo", "CanRespond", "NewsHasResponded" };
        var wanted = new HashSet<string>(names, StringComparer.Ordinal);
        var found = new Dictionary<string, uint>(StringComparer.Ordinal);
        foreach (var property in EnumerateProperties(row, 256))
        {
            if (wanted.Contains(property.Value))
            {
                found[property.Value] = property.Key;
            }
        }

        // Fall back per field, not for the whole set: a row can list SpeakTo without listing
        // the two state flags, and the global registry still accepts those ids.
        var fields = new List<Field>(names.Length);
        foreach (var name in names)
        {
            if (found.TryGetValue(name, out var id))
            {
                fields.Add(new Field { Key = name, Id = id, Kind = FieldKind.Value });
            }
            else
            {
                AddField(fields, name);
            }
        }
        return fields;
    }

    /// <summary>Records one settled meta channel and frees it; the walk continues field by field.</summary>
    private static void RecordOptionMeta(Job job)
    {
        foreach (var channel in job.Chunk)
        {
            if (!channel.Ready)
            {
                continue;
            }
            switch (channel.Field.Key)
            {
                case "CanRespond":
                    job.OptionCanRespond = ParseBool(channel.Value);
                    break;
                case "NewsHasResponded":
                    job.OptionResponded = ParseBool(channel.Value);
                    break;
                case "SpeakTo":
                    job.OptionSpeakToReady = true;
                    job.OptionSpeakTo = ReferenceOf(channel);
                    LogLink(0, channel.Field.Key, channel, "ready");
                    break;
            }
        }
        job.Sweep.AddRange(job.Chunk);
        job.Chunk.Clear();
    }

    private static void CollectOptionMeta(Job job)
    {
        RecordOptionMeta(job);
        job.OptionMetaFields = null;
        job.OptionMetaCursor = 0;

        if (job.OptionSpeakTo == null)
        {
            OptionFail(job, "SpeakTo", job.OptionSpeakToReady
                ? "the value is not a reference"
                : "the game did not deliver it");
            return;
        }

        job.OptionCursor = job.OptionSpeakTo.TryCast<Il2CppSystem.Object>();
        job.OptionLink = 0;
        job.Step = Step.OptionsChain;
    }

    /// <summary>
    /// Walks one link per budgeted action. Each link is a property channel on the previous
    /// reference; the next link is opened only after the game has delivered this one.
    /// </summary>
    private static bool OptionsChainStep(Job job)
    {
        if (job.OptionPending != null)
        {
            if (!job.OptionPending.Ready)
            {
                if (Environment.TickCount64 - job.OptionLinkStartedAt < LinkTimeoutMs)
                {
                    return false;
                }
                return OptionFail(job, OptionLinks[job.OptionLink], "the game did not deliver it");
            }

            var channel = job.OptionPending;
            job.OptionPending = null;
            job.OptionLinkStartedAt = 0;
            LogLink(job.OptionLink, OptionLinks[job.OptionLink], channel, "ready");

            if (job.OptionLink == OptionLinks.Length - 1)
            {
                job.OptionRows = OptionListOf(channel.Value, out var reason);
                job.Sweep.Add(channel);
                if (job.OptionRows == null)
                {
                    return OptionFail(job, OptionLinks[job.OptionLink], reason);
                }
                job.Step = Step.OptionsBuild;
                job.OptionCursorIndex = 0;
                return true;
            }

            var raw = Raw(channel.Value);
            job.Sweep.Add(channel);
            if (raw == null)
            {
                return OptionFail(job, OptionLinks[job.OptionLink],
                    channel.Value == null || channel.Value.IsNull
                        ? "the game returned no value"
                        : "the value is not a game data reference");
            }

            // Every link after SpeakTo is a data reference (FM.UI.SpeakToActionsReference,
            // FM.UI.NPCWithActionsReference, FM.UI.SpeakToActionsListReference), none of which
            // derives from InteropReference. Only the data-reference contract is required, as
            // upstream's ResolveSource does.
            SI.Bindable.Reference.Core.IDataReference data = null;
            try { data = raw.TryCast<SI.Bindable.Reference.Core.IDataReference>(); } catch { data = null; }
            if (data == null)
            {
                return OptionFail(job, OptionLinks[job.OptionLink],
                    "the value is not a game data reference");
            }

            job.OptionCursor = raw;
            job.OptionLink++;
            return true;
        }

        // One link, one unit of budget. Budget accounting also covers its contexts.
        job.Budget--;
        var name = OptionLinks[job.OptionLink];
        var field = new Field { Key = name, Kind = FieldKind.Value };
        // The source's own property list wins: a DynamicReference accepts only its actual keys,
        // so the global registry id may not be accepted by this source.
        var ownId = SourcePropertyId(job.OptionCursor, name);
        if (ownId.HasValue)
        {
            field.Id = ownId.Value;
        }
        else if (!TryProperty(field))
        {
            return OptionFail(job, name, "the property is not registered");
        }
        var opened = TryOpenChannel(job, job.OptionCursor, field, job.Human, job.Team);
        if (opened == null)
        {
            return OptionFail(job, name, "the property channel could not be opened");
        }
        job.OptionPending = opened;
        job.OptionLinkStartedAt = Environment.TickCount64;
        LogLink(job.OptionLink, name, opened, "open");
        return true;
    }

    /// <summary>
    /// Reads offered records a few per tick. The records themselves are plain property-keyed
    /// maps: every named field is looked up in the live registry and a missing name is null.
    /// </summary>
    private static bool OptionsBuildStep(Job job)
    {
        job.Budget--;

        if (job.OptionRows == null)
        {
            if (job.Mode == Mode.Respond)
            {
                throw new InvalidOperationException(
                    "the message offered no response list to dispatch from");
            }
            job.Reply = BuildOptionsReply(job);
            job.ReplyError = null;
            job.Step = Step.Cleanup;
            return true;
        }

        if (job.OptionCursorIndex < job.OptionRows.Count)
        {
            var index = job.OptionCursorIndex++;
            job.Options.Add(ReadOption(index, RecordOf(job.OptionRows[index])));
            return true;
        }

        if (job.Mode == Mode.Respond)
        {
            return DispatchOption(job);
        }

        job.Reply = BuildOptionsReply(job);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    /// <summary>
    /// Sends the one native event that answers a news item. Everything that could need a popup,
    /// navigation, a match workflow or a confirmation is refused before SendEvent, and the
    /// caller's <c>confirm=true</c> is checked by the bridge before the job even starts.
    /// </summary>
    private static bool DispatchOption(Job job)
    {
        job.Budget--;

        if (job.OptionPick < 0 || job.OptionPick >= job.OptionRows.Count)
        {
            throw new InvalidOperationException(
                "option " + job.OptionPick + " is not present (the message offers " +
                job.OptionRows.Count + ")");
        }

        var record = RecordOf(job.OptionRows[job.OptionPick]);
        if (record == null)
        {
            throw new InvalidOperationException(
                "offered option " + job.OptionPick + " is not a record");
        }

        if (job.OptionCanRespond == false)
        {
            throw new InvalidOperationException(
                "the game does not currently permit responding to this message");
        }
        if (job.OptionResponded == true)
        {
            throw new InvalidOperationException(
                "this message already reports responded=true; refusing to send another reply");
        }

        var label = RecordText(record, ActionTitleField);
        if (!CanDispatch(record, job.AcceptConfirmation,
                out var responseId, out var responseValue, out var requiresConfirmation, out var reason))
        {
            throw new InvalidOperationException(
                "option " + job.OptionPick +
                (string.IsNullOrEmpty(label) ? "" : " '" + label + "'") +
                " cannot be dispatched silently: " + reason);
        }

        var payload = new SI.Core.Record();
        payload[ActionResponseIdKey] = TypedValue.Create(responseId);
        payload[ActionResponseValueKey] = TypedValue.Create(responseValue);

        var interop = SI.Core.GameSubsystems.Get<FM.GamePlugin.GameInteropSubsystem>();
        if (interop == null)
        {
            throw new InvalidOperationException("the game interoperability subsystem is unavailable");
        }
        // The same native command upstream uses: NEWS_ITEM_UI_HANDLER::playerEvent.
        interop.SendEvent(27, job.OptionTarget, MakeObjectTypedValue(payload));

        job.DispatchSent = true;
        // The pre-dispatch state must not leak into the verification reply.
        job.OptionCanRespond = null;
        job.OptionResponded = null;
        job.VerifyNote = requiresConfirmation ? "confirmation was accepted" : null;
        job.VerifyStartedAt = Environment.TickCount64 + 400;
        job.Step = Step.OptionsVerify;
        try
        {
            Plugin.Instance?.Log.LogInfo("[FmAgent] chain dispatched option " + job.OptionPick +
                (string.IsNullOrEmpty(label) ? "" : " '" + label + "'") +
                " response=" + responseId + "/" + responseValue);
        }
        catch { }
        return true;
    }

    /// <summary>
    /// Re-reads CanRespond and NewsHasResponded on fresh channels after the dispatch. The reply
    /// reports what the game now says; it never claims this command caused it.
    /// </summary>
    private static bool OptionsVerifyStep(Job job)
    {
        if (job.VerifyFields == null)
        {
            if (Environment.TickCount64 < job.VerifyStartedAt)
            {
                return false;
            }
            job.Budget--;
            job.VerifyFields = BuildStateFields(job.OptionTarget);
            job.VerifyCursor = 0;
            return true;
        }

        if (job.Chunk.Count > 0)
        {
            if (ChunkSettled(job, ChunkTimeoutMs))
            {
                RecordVerify(job);
                return true;
            }
            return false;
        }

        if (job.VerifyCursor < job.VerifyFields.Count)
        {
            job.Budget--;
            var field = job.VerifyFields[job.VerifyCursor++];
            var channel = TryOpenChannel(job, job.OptionTarget, field, job.Human, job.Team);
            if (channel != null)
            {
                job.Chunk.Add(channel);
                job.ChunkStartedAt = Environment.TickCount64;
            }
            return true;
        }

        // Both fields have had their turn (or could not be opened): report the observation.
        BuildRespondReply(job);
        return true;
    }

    private static List<Field> BuildStateFields(InteropReference row)
    {
        var wanted = new HashSet<string>(StringComparer.Ordinal)
        {
            "CanRespond", "NewsHasResponded",
        };
        var fields = new List<Field>(2);
        foreach (var property in EnumerateProperties(row, 256))
        {
            if (!wanted.Contains(property.Value))
            {
                continue;
            }
            fields.Add(new Field { Key = property.Value, Id = property.Key, Kind = FieldKind.Value });
        }
        foreach (var name in wanted)
        {
            if (fields.Exists(field => field.Key == name))
            {
                continue;
            }
            AddField(fields, name);
        }
        return fields;
    }

    /// <summary>Records one settled verification channel and frees it.</summary>
    private static void RecordVerify(Job job)
    {
        foreach (var channel in job.Chunk)
        {
            if (!channel.Ready)
            {
                continue;
            }
            switch (channel.Field.Key)
            {
                case "CanRespond":
                    job.OptionCanRespond = ParseBool(channel.Value);
                    break;
                case "NewsHasResponded":
                    job.OptionResponded = ParseBool(channel.Value);
                    break;
            }
        }
        job.Sweep.AddRange(job.Chunk);
        job.Chunk.Clear();
    }

    private static void BuildRespondReply(Job job)
    {
        var label = null as string;
        if (job.OptionPick >= 0 && job.OptionPick < job.Options.Count &&
            job.Options[job.OptionPick] is Dictionary<string, object> option &&
            option.TryGetValue("label", out var name))
        {
            label = name as string;
        }

        var verified = job.OptionResponded == true;
        var note = verified
            ? job.VerifyNote
            : "dispatch sent; the message does not yet report responded=true";
        job.Reply = new Dictionary<string, object>
        {
            ["index"] = job.Index,
            ["option_index"] = job.OptionPick,
            ["label"] = label,
            ["dispatched"] = true,
            ["responded"] = job.OptionResponded,
            ["can_respond"] = job.OptionCanRespond,
            ["verified"] = verified,
            ["note"] = note,
        };
        job.ReplyError = null;
        job.Step = Step.Cleanup;
    }

    /// <summary>
    /// The silent-response gate shared by the read-only report and the dispatch itself.
    /// <paramref name="acceptConfirmation"/> only affects the confirmation requirement; the
    /// other conditions are always mandatory.
    /// </summary>
    private static bool CanDispatch(SI.Core.Record record, bool acceptConfirmation,
        out int responseId, out int responseValue, out bool requiresConfirmation, out string reason)
    {
        responseId = -1;
        responseValue = -1;
        requiresConfirmation = HasRecordField(record, ConfirmationDialogField) ||
            HasRecordField(record, OkDialogField);
        reason = null;

        if (RecordScalar(record, ActionEventField) != SilentNewsReplyEvent)
        {
            reason = "its event is not the silent news reply (27)";
            return false;
        }
        if (RecordFlag(record, IsDisabledField))
        {
            reason = "the game disabled it";
            return false;
        }
        if (!RecordFlag(record, IsSimpleButtonField))
        {
            reason = "it is not a simple button";
            return false;
        }
        if (RecordFlag(record, IsPopupButtonField))
        {
            reason = "it needs a popup";
            return false;
        }
        if (RecordFlag(record, IsExitButtonField) || RecordFlag(record, IsOpenPanelActionField))
        {
            reason = "it needs navigation";
            return false;
        }
        if (RecordFlag(record, IsContinueMatchFlowButtonField))
        {
            reason = "it needs the match workflow";
            return false;
        }
        foreach (var name in new[] { NewsActionField, DynamicCardIdField })
        {
            var text = RecordScalar(record, name);
            if (text == null)
            {
                continue;
            }
            var id = RecordInt(record, name);
            if (!id.HasValue || id.Value >= 0)
            {
                reason = "it requires an additional " + name + " workflow";
                return false;
            }
        }

        var idValue = RecordInt(record, ActionResponseIdField);
        var responseValueValue = RecordInt(record, ActionResponseValueField);
        if (!idValue.HasValue || idValue.Value < 0)
        {
            reason = "it has no concrete ActionResponseId";
            return false;
        }
        if (!responseValueValue.HasValue || responseValueValue.Value < 0)
        {
            reason = "it has no concrete ActionResponseValue";
            return false;
        }

        responseId = idValue.Value;
        responseValue = responseValueValue.Value;
        if (requiresConfirmation && !acceptConfirmation)
        {
            reason = "it needs confirmation; pass accept_confirmation=true";
            return false;
        }
        return true;
    }

    private static Dictionary<string, object> ReadOption(int index, SI.Core.Record row)
    {
        var label = RecordText(row, ActionTitleField);
        var actionId = RecordInt(row, ActionIdKey);
        var responseId = RecordInt(row, ActionResponseIdField);
        var responseValue = RecordInt(row, ActionResponseValueField);

        var disabled = RecordFlag(row, IsDisabledField);
        var simple = RecordFlag(row, IsSimpleButtonField);
        var popup = RecordFlag(row, IsPopupButtonField);
        var navigation = RecordFlag(row, IsExitButtonField) || RecordFlag(row, IsOpenPanelActionField);

        // dispatchable means the silent protocol can carry it once the caller accepts any
        // confirmation dialog; requires_confirmation tells the caller that flag is needed.
        var requiresConfirmation = false;
        var dispatchable = row != null && CanDispatch(row, true,
            out _, out _, out requiresConfirmation, out _);

        return new Dictionary<string, object>
        {
            ["index"] = index,
            ["label"] = label,
            ["action_id"] = actionId,
            ["response_id"] = responseId,
            ["response_value"] = responseValue,
            ["disabled"] = disabled,
            ["simple"] = simple,
            ["needs_popup"] = popup,
            ["needs_navigation"] = navigation,
            ["requires_confirmation"] = requiresConfirmation,
            ["dispatchable"] = dispatchable,
        };
    }

    /// <summary>
    /// Ends an options request with an empty list and a note naming where it stopped.
    /// The reply is produced immediately; channel cleanup still runs, budgeted.
    /// </summary>
    private static bool OptionFail(Job job, string where, string reason)
    {
        job.Options.Clear();
        job.OptionFailure = where + ": " + reason;
        if (job.Mode == Mode.Respond)
        {
            // A write request must never report a partial read as success: no option was sent.
            job.Reply = null;
            job.ReplyError = new InvalidOperationException(job.OptionFailure);
            job.Step = Step.Cleanup;
            return true;
        }
        job.Reply = BuildOptionsReply(job);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    private static Dictionary<string, object> BuildOptionsReply(Job job) =>
        new()
        {
            ["index"] = job.Index,
            ["can_respond"] = job.OptionCanRespond,
            ["responded"] = job.OptionResponded,
            ["options"] = new List<object>(job.Options),
            ["note"] = job.OptionFailure,
        };

    private static Il2CppSystem.Collections.Generic.List<TypedValue> OptionListOf(
        TypedValue value, out string reason)
    {
        reason = null;
        if (value == null || value.IsNull)
        {
            reason = "the game returned no value";
            return null;
        }
        try
        {
            var list = Raw(value)?.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
            if (list == null)
            {
                reason = "the value is not a typed-value list";
            }
            return list;
        }
        catch
        {
            reason = "the value could not be read as a list";
            return null;
        }
    }

    // ------------------------------------------------------------ board walk

    /// <summary>
    /// Walks one board link per budgeted action, the way the options chain does. Link 0 opens
    /// on the manager (the "Club" property); later links open on the previous link's reference;
    /// the last link delivers the entries list.
    /// </summary>
    private static bool BoardChainStep(Job job)
    {
        if (job.BoardPending != null)
        {
            if (!job.BoardPending.Ready)
            {
                if (Environment.TickCount64 - job.BoardLinkStartedAt < LinkTimeoutMs)
                {
                    return false;
                }
                return BoardFail(job, BoardLinks[job.BoardLink], "the game did not deliver it");
            }

            var channel = job.BoardPending;
            job.BoardPending = null;
            job.BoardLinkStartedAt = 0;

            if (job.BoardLink == BoardLinks.Length - 1)
            {
                job.BoardRows = OptionListOf(channel.Value, out var reason);
                job.Sweep.Add(channel);
                if (job.BoardRows == null)
                {
                    return BoardFail(job, BoardLinks[job.BoardLink], reason);
                }
                job.Step = Step.BoardBuild;
                job.BoardCursorIndex = 0;
                return true;
            }

            var reference = ReferenceOf(channel);
            job.Sweep.Add(channel);
            if (reference == null)
            {
                return BoardFail(job, BoardLinks[job.BoardLink],
                    channel.Value == null || channel.Value.IsNull
                        ? "the game returned no value"
                        : "the value is not a club reference");
            }
            job.BoardCursor = reference.TryCast<Il2CppSystem.Object>();
            job.BoardLink++;
            return true;
        }

        // One link, one unit of budget. The source's own property list wins, as in the options
        // chain, because a DynamicReference accepts only its actual keys.
        job.Budget--;
        var name = BoardLinks[job.BoardLink];
        var field = new Field { Key = name, Kind = FieldKind.Value };
        var ownId = job.BoardLink == 0
            ? SourcePropertyId(job.Human?.TryCast<Il2CppSystem.Object>(), name)
            : SourcePropertyId(job.BoardCursor, name);
        if (ownId.HasValue)
        {
            field.Id = ownId.Value;
        }
        else if (!TryProperty(field))
        {
            return BoardFail(job, name, "the property is not registered");
        }
        var opened = job.BoardLink == 0
            ? TryOpenChannel(job, job.Human, field, job.Human, null)
            : TryOpenChannel(job, job.BoardCursor, field, job.Human, job.Team);
        if (opened == null)
        {
            return BoardFail(job, name, "the property channel could not be opened");
        }
        job.BoardPending = opened;
        job.BoardLinkStartedAt = Environment.TickCount64;
        return true;
    }

    /// <summary>Reads board entries a few per tick; records read their named fields directly.</summary>
    private static bool BoardBuildStep(Job job)
    {
        job.Budget--;

        if (job.BoardCursorIndex < job.BoardRows.Count)
        {
            var index = job.BoardCursorIndex++;
            job.BoardEntries.Add(ReadBoardEntry(index, job.BoardRows[index]));
            return true;
        }

        job.Reply = BuildBoardReply(job);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    /// <summary>
    /// One entry as the game delivered it. A record reads its named fields directly through the
    /// live registry (a name this build does not register is null, never an error); anything
    /// else is reported as its shape rather than invented into empty fields.
    /// </summary>
    private static object ReadBoardEntry(int index, TypedValue row)
    {
        var record = RecordOf(row);
        if (record == null)
        {
            var shape = row == null || row.IsNull
                ? "null"
                : row.DataType?.FullName ?? "?";
            return new Dictionary<string, object>
            {
                ["index"] = index,
                ["shape"] = shape,
                ["name"] = null,
                ["start_date"] = null,
                ["end_date"] = null,
                ["status"] = null,
                ["status_value"] = null,
                ["outcome"] = null,
            };
        }

        var status = RecordInt(record, BoardEntryFields[3]);
        return new Dictionary<string, object>
        {
            ["index"] = index,
            ["shape"] = "record",
            ["name"] = RecordText(record, BoardEntryFields[0]),
            ["start_date"] = RecordText(record, BoardEntryFields[1]),
            ["end_date"] = RecordText(record, BoardEntryFields[2]),
            ["status"] = RecordText(record, BoardEntryFields[3]),
            ["status_value"] = status,
            ["outcome"] = RecordText(record, BoardEntryFields[4]),
        };
    }

    /// <summary>
    /// Ends a board read with an empty list and a note naming where the chain stopped. The
    /// reply is produced immediately; channel cleanup still runs, budgeted.
    /// </summary>
    private static bool BoardFail(Job job, string where, string reason)
    {
        job.BoardEntries.Clear();
        job.BoardFailure = where + ": " + reason;
        job.Reply = BuildBoardReply(job);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    private static Dictionary<string, object> BuildBoardReply(Job job) =>
        new()
        {
            ["count"] = job.BoardEntries.Count,
            ["requests"] = new List<object>(job.BoardEntries),
            ["note"] = job.BoardFailure,
        };

    // ------------------------------------------------------- club values walk

    /// <summary>One line per values event, so a stuck read is a fact in the BepInEx log.</summary>
    private static void LogValue(string message)
    {
        try { Plugin.Instance?.Log.LogInfo("[FmAgent] values: " + message); } catch { }
    }

    /// <summary>
    /// The club link of the board chain, reused: one channel for "Club" on the manager, one
    /// budgeted action, then the settled reference becomes the values' source.
    /// </summary>
    private static bool ValuesClubStep(Job job)
    {
        if (!job.ValuesClubTried)
        {
            job.ValuesClubTried = true;
            job.Budget--;
            var field = new Field { Key = "Club", Kind = FieldKind.Value };
            var ownId = SourcePropertyId(job.Human?.TryCast<Il2CppSystem.Object>(), "Club");
            if (ownId.HasValue)
            {
                field.Id = ownId.Value;
            }
            else if (!TryProperty(field))
            {
                return ValuesFail(job, "Club", "the property is not registered");
            }
            if (job.Human.AcceptsProperty(field.Id))
            {
                job.ValuePending = TryOpenChannel(job, job.Human, field, job.Human, null);
                job.ValuesStartedAt = Environment.TickCount64;
                LogValue("Club open (id " + field.Id + ")");
            }
            if (job.ValuePending == null)
            {
                return ValuesFail(job, "Club", "the manager does not accept the property or the channel could not be opened");
            }
            return true;
        }

        if (job.ValuePending != null && job.ValuePending.Ready)
        {
            LogValue("Club ready");
            var club = ReferenceOf(job.ValuePending);
            job.Sweep.Add(job.ValuePending);
            job.ValuePending = null;
            if (club == null)
            {
                return ValuesFail(job, "Club", "the value is not a club reference");
            }
            job.ValuesCursor = club.TryCast<Il2CppSystem.Object>();
            try
            {
                job.ValuesClubIdentity = club.GetPersistentIdentity()?.ToString();
            }
            catch
            {
                job.ValuesClubIdentity = null;
            }
            job.Step = Step.ValuesOpen;
            return true;
        }

        if (job.ValuePending == null || Environment.TickCount64 - job.ValuesStartedAt >= TeamTimeoutMs)
        {
            if (job.ValuePending != null)
            {
                job.Sweep.Add(job.ValuePending);
                job.ValuePending = null;
            }
            return ValuesFail(job, "Club", "the game did not deliver the club in time");
        }

        return false;
    }

    /// <summary>Opens one named channel per budgeted action; the source's own list wins.</summary>
    private static bool ValuesOpenStep(Job job)
    {
        if (job.ValueNamesCursor >= job.ValueNames.Count)
        {
            if (job.ValuePending == null)
            {
                // Every name answered (or reported): the read is complete. Without this the
                // open/collect pair would spin with no budget until the watchdog.
                job.Reply = BuildValuesReply(job, null);
                job.ReplyError = null;
                job.Step = Step.Cleanup;
                return true;
            }
            job.Step = Step.ValuesCollect;
            return true;
        }

        job.Budget--;
        var name = job.ValueNames[job.ValueNamesCursor];
        var field = new Field { Key = name, Kind = FieldKind.Value };
        var ownId = SourcePropertyId(job.ValuesCursor, name);
        if (ownId.HasValue)
        {
            field.Id = ownId.Value;
        }
        else if (!TryProperty(field))
        {
            job.Values.Add(NotDelivered(name, "the club does not accept this property"));
            job.ValueNamesCursor++;
            return true;
        }
        var opened = TryOpenChannel(job, job.ValuesCursor, field, job.Human, job.Team);
        if (opened == null)
        {
            LogValue(name + " open FAILED");
            job.Values.Add(NotDelivered(name, "the property channel could not be opened"));
            job.ValueNamesCursor++;
            return true;
        }
        job.ValuePending = opened;
        job.ValuesStartedAt = Environment.TickCount64;
        LogValue(name + " open (id " + field.Id + ")");
        job.Step = Step.ValuesCollect;
        return true;
    }

    /// <summary>
    /// Collects the pending value as soon as the game delivers it, then opens the next name.
    /// A value that never arrives within the timeout is reported, never awaited forever.
    /// </summary>
    private static bool ValuesCollectStep(Job job)
    {
        if (job.ValuePending != null)
        {
            if (job.ValuePending.Ready)
            {
                var channel = job.ValuePending;
                job.ValuePending = null;
                LogValue(channel.Field.Key + " ready");
                job.Values.Add(RenderValue(channel.Field.Key, channel.Value));
                job.Sweep.Add(channel);
                job.ValueNamesCursor++;   // the name just answered; without this the same one reopens forever
                job.Step = Step.ValuesOpen;
                return true;
            }
            if (Environment.TickCount64 - job.ValuesStartedAt >= ValuesTimeoutMs)
            {
                var channel = job.ValuePending;
                job.ValuePending = null;
                LogValue(channel.Field.Key + " TIMEOUT");
                job.Values.Add(NotDelivered(channel.Field.Key, "the game did not deliver the value in time"));
                job.Sweep.Add(channel);
                job.Step = Step.ValuesOpen;
                return true;
            }
            return false;
        }
        job.Step = Step.ValuesOpen;
        return true;
    }

    /// <summary>One answer row: the value as the game gave it, or the reason there is none.</summary>
    private static object NotDelivered(string name, string reason) =>
        new Dictionary<string, object>
        {
            ["name"] = name,
            ["value"] = null,
            ["type"] = null,
            ["note"] = reason,
        };

    /// <summary>
    /// Renders one delivered value honestly: booleans, numbers, dates and text as the game's
    /// own string form; anything else reports its type instead of being flattened into text.
    /// </summary>
    private static object RenderValue(string name, TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return new Dictionary<string, object>
            {
                ["name"] = name,
                ["value"] = null,
                ["type"] = null,
                ["note"] = null,
            };
        }

        var dataType = value.DataType?.FullName ?? "?";
        string text;
        try
        {
            text = value.AsString();
        }
        catch
        {
            text = null;
        }

        var row = new Dictionary<string, object>
        {
            ["name"] = name,
            ["type"] = dataType,
            ["note"] = null,
        };
        if (text != null && (dataType.StartsWith("System.", StringComparison.Ordinal) ||
                             dataType == "FM.GamePlugin.GameDate"))
        {
            row["value"] = text.Length <= 128 ? text : text[..128];
            return row;
        }

        // The club's live numbers ride in wrappers, not scalars. A DynamicNumber is a struct:
        // the value reported is the game's own string form of it (AsString), never re-parsed
        // here. A DynamicReference reports the vocabulary it carries instead of being
        // flattened, because its value needs another resolved-value channel.
        if (dataType == "SI.Core.DynamicNumber")
        {
            row["value"] = text;
            row["note"] = text == null ? "the number gave no text" : "the game's own string form";
            return row;
        }
        try
        {
            var dynamic = Raw(value)?.TryCast<SI.Bindable.DynamicReference>();
            if (dynamic != null)
            {
                var carried = ReferenceFields.EnumerateNames(dynamic, 40);
                row["value"] = null;
                row["note"] = carried.Count > 0
                    ? "a DynamicReference carrying: " + string.Join(", ", carried)
                    : "a DynamicReference that exposes no property names";
                return row;
            }
        }
        catch
        {
            // not a DynamicReference either
        }

        // A record, list or other reference is not flattened: the caller sees the shape and
        // the named tools that read it stay the path.
        row["value"] = null;
        row["note"] = "a " + dataType + " needs its own named reader";
        return row;
    }

    private static bool ValuesFail(Job job, string where, string reason)
    {
        var answered = new HashSet<string>(StringComparer.Ordinal);
        foreach (var row in job.Values)
        {
            answered.Add((string)((Dictionary<string, object>)row)["name"]);
        }
        foreach (var name in job.ValueNames)
        {
            if (!answered.Contains(name))
            {
                job.Values.Add(NotDelivered(name, "the club chain failed before this name was opened"));
            }
        }
        job.Reply = BuildValuesReply(job, where + ": " + reason);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    private static Dictionary<string, object> BuildValuesReply(Job job, string failure) =>
        new()
        {
            ["club"] = job.ValuesClubIdentity,
            ["values"] = new List<object>(job.Values),
            ["note"] = failure,
        };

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

    private static Dictionary<string, object> CurrentVerifyRow(Job job) =>
        (Dictionary<string, object>)job.TacticWrites[Math.Min(job.TacticsVerifyCursor, job.TacticWrites.Count - 1)];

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

    // ------------------------------------------------------------ lineup walk

    // The slot properties the live game named on the bound FM.UI.TacticReference
    // (reference_fields, issue #21). Names, never ids: every id is resolved from the
    // reference's own list and the game's registry at read time.
    private static readonly (string Name, bool Grid)[] LineupLists =
    {
        ("FirstTeamPlayerSlots", true),   // one entry per selection slot
        ("FirstTeamPlayers", false),      // only the players the selection holds
    };

    // Single-value slot properties. They describe the slot the screen has selected, not the
    // grid, so they are reported as they come and never summed into a count.
    private static readonly string[] LineupScalars =
    {
        "IsPlayerOnPitch", "IsPlayerOnBench", "TacticsSlotValue",
    };

    private const int LineupTimeoutMs = 2500;   // one property that never arrives ends as "not delivered"
    private const int MaxLineupSlots = 32;      // entries described in the reply (the count itself is not capped)
    private const int MaxLineupCount = 200;     // entries the counting loop inspects before it stops
    private const int MaxSlotProperties = 24;   // names listed for a slot object the grid holds

    private static void LogLineup(string message)
    {
        try { Plugin.Instance?.Log.LogInfo("[FmAgent] lineup: " + message); } catch { }
    }

    /// <summary>
    /// The bound tactic instance, from the game's own registry — the same source
    /// <c>tactics_set</c> writes through, so no Human/Team context is resolved here: the
    /// tactic reference is not a child of the manager's bindings.
    /// </summary>
    private static bool LineupSourceStep(Job job)
    {
        if (job.LineupSourceTried)
        {
            return false;
        }
        job.LineupSourceTried = true;
        job.Budget--;

        Il2CppObjectBase tactic;
        try
        {
            tactic = FM.UI.TacticReference.GetInstance();
        }
        catch (Exception error)
        {
            return LineupFail(job, "resolving the TacticReference instance failed: " + Plugin.Describe(error));
        }
        if (tactic == null)
        {
            // Fail closed: no bound tactic means no selection to describe, and "0 filled"
            // would be a claim about a screen that is not open.
            return LineupFail(job,
                "no TacticReference instance is bound: open the tactics screen (TÁTICAS > Visão geral) first");
        }
        try
        {
            job.LineupCursor = tactic.TryCast<Il2CppSystem.Object>();
            job.LineupTactic = tactic.Pointer.ToString("x");
        }
        catch (Exception error)
        {
            return LineupFail(job,
                "the bound TacticReference could not be used as a property source: " + Plugin.Describe(error));
        }

        LogLineup("source ready " + job.LineupTactic);
        job.Step = Step.LineupLists;
        return true;
    }

    /// <summary>
    /// One slot-list property per channel: open it, wait at most <see cref="LineupTimeoutMs"/>
    /// for the game to deliver a value, read what arrived, sweep the channel.
    /// </summary>
    private static bool LineupListsStep(Job job)
    {
        if (job.LineupPending != null)
        {
            var channel = job.LineupPending;
            if (!channel.Ready)
            {
                if (Environment.TickCount64 - job.LineupStartedAt < LineupTimeoutMs)
                {
                    return false;
                }
                job.LineupPending = null;
                job.Sweep.Add(channel);
                RecordLineupRead(job, channel.Name, false, null, null,
                    "the game did not deliver the property within " + LineupTimeoutMs + " ms");
                job.LineupListCursor++;
                return true;
            }

            job.LineupPending = null;
            job.Sweep.Add(channel);
            job.Budget--;
            try
            {
                CaptureLineupList(job, channel, LineupLists[job.LineupListCursor].Grid);
            }
            catch (Exception error)
            {
                RecordLineupRead(job, channel.Name, true, null, null,
                    "the delivered value could not be read: " + Plugin.Describe(error));
            }
            job.LineupListCursor++;
            return true;
        }

        if (job.LineupListCursor >= LineupLists.Length)
        {
            job.Step = Step.LineupScalars;
            return true;
        }

        job.Budget--;
        var property = LineupLists[job.LineupListCursor].Name;
        var id = LineupPropertyId(job, property);
        if (!id.HasValue)
        {
            RecordLineupRead(job, property, false, null, null,
                "the bound tactic does not carry this property name and this build does not register it");
            job.LineupListCursor++;
            return true;
        }
        if (!ReferenceAccepts(job.LineupCursor, id.Value))
        {
            RecordLineupRead(job, property, false, null, null,
                "the bound tactic does not accept the property (AcceptsProperty false)");
            job.LineupListCursor++;
            return true;
        }

        var missing = UnsuppliedContexts(RequiredContexts(job.LineupCursor, id.Value));
        if (missing.Count > 0)
        {
            RecordLineupRead(job, property, false, null, null,
                "the property declares context(s) this read path does not supply: " + string.Join(", ", missing));
            job.LineupListCursor++;
            return true;
        }

        var field = new Field { Key = property, Id = id.Value, Kind = FieldKind.Value };
        Channel opened;
        try
        {
            opened = OpenChannel(job, job.LineupCursor, field, null, null);
        }
        catch (Exception error)
        {
            RecordLineupRead(job, property, false, null, null,
                "the property channel could not be opened: " + Plugin.Describe(error));
            job.LineupListCursor++;
            return true;
        }

        job.LineupPending = opened;
        job.LineupStartedAt = Environment.TickCount64;
        return true;
    }

    /// <summary>
    /// The single-value slot properties, read directly through the reference's own
    /// <c>TryGetValue(uint, out int)</c> — the same read the tactic write verifies with. No
    /// channel and no wait: a value that is not an integer stays null with the reason.
    /// </summary>
    private static bool LineupScalarsStep(Job job)
    {
        while (job.Budget > 0 && job.LineupScalarCursor < LineupScalars.Length)
        {
            job.Budget--;
            var property = LineupScalars[job.LineupScalarCursor++];
            job.LineupScalars[property] = null;

            var id = LineupPropertyId(job, property);
            if (!id.HasValue)
            {
                RecordLineupRead(job, property, false, "scalar", null,
                    "the bound tactic does not carry this property name and this build does not register it");
                continue;
            }
            var reference = ReferenceOfCursor(job.LineupCursor);
            if (reference == null)
            {
                RecordLineupRead(job, property, false, "scalar", null,
                    "the tactic instance is not an interop reference");
                continue;
            }
            try
            {
                if (!reference.AcceptsProperty(id.Value))
                {
                    RecordLineupRead(job, property, false, "scalar", null,
                        "the bound tactic does not accept the property (AcceptsProperty false)");
                    continue;
                }
                if (reference.TryGetValue(id.Value, out var number))
                {
                    job.LineupScalars[property] = number;
                    RecordLineupRead(job, property, true, "scalar", null,
                        "one integer from the reference's own read: it describes the slot the screen has " +
                        "selected, not the whole grid");
                }
                else
                {
                    RecordLineupRead(job, property, false, "scalar", null,
                        "the reference returned no integer for it (TryGetValue false)");
                }
            }
            catch (Exception error)
            {
                RecordLineupRead(job, property, false, "scalar", null,
                    "the direct read failed: " + Plugin.Describe(error));
            }
        }

        if (job.LineupScalarCursor < LineupScalars.Length)
        {
            return false;
        }

        job.Step = Step.LineupPitch;
        return true;
    }

    private static bool LineupPitchStep(Job job, long stopAt)
    {
        try
        {
            var bindings = BindingsInstance();
            job.LineupPitch ??= new PitchLineup(bindings.RootNode);
            if (!job.LineupPitch.Advance(stopAt))
            {
                return false;
            }
            job.LineupPitchReply = job.LineupPitch.Reply(bindings);
        }
        catch (Exception error)
        {
            RecordLineupRead(job, "tactic-positions2", false, null, null,
                "the pitch binding read failed: " + Plugin.Describe(error));
        }

        job.Reply = BuildLineupReply(job);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    /// <summary>
    /// Reads what the delivered slot value actually is. A list of player references is
    /// counted and named; a list of slot objects is reported by type and its own property
    /// names, with no filled count invented for it.
    /// </summary>
    private static void CaptureLineupList(Job job, Channel channel, bool grid)
    {
        var property = channel.Name;
        var raw = Raw(channel.Value);
        if (raw == null)
        {
            RecordLineupRead(job, property, true, "null", null,
                "the game delivered an empty value, so this selection carries no such list yet");
            return;
        }

        var shape = TypeName(raw);
        var list = raw.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
        var record = list == null ? raw.TryCast<SI.Core.Record>() : null;
        if (list == null && record == null)
        {
            RecordLineupRead(job, property, true, shape, null,
                "the property delivered one " + shape + " value, not a list of slots");
            return;
        }

        var count = list != null ? list.Count : record.Count;
        if (count == 0)
        {
            // An empty list is readable, but it cannot say whether the selection is empty or
            // simply not materialised yet, so it never becomes a "0 of 0" claim.
            if (grid)
            {
                job.LineupTotal = 0;
                job.LineupSourceName = property;
                job.LineupFilled = null;
                job.LineupSlotsVerified = false;
                job.LineupNote = "the game's " + property + " list arrived empty; an empty list may " +
                                 "mean the selection is not materialised yet, so no filled count is given";
            }
            RecordLineupRead(job, property, true, list != null ? "list" : "record", 0,
                "the property delivered an empty list");
            return;
        }
        var keys = new List<uint>();
        if (record != null)
        {
            try
            {
                var iterator = record.Keys.GetEnumerator();
                while (iterator.MoveNext() && keys.Count < MaxLineupSlots)
                {
                    keys.Add(iterator.Current);
                }
            }
            catch { }
        }

        var entries = new List<Dictionary<string, object>>();
        var persons = 0;
        var unknown = 0;
        string entryType = null;
        string[] slotProperties = null;
        var inspected = Math.Min(count, MaxLineupCount);
        var described = Math.Min(count, MaxLineupSlots);

        for (var i = 0; i < inspected; i++)
        {
            TypedValue entry = null;
            var key = (uint)i;
            try
            {
                if (list != null)
                {
                    entry = i < list.Count ? list[i] : null;
                }
                else if (i < keys.Count)
                {
                    key = keys[i];
                    record.TryGetValue(key, out entry);
                }
            }
            catch
            {
                entry = null;
            }

            var entryRaw = Raw(entry);
            var person = false;
            string identity = null;
            string entryTypeName = null;
            InteropReference entryReference = null;
            if (entryRaw != null)
            {
                try { entryTypeName = TypeName(entryRaw); } catch { entryTypeName = null; }
                entryType ??= entryTypeName;
                try { entryReference = entryRaw.TryCast<InteropReference>(); } catch { }
                try { identity = entryReference?.GetPersistentIdentity(); } catch { }
                try { person = entryRaw.TryCast<FM.UI.PersonReference>() != null; } catch { }
            }

            if (entryRaw != null && person)
            {
                persons++;
            }
            else if (entryRaw != null)
            {
                unknown++;
                if (grid && slotProperties == null && entryReference != null)
                {
                    try { slotProperties = LineupSlotPropertyNames(entryRaw); } catch { }
                }
            }

            if (i >= described)
            {
                continue; // counted, not described: the reply stays a bounded size
            }

            var slot = new Dictionary<string, object>
            {
                ["index"] = i,
                ["key"] = "0x" + key.ToString("x8"),
                ["empty"] = entryRaw == null,
                ["type"] = entryTypeName,
                ["id"] = identity,
                ["player"] = entryRaw != null && person ? identity : null,
            };
            entries.Add(slot);
        }

        if (count > MaxLineupCount)
        {
            // Past this many entries the read stops counting rather than looping on the game
            // thread; the count itself is still the list's own.
            unknown++;
        }

        var capped = count > MaxLineupSlots ? " (the reply describes the first " + MaxLineupSlots + ")" : "";
        var entryShape = list != null ? "list" : "record";
        if (!grid)
        {
            // The picked players only: its length is a count of players, never a slot total.
            job.LineupPlayers = unknown == 0 ? persons : (int?)null;
            RecordLineupRead(job, property, true, entryShape, count,
                unknown == 0
                    ? "the selection's own player list: " + persons + " player reference(s)" + capped
                    : "the list holds " + (entryType ?? "?") + " entries, so no player count is given" + capped);
            return;
        }

        // The slot grid: its length is the total; entries that carry a player reference are
        // the filled slots. An entry of any other type makes "filled" unreadable here.
        job.LineupTotal = count;
        job.LineupSourceName = property;
        job.LineupSlotProperties = slotProperties;
        job.LineupSlots.Clear();
        foreach (var entry in entries)
        {
            job.LineupSlots.Add(entry);
        }

        if (unknown == 0)
        {
            job.LineupFilled = persons;
            job.LineupSlotsVerified = true;
            RecordLineupRead(job, property, true, entryShape, count,
                "the slot grid: " + persons + " of " + count + " entries carry a player reference" + capped);
            return;
        }

        job.LineupFilled = null;
        job.LineupSlotsVerified = false;
        job.LineupNote = count > MaxLineupCount
            ? "the game's " + property + " list has " + count + " entries, more than this read inspects (" +
              MaxLineupCount + "), so no filled count is given; total is that list's own length"
            : "the game's " + property + " list has " + count + " entries of type " + (entryType ?? "?") +
              ", not players (" + persons + " of them carry a player reference), so how many slots are " +
              "filled is a further read this build does not map yet; " +
              "total is that list's own length" +
              (slotProperties != null && slotProperties.Length > 0
                  ? " (the slot object's own properties are listed in slot_properties)"
                  : "");
        RecordLineupRead(job, property, true, entryShape, count,
            "the slot grid: entries are " + (entryType ?? "?") + ", not player references" + capped);
    }

    private static Dictionary<string, object> BuildLineupReply(Job job)
    {
        var note = job.LineupNote;
        if (note == null && job.LineupSlotsVerified)
        {
            note = "filled counts the entries of the game's " + job.LineupSourceName +
                   " that carry a player reference; total is that list's own length";
        }
        if (note == null)
        {
            var names = new List<string>();
            foreach (var candidate in LineupLists)
            {
                names.Add(candidate.Name);
            }
            note = "no slot list was readable: none of " + string.Join(", ", names) +
                   " delivered a countable value through this build's property channels; reads says why, per property";
        }

        return new Dictionary<string, object>
        {
            ["filled"] = job.LineupFilled,
            ["total"] = job.LineupTotal,
            ["slots"] = new List<object>(job.LineupSlots),
            ["pitch"] = job.LineupPitchReply,
            ["players"] = job.LineupPlayers,
            ["slot_properties"] = job.LineupSlotProperties,
            ["scalars"] = new Dictionary<string, object>(job.LineupScalars, StringComparer.Ordinal),
            ["source"] = job.LineupSourceName,
            ["tactic"] = job.LineupTactic,
            ["reads"] = new List<object>(job.LineupReads),
            ["verified"] = job.LineupSlotsVerified,
            ["note"] = note,
        };
    }

    private static void RecordLineupRead(Job job, string property, bool delivered, string shape, int? count,
        string note)
    {
        job.LineupReads.Add(new Dictionary<string, object>
        {
            ["property"] = property,
            ["delivered"] = delivered,
            ["shape"] = shape,
            ["count"] = count,
            ["note"] = note,
        });
    }

    /// <summary>Name -> id from the reference's own property list, then the game registry.</summary>
    private static uint? LineupPropertyId(Job job, string name)
    {
        var own = SourcePropertyId(job.LineupCursor, name);
        return own ?? TryPropertyId(name);
    }

    /// <summary>The context names a slot-list channel would need that this read path cannot build.</summary>
    private static List<string> UnsuppliedContexts(string[] contexts)
    {
        var missing = new List<string>();
        foreach (var name in contexts ?? Array.Empty<string>())
        {
            if (!string.IsNullOrEmpty(name) && !LineupSuppliesContext(name))
            {
                missing.Add(name);
            }
        }
        return missing;
    }

    /// <summary>The contexts <see cref="ContextValue"/> can build with no manager and no team.</summary>
    private static bool LineupSuppliesContext(string name) => (name ?? string.Empty).ToLowerInvariant() switch
    {
        "stringtype" => true,
        "portalmessagestab" => true,
        _ => false,
    };

    /// <summary>A slot object's own property names, so the next read knows what it holds.</summary>
    private static string[] LineupSlotPropertyNames(Il2CppSystem.Object source)
    {
        var names = new List<string>();
        try
        {
            var data = source.TryCast<SI.Bindable.Reference.Core.IDataReference>();
            if (data == null)
            {
                return names.ToArray();
            }
            var properties = new Il2CppSystem.Collections.Generic.List<PropertyID>();
            data.GetProperties(properties);
            for (var i = 0; i < properties.Count && names.Count < MaxSlotProperties; i++)
            {
                var name = PropertyName(properties[i].id);
                if (!string.IsNullOrEmpty(name))
                {
                    names.Add(name);
                }
            }
        }
        catch
        {
            // An object that cannot list its properties reports none, never a guess.
        }
        return names.ToArray();
    }

    // ------------------------------------------------------------ lineup set

    private const int LineupSetDeliverTimeoutMs = 2500;   // the slot's Player must be delivered
    private const int LineupSetVerifyTimeoutMs = 2000;    // the read-back after the write

    private static void LogLineupSet(string message)
    {
        try { Plugin.Instance?.Log.LogInfo("[FmAgent] lineup_set: " + message); } catch { }
    }

    /// <summary>
    /// The picked player and the selected slot, both the game's own objects: the person from
    /// the event log's cache (the exact reference a pick delivered), the slot from the screen's
    /// bound <c>TacticsTeamSelectionIndexReference</c>.
    /// </summary>
    private static bool LineupSetSlotStep(Job job)
    {
        job.Budget--;
        job.LineupSetPerson = EventLog.FindPerson(job.LineupSetIdentity);
        if (job.LineupSetPerson == null)
        {
            return LineupSetFail(job,
                "the game has not delivered a reference for " + job.LineupSetIdentity + " yet: pick that " +
                "player once on the tactics screen (right-click a slot) while game_events is recording, then retry");
        }
        try
        {
            var slot = FM.UI.TacticsTeamSelectionIndexReference.GetInstance();
            if (slot == null)
            {
                return LineupSetFail(job,
                    "no slot is selected: click the position's row on the tactics screen first");
            }
            job.LineupSetSlot = slot.TryCast<Il2CppSystem.Object>();
            job.LineupSetSlotPointer = slot.Pointer;
        }
        catch (Exception error)
        {
            return LineupSetFail(job, "resolving the selected slot failed: " + Plugin.Describe(error));
        }
        job.Step = Step.LineupSetChannel;
        return true;
    }

    /// <summary>
    /// Opens the slot's own <c>Player</c> as a property channel and waits for the game to deliver
    /// it. The delivery is the instrument: the key the value arrives under is the key the write
    /// uses. The slot object is not a node of the bindings tree — a pointer walk never finds one
    /// (proven live) — so this key is the only honest address the op has.
    /// </summary>
    private static bool LineupSetChannelStep(Job job)
    {
        if (job.LineupSetChannel == null)
        {
            job.Budget--;
            var field = new Field { Key = "Player", Kind = FieldKind.Value };
            var id = SourcePropertyId(job.LineupSetSlot, field.Key) ?? TryPropertyId(field.Key);
            if (id == null)
            {
                return LineupSetFail(job,
                    "the game registry has no 'Player' property, so the selected slot cannot be addressed");
            }
            field.Id = id.Value;
            // The selection index declares no contexts today; the manager is passed anyway so a
            // build that asks for one is not refused for a context this op could have supplied.
            InteropReference human = null;
            try { human = FindHuman(); } catch { }
            try
            {
                job.LineupSetChannel = OpenChannel(job, job.LineupSetSlot, field, human, null);
            }
            catch (Exception error)
            {
                return LineupSetFail(job,
                    "the slot's Player property could not be opened as a channel: " + Plugin.Describe(error));
            }
            job.LineupSetChannelStartedAt = Environment.TickCount64;
            LogLineupSet("slot " + job.LineupSetSlotPointer.ToString("x") + ": Player channel opened");
            return true;
        }

        if (!job.LineupSetChannel.Ready)
        {
            if (Environment.TickCount64 - job.LineupSetChannelStartedAt < LineupSetDeliverTimeoutMs)
            {
                return false; // the game delivers on its own update, not on Bind
            }
            job.Sweep.Add(job.LineupSetChannel);
            job.LineupSetChannel = null;
            return LineupSetFail(job,
                "the game did not deliver the selected slot's Player within " + LineupSetDeliverTimeoutMs +
                " ms, so no bindings key for this slot is known and nothing was written");
        }

        job.SlotSetNodeKey = job.LineupSetChannel.Key;
        job.SlotSetNodeFound = true;
        job.LineupSetBefore = IdentityText(job.LineupSetChannel.Value);
        LogLineupSet("slot Player delivered under key 0x" + job.SlotSetNodeKey.m_key.ToString("x") +
                     " (" + (job.LineupSetBefore ?? "empty") + ")");
        job.Step = Step.LineupSetWrite;
        return true;
    }

    /// <summary>
    /// The write: one <c>bindings.Set</c> of the picked player's own reference on the delivered
    /// key. <c>SetFlags.Default</c> is <c>UpdateHandler</c> (1), so the node's handler chain is
    /// told about the value instead of only caching it locally.
    /// </summary>
    private static bool LineupSetWriteStep(Job job)
    {
        job.Budget--;
        if (!job.SlotSetNodeFound)
        {
            // Unreachable through the steps above; kept so a future edit cannot turn "no key"
            // into a write on whatever key happens to be zero.
            return LineupSetFail(job, "no bindings key for the selected slot is known, so nothing was written");
        }
        var key = job.SlotSetNodeKey;
        try
        {
            var bindings = BindingsInstance();
            bindings.Set(ref key, MakeObjectTypedValue(job.LineupSetPerson), Bindings.SetFlags.Default);
            job.LineupSetSetRan = true;
        }
        catch (Exception error)
        {
            return LineupSetFail(job, "the slot write failed: " + Plugin.Describe(error));
        }
        job.Step = Step.LineupSetVerify;
        return true;
    }

    /// <summary>
    /// Reads the slot's Player back on a fresh channel. The game's next delivery is the only
    /// claim this op makes about the slot's state; if it never arrives, the reply says the write
    /// ran but is unconfirmed instead of calling it a success.
    /// </summary>
    private static bool LineupSetVerifyStep(Job job)
    {
        if (job.LineupSetVerifyChannel == null)
        {
            job.Budget--;
            var field = new Field { Key = "Player", Kind = FieldKind.Value };
            var id = SourcePropertyId(job.LineupSetSlot, field.Key) ?? TryPropertyId(field.Key);
            if (id == null)
            {
                return FinishLineupSet(job, null);
            }
            field.Id = id.Value;
            InteropReference human = null;
            try { human = FindHuman(); } catch { }
            try
            {
                job.LineupSetVerifyChannel = OpenChannel(job, job.LineupSetSlot, field, human, null);
            }
            catch
            {
                return FinishLineupSet(job, null);
            }
            job.LineupSetVerifyStartedAt = Environment.TickCount64;
            return true;
        }

        if (!job.LineupSetVerifyChannel.Ready)
        {
            if (Environment.TickCount64 - job.LineupSetVerifyStartedAt < LineupSetVerifyTimeoutMs)
            {
                return false;
            }
            job.Sweep.Add(job.LineupSetVerifyChannel);
            job.LineupSetVerifyChannel = null;
            return FinishLineupSet(job, null);
        }

        var after = IdentityText(job.LineupSetVerifyChannel.Value);
        job.Sweep.Add(job.LineupSetVerifyChannel);
        job.LineupSetVerifyChannel = null;
        return FinishLineupSet(job, after);
    }

    private static bool FinishLineupSet(Job job, string after)
    {
        var verified = after != null && string.Equals(after, job.LineupSetIdentity, StringComparison.Ordinal);
        LogLineupSet("write " + (job.LineupSetSetRan ? "ran" : "did not run") + ", read back " +
                     (after ?? "nothing") + ", verified " + verified);
        job.Reply = new Dictionary<string, object>
        {
            ["set"] = job.LineupSetSetRan,
            ["slot_pointer"] = job.LineupSetSlotPointer.ToString("x"),
            ["key"] = job.SlotSetNodeFound ? "0x" + job.SlotSetNodeKey.m_key.ToString("x") : null,
            ["player"] = job.LineupSetIdentity,
            ["slot_player_before"] = job.LineupSetBefore,
            ["slot_player_after"] = after,
            ["verified"] = verified,
            ["note"] = verified
                ? "the slot's Player property was delivered as " + after + " after the write: the game " +
                  "took the reference, and the slot table on screen is the visual check"
                : "the write went to the key the slot's Player is delivered under; the read-back " +
                  (after == null
                      ? "did not arrive through a fresh channel"
                      : "still delivered " + (job.LineupSetBefore ?? "another value")) +
                  ", so the lineup change is not confirmed here — read the slot table on screen",
        };
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    /// <summary>The identity a delivered value names, or its game type when it names none.</summary>
    private static string IdentityText(TypedValue value)
    {
        try
        {
            var raw = Raw(value);
            if (raw == null)
            {
                return null;
            }
            var identity = raw.TryCast<InteropReference>()?.GetPersistentIdentity()?.ToString();
            return string.IsNullOrEmpty(identity) ? TypeName(raw) : identity;
        }
        catch
        {
            return null;
        }
    }

    /// <summary>Fails the write closed: no reply body, one clear reason, and no Set attempt.</summary>
    private static bool LineupSetFail(Job job, string reason)
    {
        LogLineupSet("refused: " + reason);
        job.Reply = null;
        job.ReplyError = new InvalidOperationException(reason);
        job.Step = Step.Cleanup;
        return true;
    }

    /// <summary>Fails the read closed: no reply body, one clear reason.</summary>
    private static bool LineupFail(Job job, string reason)
    {
        LogLineup("failed: " + reason);
        job.Reply = null;
        job.ReplyError = new InvalidOperationException(reason);
        job.Step = Step.Cleanup;
        return true;
    }

    // --------------------------------------------------------------- results

    private static void Finish(Job job, bool partial)
    {
        if (job.Step == Step.Cleanup || job.Step == Step.Build)
        {
            return;
        }
        job.ForcedPartial |= partial;

        if (job.Mode == Mode.List)
        {
            job.ReplyCursor = 0;
            job.ReplyMessages.Clear();
            job.ReplyCount = CurrentTotal(job);
            job.Budget = Math.Max(0, job.Budget - 1);
            job.Step = Step.Build;
            return;
        }

        if (job.Mode == Mode.Options)
        {
            // Fail closed: a watchdog or frame-budget abort with no exception means the chain
            // never reached a reply, so there is no trustworthy options list to report. Completing
            // the job as an error (instead of a partial reply) stops a stuck chain from looking
            // like a successful empty result. Cleanup still runs normally before the task ends.
            job.Reply = null;
            job.ReplyError = new TimeoutException("the message options chain did not finish in time");
            job.Step = Step.Cleanup;
            return;
        }

        if (job.Mode == Mode.Board)
        {
            // Same fail-closed contract: the club chain never delivered a reply, so an empty
            // board list would be a lie. Cleanup still runs normally before the task ends.
            job.Reply = null;
            job.ReplyError = new TimeoutException("the board request chain did not finish in time");
            job.Step = Step.Cleanup;
            return;
        }

        if (job.Mode == Mode.Values)
        {
            // Fail closed for the same reason: a half-collected value set must not read as a
            // complete one. Cleanup still runs normally before the task ends.
            job.Reply = null;
            job.ReplyError = new TimeoutException("the club values read did not finish in time");
            job.Step = Step.Cleanup;
            return;
        }

        if (job.Mode == Mode.Tactics)
        {
            // Fail closed: a half-verified write must not read as verified. Cleanup still runs
            // normally before the task ends.
            LogTactics("watchdog: frames " + job.Frames + ", wall " +
                       (Environment.TickCount64 - job.StartedAt) + " ms, step " + job.Step);
            job.Reply = null;
            job.ReplyError = new TimeoutException("the tactics write did not finish in time");
            job.Step = Step.Cleanup;
            return;
        }

        if (job.Mode == Mode.Lineup)
        {
            // Fail closed: a lineup read that ran out of time must not read as "nothing filled".
            LogLineup("watchdog: frames " + job.Frames + ", wall " +
                      (Environment.TickCount64 - job.StartedAt) + " ms, step " + job.Step);
            job.Reply = null;
            job.ReplyError = new TimeoutException("the lineup read did not finish in time");
            job.Step = Step.Cleanup;
            return;
        }

        if (job.Mode == Mode.LineupSet)
        {
            // Fail closed: a write that ran out of time may or may not have reached the game, so
            // it is never reported as a success. Cleanup still runs before the task ends.
            LogLineupSet("watchdog: frames " + job.Frames + ", wall " +
                         (Environment.TickCount64 - job.StartedAt) + " ms, step " + job.Step +
                         ", write " + (job.LineupSetSetRan ? "ran" : "did not run"));
            job.Reply = null;
            job.ReplyError = new TimeoutException("the lineup write did not finish in time");
            job.Step = Step.Cleanup;
            return;
        }

        if (job.Mode == Mode.Respond)
        {
            if (job.DispatchSent)
            {
                // The write already happened. Report it as unverified instead of an error, so a
                // client does not retry a reply the game may have accepted.
                BuildRespondReply(job);
                return;
            }
            job.Reply = null;
            job.ReplyError = new TimeoutException("the message response chain did not finish in time");
            job.Step = Step.Cleanup;
            return;
        }

        job.Reply = BuildFieldsReply(job);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
    }

    private static void Abort(Job job, Exception error)
    {
        if (job.Step == Step.Cleanup)
        {
            return;
        }
        if (error != null)
        {
            job.Reply = null;
            job.ReplyError = error;
            job.Step = Step.Cleanup;
            return;
        }

        // Watchdog: return what was completed, flagged partial.
        job.ForcedPartial = true;
        if (job.Step == Step.Build)
        {
            FinalizeListReply(job, true);
            job.ReplyError = null;
            job.Step = Step.Cleanup;
            return;
        }
        Finish(job, true);
    }

    private static object BuildFieldsReply(Job job)
    {
        var partial = job.ForcedPartial || (job.Total > 0 && job.NextIndex < 1);
        return new Dictionary<string, object>
        {
            ["count"] = job.Properties.Count,
            ["partial"] = partial,
            ["properties"] = job.Properties,
        };
    }

    private static bool BuildStep(Job job)
    {
        job.Budget--;
        while (job.Budget > 0 && job.ReplyCursor < job.Rows.Count)
        {
            job.ReplyMessages.Add(BuildMessage(job, job.Rows[job.ReplyCursor]));
            job.ReplyCursor++;
            job.Budget--;
        }

        if (job.ReplyCursor < job.Rows.Count)
        {
            return false;
        }

        FinalizeListReply(job, false);
        job.ReplyError = null;
        job.Step = Step.Cleanup;
        return true;
    }

    private static void FinalizeListReply(Job job, bool partial)
    {
        var count = job.ReplyCount;
        var returned = job.ReplyMessages.Count;
        var expected = Math.Min(count, MaxMessages);
        var unresolvedSenders = job.IncludeSender && (job.PendingSenders.Count > 0 || job.SenderRow != null);
        var flagged = job.ForcedPartial || partial || returned < expected || unresolvedSenders;

        job.Reply = new Dictionary<string, object>
        {
            ["count"] = count,
            ["returned"] = returned,
            ["unread"] = job.Unread,
            ["partial"] = flagged,
            ["messages"] = new List<object>(job.ReplyMessages),
        };
    }

    private static Dictionary<string, object> BuildRowData(Row row)
    {
        object Get(string key) => row.Values.TryGetValue(key, out var value) ? value : null;
        return new Dictionary<string, object>
        {
            ["title"] = FirstTextValue(row, "ManagerTaskTitle", "DynamicTitle", "NewsTitleString"),
            ["body"] = FirstTextValue(row, "NewsFirstBubbleSpeechString", "NewsBodyString"),
            ["read"] = Get("NewsItemHasBeenRead"),
            ["can_respond"] = Get("CanRespond"),
            ["responded"] = Get("NewsHasResponded"),
            ["important"] = Get("NewsItemIsImportant"),
            ["priority"] = Get("NewsItemIsPriority"),
            ["time"] = Get("NewsItemTimeSent"),
            ["age"] = Get("NewsItemAgeString"),
            ["deadline"] = Get("ManagerTaskDeadlineDateText"),
            ["action"] = Get("NewsItemAction"),
            ["has_attachments"] = Get("AttachmentsNewsItem"),
            ["speak_to"] = Get("SpeakTo"),
        };
    }

    private static string FirstTextValue(Row row, params string[] keys)
    {
        string fallback = null;
        foreach (var key in keys)
        {
            if (!row.Values.TryGetValue(key, out var value) || value is not string text || text.Length == 0)
            {
                continue;
            }
            if (!StructuredText.HasControl(text))
            {
                return text;
            }
            fallback ??= text;
        }
        return fallback;
    }

    private static Dictionary<string, object> BuildMessage(Job job, Row row)
    {
        var message = new Dictionary<string, object>
        {
            ["index"] = row.Index,
            ["id"] = row.Identity,
        };
        if (row.Data != null)
        {
            foreach (var pair in row.Data)
            {
                message[pair.Key] = pair.Value;
            }
        }

        object sender = null;
        if (job.IncludeSender && !string.IsNullOrEmpty(row.SenderIdentity))
        {
            job.SenderCache.TryGetValue(row.SenderIdentity, out var info);
            sender = new Dictionary<string, object>
            {
                ["identity"] = row.SenderIdentity,
                ["name"] = InfoValue(info, "name"),
                ["job"] = InfoValue(info, "job"),
            };
        }
        message["sender"] = sender;
        return message;
    }

    private static object InfoValue(Dictionary<string, object> info, string key) =>
        info != null && info.TryGetValue(key, out var value) ? value : null;

    // -------------------------------------------------------------- cleanup

    /// <summary>
    /// Closes channels a few at a time. The reply is produced only after the last channel
    /// is gone, so nothing of ours runs after the client's answer.
    /// </summary>
    private static void ContinueCleanup(Job job)
    {
        var budget = MaxActionsPerTick;
        var stopAt = Environment.TickCount64 + MaxMillisecondsPerTick;
        // Sweep normally holds a subset of Owned, but channels taken over from a stale job are
        // queued in Sweep only, so both lists must be drained before the reply is produced.
        while (budget-- > 0 && (job.Owned.Count > 0 || job.Sweep.Count > 0) &&
            Environment.TickCount64 < stopAt)
        {
            CloseOne(job);
        }

        if (job.Owned.Count > 0 || job.Sweep.Count > 0)
        {
            return; // continue next frame; still bounded by the watchdog margin
        }

        foreach (var value in job.SenderValues.Values)
        {
            try { value?.Dispose(); } catch { }
        }
        job.SenderValues.Clear();

        // Invariant: a job owns every channel it opened and closes all of them, so the
        // registry must be empty before the reply. Log (and clear) if that ever slips.
        if (Channels.Count != 0)
        {
            try
            {
                Plugin.Instance?.Log.LogWarning("[FmAgent] " + Channels.Count + " inbox channel(s) still registered after cleanup");
            }
            catch { }
            Channels.Clear();
        }

        _job = null;

        if (job.ReplyError != null)
        {
            job.Completion.TrySetException(job.ReplyError);
        }
        else
        {
            job.Completion.TrySetResult(job.Reply);
        }
    }

    private static bool CloseOne(Job job)
    {
        Channel channel = null;
        if (job.Sweep.Count > 0)
        {
            channel = job.Sweep[0];
            job.Sweep.RemoveAt(0);
        }
        else if (job.Owned.Count > 0)
        {
            channel = job.Owned[job.Owned.Count - 1];
        }
        if (channel == null)
        {
            return false;
        }
        CloseChannel(job, channel);
        return true;
    }

    private static void NoteTeardownFailure()
    {
        if (_teardownFailureLogged)
        {
            return;
        }
        _teardownFailureLogged = true;
        try
        {
            Plugin.Instance?.Log.LogWarning("[FmAgent] a private inbox binding node could not be removed; the game will release it with the session");
        }
        catch { }
    }

    /// <summary>
    /// Always tears the channel down: Unbind, Remove of its private root, dispose. Every
    /// channel owns its root (it is never shared with another channel or the game), so the
    /// upstream's "defer a never-delivered channel" rule is not needed here — and leaving
    /// nodes behind is what lets the game's own binding update wait on us.
    /// </summary>
    private static void CloseChannel(Job job, Channel channel)
    {
        job.Sweep.Remove(channel);
        job.Owned.Remove(channel);
        Channels.Remove(channel.Key.m_key);

        var bindings = _bindings;
        if (bindings != null)
        {
            try { bindings.Unbind(ref channel.Key, Callback()); } catch { NoteTeardownFailure(); }
            try { bindings.Remove(ref channel.Root); } catch { NoteTeardownFailure(); }
        }

        try { channel.Value?.Dispose(); } catch { }
        channel.Value = null;
        foreach (var retired in channel.Retired)
        {
            try { retired?.Dispose(); } catch { }
        }
        channel.Retired.Clear();
    }

    // ------------------------------------------------------------- channels

    private static Channel OpenChannel(Job job, InteropReference reference, Field field, InteropReference human, InteropReference team) =>
        OpenChannel(job, reference == null ? null : reference.TryCast<Il2CppSystem.Object>(), field, human, team);

    /// <summary>
    /// Opens a property channel on any binding source. The root is a typed value holding the
    /// source object itself (never a path under the parent channel: that shape froze the game).
    /// </summary>
    private static Channel OpenChannel(Job job, Il2CppSystem.Object source, Field field, InteropReference human, InteropReference team)
    {
        if (job.Owned.Count >= MaxOpenChannels)
        {
            throw new InvalidOperationException("inbox channel budget exceeded");
        }

        var bindings = BindingsInstance();
        var contexts = RequiredContexts(source, field.Id);
        var values = new List<KeyValuePair<string, TypedValue>>(contexts.Length);
        foreach (var name in contexts)
        {
            var value = ContextValue(name, human, team);
            if (value == null)
            {
                throw new ArgumentException("missing required context '" + name + "' for " + field.Key);
            }
            values.Add(new KeyValuePair<string, TypedValue>(name, value));
        }

        var rootPath = MakeSpan("FmAgentInbox" + SessionId + "r" + (++_nextRoot).ToString("x16"));
        var root = bindings.Create(ref rootPath, Bindings.NodeFlags.None);
        try
        {
            bindings.Set(ref root, MakeObjectTypedValue(source), Bindings.SetFlags.Default);
            foreach (var pair in values)
            {
                var contextPath = MakeSpan(pair.Key);
                bindings.Set(ref root, ref contextPath, pair.Value, Bindings.NodeFlags.None, Bindings.SetFlags.Default);
            }

            var relative = MakeSpan(PropertyName(field.Id));
            var key = bindings.Create(ref root, ref relative, Bindings.NodeFlags.None);
            var channel = new Channel { Key = key, Root = root, Name = field.Key, Field = field };
            Channels[key.m_key] = channel;
            job.Owned.Add(channel);
            try
            {
                // Bind only registers our callback. The game's own update loop delivers the
                // value; Bindings.Update() is deliberately never called here.
                bindings.Bind(ref key, bindings.TryCast<Il2CppSystem.Object>(), Callback());
            }
            catch
            {
                Channels.Remove(key.m_key);
                job.Owned.Remove(channel);
                throw;
            }
            return channel;
        }
        catch
        {
            try { bindings.Remove(ref root); } catch { }
            throw;
        }
    }

    private static Channel TryOpenChannel(Job job, InteropReference reference, Field field, InteropReference human, InteropReference team) =>
        TryOpenChannel(job, reference == null ? null : reference.TryCast<Il2CppSystem.Object>(), field, human, team);

    private static Channel TryOpenChannel(Job job, Il2CppSystem.Object source, Field field, InteropReference human, InteropReference team)
    {
        try
        {
            return OpenChannel(job, source, field, human, team);
        }
        catch
        {
            return null; // absent/unsupported property => null, never a guess
        }
    }

    private static bool Accepts(InteropReference reference, uint property)
    {
        try { return reference.AcceptsProperty(property); } catch { return true; }
    }

    private static TypedValue LiveListValue(Job job)
    {
        try
        {
            if (job.ListChannel == null)
            {
                return null;
            }
            var bindings = BindingsInstance();
            var key = job.ListChannel.Key;
            var node = bindings.GetNode(ref key);
            return node?.Value;
        }
        catch
        {
            return null;
        }
    }

    private static int CurrentTotal(Job job)
    {
        var live = LiveListValue(job);
        if (live != null && !live.IsNull)
        {
            try { return CountOf(live); } catch { }
        }
        try
        {
            if (job.ListChannel != null && job.ListChannel.Ready &&
                job.ListChannel.Value != null && !job.ListChannel.Value.IsNull)
            {
                return CountOf(job.ListChannel.Value);
            }
        }
        catch { }
        return job.Total;
    }

    private static Row RowAt(Job job, int index)
    {
        if (job.ListChannel == null || !job.ListChannel.Ready)
        {
            return null;
        }

        var live = LiveListValue(job);
        var reference = ReferenceAtIndex(live, index) ?? ReferenceAtIndex(job.ListChannel.Value, index);
        if (reference == null)
        {
            NoteUnresolvableRow(job, index, live);
            return null;
        }

        var row = new Row { Index = index, Reference = reference };
        try { row.Identity = reference.GetPersistentIdentity(); } catch { row.Identity = null; }
        return row;
    }

    private static InteropReference ReferenceAtIndex(TypedValue container, int index)
    {
        if (container == null || container.IsNull)
        {
            return null;
        }
        try
        {
            var entry = ResolveRow(container, index);
            return Raw(entry)?.TryCast<InteropReference>();
        }
        catch
        {
            return null;
        }
    }

    private static void NoteUnresolvableRow(Job job, int index, TypedValue live)
    {
        if (job.LoggedRowShape)
        {
            return;
        }
        job.LoggedRowShape = true;
        try
        {
            var containerType = "unavailable";
            var entryType = "absent";
            string entryText = null;
            if (live != null && !live.IsNull)
            {
                try { containerType = Raw(live)?.GetIl2CppType().FullName ?? "?"; } catch { }
                try
                {
                    var entry = ResolveRow(live, index);
                    if (entry != null)
                    {
                        entryType = entry.IsNull ? "null" : entry.DataType?.FullName ?? "?";
                        try { entryText = Clip(entry.AsString()); } catch { }
                    }
                }
                catch { }
            }
            Plugin.Instance?.Log.LogWarning("[FmAgent] inbox row " + index +
                " is not resolvable yet: container=" + containerType + ", entry=" + entryType +
                (string.IsNullOrEmpty(entryText) ? "" : ", text='" + entryText + "'"));
        }
        catch { }
    }

    // ------------------------------------------------------------- contexts

    private static string[] RequiredContexts(InteropReference reference, uint property) =>
        RequiredContexts(reference == null ? null : reference.TryCast<Il2CppSystem.Object>(), property);

    /// <summary>
    /// The contexts a property declares, read from the source's static interop metadata
    /// (<c>GetContextsInternal</c>), which works for data references that are not
    /// <c>InteropReference</c>. Only a real <c>InteropReference</c> falls back to its instance
    /// <c>GetContexts</c>.
    /// </summary>
    private static string[] RequiredContexts(Il2CppSystem.Object source, uint property)
    {
        var type = RuntimeTypeOf(source);
        var cacheKey = (type.FullName ?? "?") + "|" + property.ToString(CultureInfo.InvariantCulture);
        if (ContextCache.TryGetValue(cacheKey, out var cached))
        {
            return cached;
        }

        var contexts = new Il2CppSystem.Collections.Generic.List<ContextID>();
        MethodInfo method = null;
        try
        {
            foreach (var candidate in type.GetMethods(BindingFlags.Public | BindingFlags.Static))
            {
                if (candidate.Name == "GetContextsInternal" && candidate.GetParameters().Length == 2)
                {
                    method = candidate;
                    break;
                }
            }
        }
        catch
        {
            method = null;
        }

        var interop = source == null ? null : source.TryCast<InteropReference>();
        if (method != null)
        {
            var invoked = false;
            try
            {
                method.Invoke(null, new object[] { property, contexts });
                invoked = true;
            }
            catch
            {
                invoked = false;
            }
            if (!invoked)
            {
                try { interop?.GetContexts(property, contexts); } catch { }
            }
        }
        else
        {
            try { interop?.GetContexts(property, contexts); } catch { }
        }

        var names = new string[contexts.Count];
        for (var i = 0; i < contexts.Count; i++)
        {
            names[i] = contexts[i].ToString().Split(':')[0];
        }
        if (ContextCache.Count < 512)
        {
            ContextCache[cacheKey] = names;
        }
        return names;
    }

    private static TypedValue ContextValue(string name, InteropReference human, InteropReference team)
    {
        switch ((name ?? string.Empty).ToLowerInvariant())
        {
            case "human":
                return human == null ? null : MakeObjectTypedValue(human);
            case "team":
                return team == null ? null : MakeObjectTypedValue(team);
            case "stringtype":
                return TypedValue.Create(string.Empty);
            case "portalmessagestab":
                return TypedValue.Create(0);
            default:
                return null;
        }
    }

    /// <summary>
    /// Resolves the concrete interop class of a value. <c>GetType()</c> is the CLR proxy
    /// requested by <c>TryCast</c> (usually <c>InteropReference</c>), while the static
    /// metadata methods live on the real type (<c>FM.UI.NewsItemReference</c> or a plain
    /// data-reference type such as <c>FM.UI.SpeakToActionsReference</c>).
    /// </summary>
    private static Type RuntimeTypeOf(InteropReference reference) =>
        RuntimeTypeOf(reference == null ? null : reference.TryCast<Il2CppSystem.Object>());

    private static Type RuntimeTypeOf(Il2CppSystem.Object source)
    {
        try
        {
            var fullName = source.GetIl2CppType().FullName;
            var type = RuntimeTypes.FindType(fullName);
            if (type != null)
            {
                return type;
            }
        }
        catch { }
        try { return source.GetType(); } catch { return typeof(Il2CppSystem.Object); }
    }

    // ------------------------------------------------------------- callbacks

    private static Bindings GetBindings()
    {
        if (_bindings != null)
        {
            return _bindings;
        }
        var subsystem = SI.Core.GameSubsystems.Get<SI.Bindable.BindingSubsystem>();
        if (subsystem == null)
        {
            throw new InvalidOperationException("Binding subsystem is unavailable");
        }
        _bindings = subsystem;
        return _bindings;
    }

    internal static Bindings BindingsInstance() => GetBindings();

    private static Bindings.ValueChangedCallback Callback()
    {
        if (_callback == null)
        {
            _callback = DelegateSupport.ConvertDelegate<Bindings.ValueChangedCallback>(
                new Action<Bindings.Key, TypedValue>(OnValueChanged));
        }
        return _callback;
    }

    private static void OnValueChanged(Bindings.Key key, TypedValue value)
    {
        try
        {
            if (!Channels.TryGetValue(key.m_key, out var channel))
            {
                return;
            }
            var copy = value == null ? null : TypedValue.CreateCopyFrom(value);
            var previous = channel.Value;
            channel.Value = copy;
            channel.Ready = true;
            // Keep earlier snapshots alive until the request ends: a row reference read from
            // the old list value must not dangle if the game pushes an update mid-read.
            if (previous != null && !ReferenceEquals(previous, copy))
            {
                channel.Retired.Add(previous);
            }
        }
        catch
        {
            // A callback must never abort the game thread.
        }
    }

    // ----------------------------------------------------------- find human

    /// <summary>
    /// Finds the active manager without a big scan on every request: a cached node key,
    /// then the "Human" binding path, then a one-time bounded breadth-first walk.
    /// </summary>
    private static InteropReference FindHuman()
    {
        var bindings = BindingsInstance();

        if (_humanKey != 0)
        {
            try
            {
                var key = new Bindings.Key(_humanKey);
                if (bindings.Exists(ref key))
                {
                    var value = bindings.Get(ref key);
                    var reference = Raw(value)?.TryCast<FM.UI.PersonReference>();
                    if (reference != null)
                    {
                        return reference;
                    }
                }
            }
            catch { }
            _humanKey = 0;
        }

        try
        {
            var value = bindings.Get(MakeSpan("Human"));
            var reference = Raw(value)?.TryCast<FM.UI.PersonReference>();
            if (reference != null)
            {
                return reference;
            }
        }
        catch { }

        return WalkForHuman(bindings);
    }

    private static InteropReference WalkForHuman(Bindings bindings)
    {
        var root = bindings.RootNode;
        if (root == null)
        {
            throw new InvalidOperationException("the binding tree is unavailable");
        }

        var queue = new Queue<(IReadOnlyNode Node, int Depth)>();
        queue.Enqueue((root, 0));
        var visited = 0;
        while (queue.Count > 0 && visited < MaxWalkNodes)
        {
            var (node, depth) = queue.Dequeue();
            visited++;
            if (node == null)
            {
                continue;
            }

            string name;
            try { name = node.Name; } catch { continue; }

            if (!string.IsNullOrEmpty(name) && name.StartsWith("FmAgentInbox", StringComparison.Ordinal))
            {
                continue; // never treat our own subscription roots as the manager
            }
            if (name == "Human")
            {
                var reference = Raw(node.Value)?.TryCast<FM.UI.PersonReference>();
                if (reference != null)
                {
                    try { _humanKey = node.Key.m_key; } catch { }
                    return reference;
                }
            }
            if (depth >= MaxWalkDepth)
            {
                continue;
            }

            IReadOnlyNode child;
            try { child = node.FirstChild; } catch { continue; }
            while (child != null && queue.Count < MaxWalkNodes * 2)
            {
                queue.Enqueue((child, depth + 1));
                try { child = child.NextSibling; } catch { break; }
            }
        }

        throw new InvalidOperationException("no active manager reference (no 'Human' binding node; load a save)");
    }

    // ---------------------------------------------------------- fields setup

    /// <summary>
    /// The cheap triage set is the default; the rest of the row is only read when the
    /// request asks for it (<c>"detail": true</c>).
    /// </summary>
    private static void BuildListFields(Job job)
    {
        AddField(job.Fields, "ManagerTaskTitle");
        AddField(job.Fields, "DynamicTitle");
        AddField(job.Fields, "NewsTitleString");
        AddField(job.Fields, "NewsFirstBubbleSpeechString");
        AddField(job.Fields, "NewsBodyString");
        AddField(job.Fields, "NewsItemHasBeenRead");
        AddField(job.Fields, "CanRespond");
        AddField(job.Fields, "NewsHasResponded");

        if (job.IncludeDetail)
        {
            AddField(job.Fields, "NewsItemIsImportant");
            AddField(job.Fields, "NewsItemIsPriority");
            AddField(job.Fields, "NewsItemTimeSent");
            AddField(job.Fields, "NewsItemAgeString");
            AddField(job.Fields, "ManagerTaskDeadlineDateText");
            AddField(job.Fields, "NewsItemAction");
            AddField(job.Fields, "AttachmentsNewsItem");
            AddField(job.Fields, "SpeakTo");
        }

        if (job.IncludeSender)
        {
            AddField(job.Fields, "NewsPersonSender");
        }
    }

    private static void AddField(List<Field> fields, string name)
    {
        var field = new Field { Key = name, Kind = FieldKind.Value };
        if (TryProperty(field))
        {
            fields.Add(field);
        }
    }

    private static bool TryProperty(Field field)
    {
        try
        {
            field.Id = PropertyId(field.Key);
            return true;
        }
        catch
        {
            return false;
        }
    }

    /// <summary>
    /// Resolves a chain link's property id from the source's own property list, matching the
    /// name the upstream client matches. A <c>DynamicReference</c> accepts only its actual
    /// record keys, so the global registry id is not necessarily accepted by the source.
    /// </summary>
    private static uint? SourcePropertyId(Il2CppSystem.Object source, string name)
    {
        if (source == null || string.IsNullOrEmpty(name))
        {
            return null;
        }
        try
        {
            var data = source.TryCast<SI.Bindable.Reference.Core.IDataReference>();
            if (data == null)
            {
                return null;
            }
            var properties = new Il2CppSystem.Collections.Generic.List<PropertyID>();
            data.GetProperties(properties);
            for (var i = 0; i < properties.Count; i++)
            {
                var id = properties[i].id;
                if (PropertyName(id) == name)
                {
                    return id;
                }
            }
        }
        catch
        {
            // The source did not list its properties: fall back to the global registry.
        }
        return null;
    }

    internal static List<KeyValuePair<uint, string>> EnumerateProperties(InteropReference reference, int cap)
    {
        var result = new List<KeyValuePair<uint, string>>();
        var properties = new Il2CppSystem.Collections.Generic.List<PropertyID>();
        reference.GetProperties(properties);
        for (var i = 0; i < properties.Count && result.Count < cap; i++)
        {
            var id = properties[i].id;
            var name = PropertyName(id);
            if (string.IsNullOrEmpty(name))
            {
                continue;
            }
            result.Add(new KeyValuePair<uint, string>(id, name));
        }
        return result;
    }

    private static void EnumerateFields(Job job, InteropReference row)
    {
        var seen = new Dictionary<string, int>(StringComparer.Ordinal);
        foreach (var property in EnumerateProperties(row, 256))
        {
            if (job.Fields.Count >= MaxProperties)
            {
                break;
            }
            var name = property.Value;
            if (seen.TryGetValue(name, out var count))
            {
                seen[name] = count + 1;
                name = name + "#" + (count + 1);
            }
            else
            {
                seen[name] = 1;
            }
            job.Fields.Add(new Field { Key = name, Id = property.Key, Kind = FieldKind.Value });
        }
    }

    // -------------------------------------------------------------- records

    /// <summary>
    /// A response row is a plain <c>SI.Core.Record</c> keyed by property id. Scalars and
    /// dates are not records (same guard as the upstream <c>Record(TypedValue)</c>).
    /// </summary>
    private static SI.Core.Record RecordOf(TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            var type = value.DataType?.FullName ?? string.Empty;
            if (type == "SI.Core.DynamicNumber" || type == "FM.GamePlugin.GameDate" ||
                type.StartsWith("System.", StringComparison.Ordinal))
            {
                return null;
            }
            return value.Get()?.TryCast<SI.Core.Record>();
        }
        catch
        {
            return null;
        }
    }

    /// <summary>Name -> id, or null when this build does not register the name.</summary>
    private static uint? TryPropertyId(string name)
    {
        try
        {
            return PropertyId(name);
        }
        catch
        {
            return null;
        }
    }

    private static TypedValue RecordValue(SI.Core.Record record, uint id)
    {
        if (record == null)
        {
            return null;
        }
        try
        {
            return record.TryGetValue(id, out var value) ? value : null;
        }
        catch
        {
            return null;
        }
    }

    /// <summary>Raw text of a named record field; null when the name or value is absent.</summary>
    private static string RecordScalar(SI.Core.Record record, string name)
    {
        var id = TryPropertyId(name);
        if (!id.HasValue)
        {
            return null;
        }
        var value = RecordValue(record, id.Value);
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            return value.AsString();
        }
        catch
        {
            return null;
        }
    }

    /// <summary>Display text of a named record field; every label passes StructuredText.</summary>
    private static string RecordText(SI.Core.Record record, string name)
    {
        var raw = RecordScalar(record, name);
        return raw == null ? null : StructuredText.Unpack(raw);
    }

    private static int? RecordInt(SI.Core.Record record, string name)
    {
        var id = TryPropertyId(name);
        return id.HasValue ? RecordInt(record, id.Value) : null;
    }

    private static int? RecordInt(SI.Core.Record record, uint id)
    {
        var value = RecordValue(record, id);
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            return int.TryParse(value.AsString(), NumberStyles.Integer, CultureInfo.InvariantCulture,
                out var parsed) ? parsed : (int?)null;
        }
        catch
        {
            return null;
        }
    }

    /// <summary>An absent or malformed flag is false, never an error.</summary>
    private static bool RecordFlag(SI.Core.Record record, string name)
    {
        var text = RecordScalar(record, name);
        return text != null && bool.TryParse(text, out var flag) && flag;
    }

    /// <summary>Whether a named record field exists and holds a non-null value.</summary>
    private static bool HasRecordField(SI.Core.Record record, string name)
    {
        var id = TryPropertyId(name);
        if (!id.HasValue)
        {
            return false;
        }
        var value = RecordValue(record, id.Value);
        return value != null && !value.IsNull;
    }

    // -------------------------------------------------------------- scalars

    private static string CleanString(TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        string raw;
        try { raw = value.AsString(); } catch { return null; }
        return raw == null ? null : StructuredText.Unpack(raw);
    }

    private static bool? ParseBool(TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            return bool.TryParse(value.AsString(), out var parsed) ? parsed : (bool?)null;
        }
        catch
        {
            return null;
        }
    }

    private static int? ParseInt(TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            if (!long.TryParse(value.AsString(), NumberStyles.Integer, CultureInfo.InvariantCulture, out var parsed))
            {
                return null;
            }
            if (parsed < int.MinValue || parsed > int.MaxValue)
            {
                return null;
            }
            return (int)parsed;
        }
        catch
        {
            return null;
        }
    }

    private static string IdentityOf(TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            var reference = Raw(value)?.TryCast<InteropReference>();
            return reference?.GetPersistentIdentity();
        }
        catch
        {
            return null;
        }
    }

    private static bool? AttachmentPresence(TypedValue value)
    {
        if (value == null)
        {
            return null;
        }
        if (value.IsNull)
        {
            return false;
        }
        try
        {
            var raw = Raw(value);
            var list = raw?.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
            if (list != null)
            {
                return list.Count > 0;
            }
            var record = raw?.TryCast<SI.Core.Record>();
            if (record != null)
            {
                return record.Count > 0;
            }
        }
        catch { }
        return true;
    }

    private static int CountOf(TypedValue value)
    {
        var raw = Raw(value);
        if (raw == null)
        {
            throw new InvalidOperationException("the complete inbox is not a container");
        }
        var list = raw.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
        if (list != null)
        {
            return list.Count;
        }
        var record = raw.TryCast<SI.Core.Record>();
        if (record != null)
        {
            return record.Count;
        }
        throw new InvalidOperationException("the complete inbox has unexpected type " + TypeName(raw));
    }

    private static TypedValue ResolveRow(TypedValue value, int index)
    {
        var raw = Raw(value);
        if (raw == null)
        {
            throw new InvalidOperationException("the complete inbox is empty");
        }
        var record = raw.TryCast<SI.Core.Record>();
        if (record != null && record.TryGetValue((uint)index, out var item))
        {
            return item;
        }
        var list = raw.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
        if (list != null && index >= 0 && index < list.Count)
        {
            return list[index];
        }
        throw new InvalidOperationException("inbox row " + index + " is not present");
    }

    /// <summary>
    /// Walks into a value along a '/'-separated path, as the upstream <c>ResolveValue</c> does:
    /// each part is a record property id (0x hex or decimal) or a list index. A part that does
    /// not fit the value's shape is an error, never a guess.
    /// </summary>
    private static TypedValue ResolveValue(TypedValue value, string path)
    {
        foreach (var part in (path ?? string.Empty).Split('/', StringSplitOptions.RemoveEmptyEntries))
        {
            var raw = Raw(value);
            var record = raw?.TryCast<SI.Core.Record>();
            if (record != null)
            {
                var key = ParseId(part);
                if (!record.TryGetValue(key, out value))
                {
                    throw new ArgumentException("Record property not found: " + part);
                }
                continue;
            }
            var list = raw?.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
            if (list != null && int.TryParse(part, NumberStyles.Integer, CultureInfo.InvariantCulture, out var index) &&
                index >= 0 && index < list.Count)
            {
                value = list[index];
                continue;
            }
            throw new ArgumentException("Path is not a record property or list index: " + part);
        }
        return value;
    }

    /// <summary>The same walk from an opened channel: a channel awaiting the game has no value.</summary>
    private static TypedValue ResolveValue(Channel channel, string path)
    {
        if (channel == null || !channel.Ready)
        {
            throw new InvalidOperationException("the channel is awaiting a native response");
        }
        var value = channel.Value;
        if (value == null)
        {
            throw new InvalidOperationException("the channel is awaiting a native response");
        }
        return ResolveValue(value, path);
    }

    /// <summary>A record path part: 0x-prefixed hex or decimal, invariant culture.</summary>
    private static uint ParseId(string text)
    {
        text ??= string.Empty;
        return text.StartsWith("0x", StringComparison.OrdinalIgnoreCase)
            ? uint.Parse(text.Substring(2), NumberStyles.HexNumber, CultureInfo.InvariantCulture)
            : uint.Parse(text, CultureInfo.InvariantCulture);
    }

    // ----------------------------------------------------------- value text

    private static string DescribeValue(TypedValue value, int depth = 2)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        try
        {
            var type = value.DataType?.FullName ?? "unknown";
            if (IsScalar(type))
            {
                return Clip(value.AsString());
            }
            var raw = Raw(value);
            if (raw == null)
            {
                return Clip(value.AsString());
            }
            var reference = raw.TryCast<InteropReference>();
            if (reference != null)
            {
                var identity = null as string;
                try { identity = reference.GetPersistentIdentity(); } catch { }
                return Clip(TypeName(reference) + (identity == null ? "" : "@" + identity));
            }
            if (depth <= 0)
            {
                return Clip("<" + type + ">");
            }
            var record = raw.TryCast<SI.Core.Record>();
            if (record != null)
            {
                var text = new StringBuilder("{");
                var keys = record.Keys.GetEnumerator();
                var count = 0;
                while (keys.MoveNext() && count < 16)
                {
                    var key = keys.Current;
                    if (count > 0) text.Append(',');
                    text.Append("0x").Append(key.ToString("x8")).Append('=').Append(DescribeValue(record[key], depth - 1));
                    count++;
                }
                if (record.Count > count) text.Append(",...");
                text.Append('}');
                return Clip(text.ToString());
            }
            var list = raw.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
            if (list != null)
            {
                var text = new StringBuilder("[");
                for (var i = 0; i < list.Count && i < 16; i++)
                {
                    if (i > 0) text.Append(',');
                    text.Append(DescribeValue(list[i], depth - 1));
                }
                if (list.Count > 16) text.Append(",...");
                text.Append(']');
                return Clip(text.ToString());
            }
            return Clip(value.AsString());
        }
        catch
        {
            return null;
        }
    }

    private static bool IsScalar(string type)
    {
        return type == "SI.Core.DynamicNumber" || type == "FM.GamePlugin.GameDate" ||
               type == "System.String" || type == "System.Boolean" ||
               type.StartsWith("System.Int", StringComparison.Ordinal) ||
               type.StartsWith("System.UInt", StringComparison.Ordinal) ||
               type == "System.Single" || type == "System.Double" ||
               type == "System.Byte" || type == "System.SByte" || type == "System.Char";
    }

    private static string Clip(string text)
    {
        if (text == null || text.Length <= MaxTextChars)
        {
            return text;
        }
        return text.Substring(0, MaxTextChars) + "…";
    }

    private static string TypeName(Il2CppSystem.Object value)
    {
        try { return value.GetIl2CppType().FullName; } catch { return "?"; }
    }

    // ------------------------------------------------------------ plumbing

    public static Il2CppSystem.ReadOnlySpan<char> MakeSpan(string text)
    {
        text ??= string.Empty;
        var array = new Il2CppInterop.Runtime.InteropTypes.Arrays.Il2CppStructArray<char>(text.Length);
        for (var i = 0; i < text.Length; i++)
        {
            array[i] = text[i];
        }
        return new Il2CppSystem.ReadOnlySpan<char>(array);
    }

    internal static TypedValue MakeObjectTypedValue(object value)
    {
        var baseValue = (Il2CppObjectBase)value;
        try
        {
            return TypedValue.Create<Il2CppSystem.Object>(baseValue.TryCast<Il2CppSystem.Object>());
        }
        catch
        {
            var referenceValue = TypedValue.GetReferenceTypedValue();
            referenceValue.SetValue(baseValue.TryCast<Il2CppSystem.Object>());
            return referenceValue;
        }
    }

    // Values whose managed box is not a reference (numbers/dates) must not be cast.
    internal static Il2CppSystem.Object Raw(TypedValue value)
    {
        if (value == null || value.IsNull)
        {
            return null;
        }
        var type = value.DataType?.FullName;
        if (type == "SI.Core.DynamicNumber" || type == "FM.GamePlugin.GameDate")
        {
            return null;
        }
        return value.Get();
    }

    private static InteropReference ReferenceOf(Channel channel)
    {
        if (channel == null || !channel.Ready || channel.Value == null || channel.Value.IsNull)
        {
            return null;
        }
        try
        {
            return Raw(channel.Value)?.TryCast<InteropReference>();
        }
        catch
        {
            return null;
        }
    }

    // ---------------------------------------------------- property registry

    private static PropertyIdentifierSet Registry()
    {
        if (_registry != null)
        {
            return _registry;
        }
        _registry = PropertyIdentifierSet.Instance;
        if (_registry == null)
        {
            throw new InvalidOperationException("the game property registry is unavailable");
        }
        return _registry;
    }

    /// <summary>
    /// Name -> id through the game's registry hash lookup (one native call). The old
    /// upstream-style enumeration of every registered property is only a fallback: it reads
    /// the name of every entry and is far too much work to do at request start.
    /// </summary>
    private static uint PropertyId(string name)
    {
        if (PropertyIdCache.TryGetValue(name, out var cached))
        {
            return cached;
        }

        try
        {
            var id = Registry().GetID(MakeSpan(name));
            if (id.id != 0 && !(id == PropertyID.Invalid))
            {
                if (PropertyIdCache.Count < 512)
                {
                    PropertyIdCache[name] = id.id;
                }
                return id.id;
            }
        }
        catch
        {
            // Fall through to the registry table.
        }

        EnsurePropertyMap();
        if (PropertyIdsByName.TryGetValue(name, out var known))
        {
            return known;
        }
        throw new ArgumentException("unknown game property: " + name);
    }

    internal static string PropertyName(uint id)
    {
        try
        {
            var info = Registry().GetInfo(id);
            var name = info?.Name;
            if (!string.IsNullOrEmpty(name))
            {
                return name.Split(':')[0];
            }
        }
        catch
        {
            // Fall through to the map / PropertyID.
        }

        if (PropertyNamesById.TryGetValue(id, out var known) && !string.IsNullOrEmpty(known))
        {
            return known.Split(':')[0];
        }
        try
        {
            return new PropertyID(id).ToString().Split(':')[0];
        }
        catch
        {
            return "0x" + id.ToString("x8");
        }
    }

    private static void EnsurePropertyMap()
    {
        if (PropertyIdsByName.Count > 0)
        {
            return;
        }
        var registry = Registry();
        foreach (var pair in registry.m_idToInfo)
        {
            var name = pair.Value?.Name;
            if (string.IsNullOrEmpty(name))
            {
                continue;
            }
            PropertyIdsByName.TryAdd(name, pair.Key);
            PropertyNamesById.TryAdd(pair.Key, name);
        }
    }
}
