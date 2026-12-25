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
/// (MadDogFG/fm27-assistant-mcp; notice in THIRD_PARTY_NOTICES.md): the list is a native property channel opened on the
/// active <c>human</c> reference, and each row is a <c>FM.UI.NewsItemReference</c> whose
/// fields are further property channels keyed by row index.
///
/// Scheduling and ownership (see docs/invariants.md):
///  * an idle tick performs only a null check;
///  * work is sliced using action counts and a cooperative time budget (not a bound on a
///    single native call). One job owns at most MaxOpenChannels registered channels;
///  * the normal reply follows budgeted managed cleanup. A stale job fails immediately and
///    hands its pending channels to its successor; native Unbind/Remove are best effort;
///  * the watchdog uses elapsed time, not frame count, and never interrupts build/cleanup;
///  * the game's own Bindings.Update() is never called here.
/// </summary>
internal static partial class Inbox
{
    // Per-frame and lifetime budgets. These are deliberately small and counted, not timed:
    // a "counted" budget cannot be fooled by a fast or slow frame, and it never sleeps.
    private const int MaxActionsPerTick = 8;    // channel open/close/read units per Update
    // Cooperative wall-clock budget. One channel open can cost a few milliseconds, so counting actions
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
        Mark,
        Respond,
        Board,
        Values,
        Tactics,
        Lineup,
        Adverts,
        WorkPermit,
        NewGenFlags,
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
        Mark,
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
        // tactics_set: the bound TacticReference, then one SetValue per field.
        TacticsSource,
        TacticsWrite,
        // lineup_read: the bound TacticReference's slot lists, one property channel at a
        // time, then the single-value slot properties read directly.
        LineupSource,
        LineupLists,
        LineupScalars,
        LineupPitch,
        Adverts,
        WorkPermit,
        NewGenFlags,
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
        public MarkState Mark;
        public AdvertsState Adverts;
        public WorkPermitState WorkPermit;
        public NewGenFlagsState NewGenFlags;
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
        public bool TeamReportedAbsent;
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

        // Tactics: the bound tactic instance and the writes the caller asked for.
        public Il2CppSystem.Object TacticsCursor;
        public bool TacticsSourceTried;
        public int TacticsWriteCursor;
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
        public int ValueSegment;
        public Il2CppSystem.Object ValueSource;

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
    /// Read-only: how many of the bound team selection's player slots the game reports, and
    /// which player each slot holds where the property channels deliver one. Nothing is sent,
    /// set or clicked; every number in the reply comes from a value the game delivered, and a
    /// shape this build cannot count is reported as unverified instead of guessed.
    /// </summary>
    public static Task<object> BeginLineup() => BeginJob(Mode.Lineup, false, false).Completion.Task;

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
                if (takeOver.WorkPermit != null)
                {
                    foreach (var entry in takeOver.WorkPermit.PendingChunk)
                    {
                        if (entry.Channel != null && handed.Add(entry.Channel))
                        {
                            job.Sweep.Add(entry.Channel);
                        }
                    }
                    takeOver.WorkPermit.PendingChunk.Clear();
                    foreach (var value in takeOver.WorkPermit.RetainedValues)
                    {
                        try { value?.Dispose(); } catch { }
                    }
                    takeOver.WorkPermit.RetainedValues.Clear();
                }
                if (takeOver.NewGenFlags != null)
                {
                    foreach (var entry in takeOver.NewGenFlags.Pending)
                    {
                        if (entry.Channel != null && handed.Add(entry.Channel))
                        {
                            job.Sweep.Add(entry.Channel);
                        }
                    }
                    takeOver.NewGenFlags.Pending.Clear();
                    foreach (var value in takeOver.NewGenFlags.Retained)
                    {
                        try { value?.Dispose(); } catch { }
                    }
                    takeOver.NewGenFlags.Retained.Clear();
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
        if (InboxWatchdog.Expired(job.Step == Step.Build, Environment.TickCount64, job.Deadline))
        {
            // A paged read may finish partial; a mark never treats a timeout as success.
            Abort(job, job.Mark == null ? null : MarkTimeout(job.Mark));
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
                case Step.Mark: progressed = MarkStep(job); break;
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
                case Step.LineupSource: progressed = LineupSourceStep(job); break;
                case Step.LineupLists: progressed = LineupListsStep(job); break;
                case Step.LineupScalars: progressed = LineupScalarsStep(job); break;
                case Step.LineupPitch: progressed = LineupPitchStep(job, stopAt); break;
                case Step.Adverts: progressed = AdvertsStep(job); break;
                case Step.WorkPermit: progressed = WorkPermitStep(job); break;
                case Step.NewGenFlags: progressed = NewGenFlagsStep(job); break;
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
        job.Human = FindHuman();
        job.Step = job.Mode switch
        {
            Mode.Board => Step.BoardChain,
            Mode.Values => Step.ValuesClub,
            _ => Step.Team,
        };
        return true;
    }

    private static Step AfterTeamStep(Mode mode) => mode switch
    {
        Mode.Adverts => Step.Adverts,
        Mode.WorkPermit => Step.WorkPermit,
        Mode.NewGenFlags => Step.NewGenFlags,
        _ => Step.List,
    };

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
                job.Step = AfterTeamStep(job.Mode);
            }
            return true;
        }

        var teamValue = job.TeamChannel?.Value;
        if (job.TeamChannel?.Ready == true && teamValue != null)
        {
            // Only a native null value confirms "no team". A missing callback, a
            // pending channel or an unexpected payload is not proof of unemployment.
            job.TeamReportedAbsent = teamValue.IsNull;
            if (!job.TeamReportedAbsent)
            {
                job.Team = ReferenceOf(job.TeamChannel)
                    ?? throw new InvalidOperationException("the manager's Team was not a reference");
            }
            job.Step = AfterTeamStep(job.Mode);
            return true;
        }

        // A build whose list doesn't declare a team context can still open it.
        if (job.TeamChannel == null || Environment.TickCount64 - job.TeamStartedAt >= TeamTimeoutMs)
        {
            if (job.TeamChannel != null)
            {
                job.Sweep.Add(job.TeamChannel);
                job.TeamChannel = null;
            }
            job.Step = AfterTeamStep(job.Mode);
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

        // A callback can arrive before the list value. Only a native list or record
        // (including an actual empty one) is evidence of how many messages there are.
        var total = job.ListChannel.Ready ? ObservedListCount(job) : null;
        if (!total.HasValue)
        {
            if (Environment.TickCount64 - job.ListStartedAt >= ListTimeoutMs)
            {
                throw new TimeoutException("the complete inbox was not delivered by the game");
            }
            return false;
        }

        job.Total = total.Value;
        job.Step = job.Mode switch
        {
            Mode.List => Step.Unread,
            Mode.Fields => Step.Rows,
            Mode.Mark => Step.Mark,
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
}
