# FmAgent (BepInEx 6 / IL2CPP)

FmAgent is the BepInEx bridge plugin for Football Manager 27. It listens on loopback TCP
and runs requests on the game's main thread through `Update`. The MCP server and the
desktop app compose game actions from these primitives and the legacy composite ops.
See the [live architecture](../docs/architecture.md).

## Layout

| Folder | What is in it |
|---|---|
| `Bridge/` | The plugin entry point, the loopback socket and op dispatch (`TcpBridge.cs`), runtime type lookups, structured strings |
| `Primitives/` | The bridge primitives of ADR 0011: `send_event`, `ui_find` / `ui_press` / `ui_set_value`, `ui_bindings`, `binding_value`, `translations` and `interop_event_ids` |
| `Ops/` | One file per named bridge op: `continue_game`, `game_state`, `load_last_save`, `open_tab`, `save_game`, `squad_read` |
| `Discovery/` | Instruments that find what the game exposes: the UI probe and dump, `reference_fields`, the event log |
| `Inbox/` | The `Inbox` class and its partials: the inbox ops plus `board_requests`, `club_values`, `tactics_set`, `lineup_read` (with its pitch reader, `PitchLineup.cs`) |
| `tests/` | The standalone structured-string test project |

## Build

Build against an FM27 install with BepInEx in `BepInEx/core/` and the assemblies it generates
in `BepInEx/interop/` on first launch. Use a .NET SDK that can target `net6.0`.

```sh
./build.sh                 # or: dotnet build -c Release -o dist
```

Set `FM_GAME_DIR` (or `-p:FmGameDir=...`) if the game lives elsewhere; all
references are `HintPath`s with `<Private>false</Private>`, no NuGet packages.

The structured-string helper has a dependency-free unit test suite:

```sh
dotnet run -c Release --project tests/StructuredTextTests
```

A maintainer can build the ZIP companion with
[`tools/dev/package-plugin.sh`](../tools/dev/package-plugin.sh) from the checkout.
See the [release packaging steps](../docs/install.md#packaging-the-plugin-for-a-release).

## Install

From the checkout run `fm-mcp setup --plugin plugin/dist/FmAgent.dll` with the game closed.
It installs the DLL into `BepInEx/plugins/FmAgent/`. A manual install can copy the DLL to
that same directory. Check platform-specific launch options and run `fm-mcp doctor` using
the [installation guide](../docs/install.md).

The listener is `127.0.0.1:27127` by default, with one JSON object per line and one active
client at a time. Set `FM_BRIDGE_PORT` in the game's environment to change the listener and
`FM_BRIDGE_ADDR` in the client to match.

The sections below document raw bridge ops. Their arguments can differ from the
[MCP tool schemas](../docs/mcp.md#backends-and-tool-discovery).

## Inbox

The read ops below never send an event, write a property or touch the UI. `inbox_respond` is the
one write op, and it is gated twice; see its section.

The bridge can read the live manager inbox without sending a native event, writing a
property or touching the UI. Both ops open a property channel on the active `human`
reference (found from the game's Bindings tree: cached node key, then the `Human` path,
then a one-time bounded walk), open
`HumanPortalFilteredMessages` with the same contexts the upstream client uses
(`human`/`Human`, `team`/`Team`, `StringType: ""`, `PortalMessagesTab: 0`), and then read
each row's fields by name through the game's property registry (never a hardcoded id).

Rows are resolved from the subscription's **live value** (re-read from the binding node as
each row starts, the way upstream's `NewsCommands.Target(inbox, path)` does), with the
snapshot the callback kept as fallback — the streamed list fills entries progressively, so
a row without a UI element still resolves once the game reports it.

### Flags (all optional, default `false`)

| request | effect |
|---|---|
| `{"op":"inbox_list"}` | cheap triage set: `title`, `body`, `read`, `can_respond`, `responded` |
| `{"op":"inbox_list","detail":true}` | also `important`, `priority`, `time`, `age`, `deadline`, `action`, `has_attachments`, `speak_to` |
| `{"op":"inbox_list","sender":true}` | also `sender` (`identity`, `name`, `job`), resolved once per distinct person |
| `{"op":"inbox_list","detail":true,"sender":true}` | everything above |

Fields that were not requested are present in every row as `null`, so the reply shape is
stable. Sender resolution enumerates the person's own properties and opens the best
name-/job-looking candidates; it is opt-in because it is the expensive part (a channel set
per distinct sender), and the settled property names are logged to the BepInEx log per
distinct sender. `sender` is `null` when the row has no sender reference or the flag is off.

### Never stall the game

The reader is a budgeted state machine, not a loop:

- `Inbox.Tick()` does **nothing but a null check** when no request is pending (~90 ns
  measured; no native calls).
- Work and cleanup use a budget of 8 counted units and check a 4 ms slice between
  steps. These are cooperative limits: a native call already in progress cannot be
  preempted. A large page is collected and assembled over multiple ticks.
- An opener refuses a thirteenth job-owned channel. The ordinary completion path
  drains its owned and sweep lists before replying and attempts native Unbind + Remove;
  native cleanup failure is logged, not proof that the game released the node.
- The collection watchdog expires after 10 s of wall time, **not** after 600 frames.
  Build and cleanup can finish later. An incomplete list can be marked partial; some
  other modes return an error. A response already dispatched is reported as unverified
  rather than retried. A stale job (at least 15 s) is failed immediately; its successor
  drains inherited channels before opening new ones. See [the scope of these guarantees](../docs/invariants.md).
- The game's own `Bindings.Update()` is never called; values arrive through the game's
  update loop.

FM27 text properties return "structured strings" — a marker, a base64-of-UTF-16 blob and
the plain text, e.g. `"\u0001BAAAAC…\u0002Ricardo De Alberto"`. `StructuredText.Unpack`
(see `tests/StructuredTextTests`) cleans every string we return: the segment after the
last control marker, falling back to the decoded blob when that segment is empty, and to
the raw value when neither is readable. `inbox_fields` deliberately shows the raw values,
because discovering them is its purpose.

A request that cannot even open the inbox (no save loaded, unknown property, no manager)
fails as `{"ok":false,"error":"<Type>: <message>"}`; an interrupted page is a success with
`"partial": true`.

`inbox_list` (complete inbox; index 0 is the list's head row):

```json
{"count": 12, "returned": 12, "unread": 9, "partial": false, "messages": [
  {"index": 0, "id": "1970170212:451", "title": "Regras de Selecção do Plantel",
   "body": "Estão aqui as regras em vigor para a MLS desta época.",
   "read": false, "can_respond": false, "responded": false,
   "important": null, "priority": null, "time": null, "age": null,
   "deadline": null, "action": null, "has_attachments": null, "speak_to": null,
   "sender": null}
]}
```

- `count` is the real total (re-read from the live list at the end); `messages` holds at
  most the first 200 rows and `returned` says how many came back.
- `partial` is true when the page ended early: the 10 s / 600-frame watchdog fired, or rows
  the game had counted never resolved from the value within ~6 s. It is never a failure.
- `title` is `ManagerTaskTitle`, falling back to `DynamicTitle`, then `NewsTitleString`
  (the `News*String` properties return templates with embedded serialized arguments).
- `body` is `NewsFirstBubbleSpeechString`, falling back to `NewsBodyString`.
- `action` is `NewsItemAction` as an int; `has_attachments` is `AttachmentsNewsItem`
  non-empty; `speak_to` is the identity of the `SpeakTo` reference or null.

`inbox_fields` (discovery: every property the first message exposes, capped at 100):

```json
{"count": 50, "partial": false, "properties": [{"name": "NewsTitleString", "value": "…"}, …]}
```

Values are rendered as strings: scalars verbatim, references as `Type@identity`, records
as `{0x<key>=value,…}` and lists as `[value,…]` (truncated). This is how the field mapping
above was found; use it again after a game update before trusting the row fields.

### `inbox_options` (read-only, gated)

`{"op":"inbox_options","index":8,"chain":true}` reports the responses that message
currently offers, so a reply can be chosen without reading the screen. `chain` must be
true; the default false fails closed without touching the game. It walks the game's own
reply chain, one link per budgeted action, and closes every channel as usual:

```
row (NewsItemReference)
  → "SpeakTo"                  → FM.UI.SpeakToReference (InteropReference)
    → "Actions"                → FM.UI.SpeakToActionsReference (IDataReference)
      → "PrimaryNpcWithActions" → FM.UI.NPCWithActionsReference (IDataReference)
        → "Actions"            → FM.UI.SpeakToActionsListReference (IDataReference)
          → "RequiredActions"  → list of offered response records
```

Every link is a property channel on the previous link's value. Only `SpeakTo` is an
`InteropReference`; the rest are plain data references, so the chain must not require
`InteropReference` after the first link. If any link yields no value, `options` is empty
and `note` names the link that failed; `can_respond` and `responded` are read from the
row first, one channel at a time, and keep whatever the game reported.

```json
{"index":8,"can_respond":true,"responded":false,
 "options":[{"index":2,"label":"Aceitar Visão Actual","action_id":-1,"response_id":1,
             "response_value":2,"disabled":false,"simple":true,"needs_popup":false,
             "needs_navigation":false,"requires_confirmation":true,"dispatchable":true}],
 "note":null}
```

Record fields are read by name through the live property registry (a name this build does
not register is `null`, never an error), and every label passes `StructuredText.Unpack`.
`action_id` is the record's action identifier (`0x37755247`); `disabled`, `simple`,
`needs_popup` and `needs_navigation` (`IsExitButton` or `IsOpenPanelAction`) map the row
flags. `dispatchable` is true only for a silent news reply (`Event == "27"`) that is
enabled, a simple button, needs no popup/navigation/continue-match-flow, has no
`NewsAction`/`DynamicCardId` workflow, and has non-negative `response_id` and
`response_value`. `requires_confirmation` means `inbox_respond` also needs
`accept_confirmation: true`. The op only reports; it never sends an event.

### `inbox_respond` (write, double-gated)

`{"op":"inbox_respond","index":8,"option_index":2,"confirm":true,
  "accept_confirmation":true}` dispatches one offered silent response. This is the only
inbox op that writes to the game.

- `confirm` must be true; the bridge rejects false before the job starts.
- `accept_confirmation` allows an option whose record carries
  `ConfirmationDialogData`/`OKDialogData`; false refuses it.
- Options that need a popup, navigation, the match workflow or a `NewsAction` /
  `DynamicCardId` workflow are refused before `SendEvent`.
- The native call is exactly `GameInteropSubsystem.SendEvent(27, row, payload)` with a
  record keyed `0x7a637056` = `ActionResponseId` and `0x73663370` =
  `ActionResponseValue`.
- Afterwards the job re-opens `CanRespond` and `NewsHasResponded` on fresh channels and
  returns `{dispatched:true, responded, can_respond, verified}`. `verified` is true only
  when the game now reports `responded:true`; otherwise the note says the dispatch was
  sent but is unverified. It never claims causality, and it never sends a second reply.

### `continue_game` (write, budgeted)

`{"op":"continue_game","times":1}` presses the game's own Continue button: it calls
`ContinueManagerModule.ContinueGame(TimerType.None)`, then polls `IsProcessing` once per tick
until the game's flow settles, and reports the `ContinueFlowState` it stopped in (`NeedAction`,
`Messages`, `SubmitTeam`, `Match`, … — the enum is the stoppage vocabulary).

- The module is found as the single active, in-main-game-scene `ContinueManagerModule`
  (`Resources.FindObjectsOfTypeAll`, the same resolution the upstream client uses); zero or more
  than one fails closed.
- Preflight refuses to dispatch when `IsProcessing` is already true or the flow state is not
  `CanContinue`: the game is saying continue is unavailable, and the reply names what it says.
- `times` repeats only from a settled `CanContinue` state, so the game's own flow ends the run at
  the next event or match day and the op never crosses one. The bridge clamps `times` to 1-20.
- `stop_on_match_day=false` is refused before touching the game: continuing past a match day
  (instant result, confirm team selection) is a different surface and is not wired yet.
- One counted action per tick (the dispatch, or one property read), a 10 s / 600-frame watchdog,
  no property channels opened, so teardown is empty by construction. A timeout after a dispatch
  fails with what was observed (cycles, flow state, `is_processing`) — never a silent success.
- Signatures came from this install's IL2CPP metadata read with REA
  (`inspect-il2cpp-metadata`, 2026-11-29); the TSV dumps carry no parameter types.

Captured live (Inter Miami career, 2026-11-29; the proof is on issue #14):

```json
{"cycles": 1, "dispatched": true, "elapsed_ms": 232, "flow_state": "NeedAction",
 "flow_state_before": "CanContinue", "flow_state_value": 1, "frames": 4,
 "is_processing": false, "requested": 1, "stopped_reason": "flow_state"}
```

### `reference_fields` (read-only discovery)

`{"op":"reference_fields","type":"BoardRequestReference"}` lists the property NAMES one
`FM.UI` reference type exposes in the running game: it resolves the type's live instance
(`GetInstance()`), enumerates `GetProperties` and returns the names — `inbox_fields` for any
reference. This is how the property vocabulary for a new surface (board, finances, transfers)
is found before a named tool can read it; the names are runtime strings no dump carries.

- Synchronous and bounded like the UI dump: one instance fetch plus at most 200 name
  resolutions in one tick. No property channels are opened, so there is nothing to sweep.
- Not every bag subclasses `SI.Interop.InteropReference`; when the cast fails the enumeration
  goes through the object's own `GetPropertyCountInternal`/`GetProperties(List<PropertyID>)`.
- Values are not read here: they need the channels, which is a named tool's work once the
  names are known. An instance-shaped `GetInstance()` (needing a live receiver) fails closed
  rather than being invoked on an empty pointer.

### `board_requests` (read-only)

`{"op":"board_requests"}` reads the board requests the manager's club currently carries, through
the club chain: one channel per link (`human` → `"Club"` → `"BoardRequests"`), exactly the
options walk's shape — one link per budgeted action, 1.5 s per link, every channel swept before
the reply. Each entry is read as a record: `name`, `start_date`, `end_date`, `status` (text +
`status_value`), `outcome` — the names the game itself exposed through `reference_fields`.

- An empty list with `note: null` is the game's own answer (no active requests); a `note` naming
  the link that failed is the read's honest failure; a watchdog abort is an error, never an
  empty success.
- Entries the game delivered as something other than a record are reported with their `shape`
  instead of invented into empty fields.
- The names came from the live game (issue #17); nothing here is guessed from the dump.

```json
{"count": 0, "note": null, "requests": []}
```

### `club_values` (read-only)

`{"op":"club_values","properties":["ActiveBoardRequestsCount", …]}` reads named property values
of the manager's club through the club chain: one channel per name, one open per budgeted
action, every channel swept before the reply, and a value that never arrives within 4 s is
reported as not delivered instead of hanging the read. The names come from
`reference_fields`/`reference_fields`-style discovery; at most 8 per call (the channel cap is
12 and the chain uses one).

- A `DynamicNumber` (the club's live numbers) is reported as the game's own string form of it
  — never re-parsed here. A `DynamicReference` reports the property names it carries; a dot
  path traverses those carried fields (for example
  `ProjectionBalance.ProjectionEndOfSeasonOne.PropertyValue`) and returns the nested value.
  A `List<TypedValue>` or `SI.Core.Record` is expanded as bounded JSON (`count`, `items` /
  field names; up to 64 items, 48 record keys, depth 3, shared 256-node budget, strings capped
  at 512 characters, list `truncated: true` when the item or node budget cuts it) with person
  references reported by opaque persistent identity. Anything else reports its `DataType`
  rather than being flattened.
- A name the club does not accept, or a dot path whose parent is not a nested reference, comes
  back with the reason, not a made-up null. A watchdog abort fails closed.

Captured live (Inter Miami, 2026-11-29; issue #18):

```json
{"club":"825307168:28,…","note":null,"values":[
  {"name":"ActiveBoardRequestsCount","type":"SI.Core.DynamicNumber","value":"0","note":"the game's own string form"},
  {"name":"TotalIncomeThisSeason","type":"SI.Core.DynamicNumber","value":"38959418","note":"the game's own string form"},
  {"name":"ProjectionTransferBudget","type":"SI.Bindable.DynamicReference","value":null,
   "note":"a DynamicReference carrying: ProjectionEndOfSeasonOne, ProjectionEndOfSeasonThree, ProjectionEndOfSeasonTwo, ProjectionGraphValues, Title"}]}
```

### `binding_value` (read-only)

`{"op":"binding_value","path":["Human","Team","NextFixture"]}` resolves a path of binding node
names in the live bindings tree and returns `found`, `type`, `kind`
(`reference`/`value`/`none`/`ambiguous`) and `candidates`, without exposing a person identity or
dispatching anything. Candidates are deduplicated by reference id hash, object pointer or scalar
text; none or more than one distinct candidate is reported as `none`/`ambiguous` and fails closed
in callers that require one value.

### `interop_event_ids` (read-only)

`{"op":"interop_event_ids","names":["EventFmxHumanScoutFixture", …]}` resolves up to 64
`FM.GamePlugin.InteropEventIDs` enum field names to their numeric ids (or `null` when the
build does not expose that name). It reads only the enum metadata and dispatches nothing; the
caller still chooses the event, target and payload.

### `tactics_set` (write, verified)

`{"op":"tactics_set","formation":"4-3-3","mentality":"positive"}` writes the mapped fields onto
the bound `TacticReference` (`GetInstance`) with `SetValue(uint, int)` and verifies each one with
`TryGetValue(uint, out int)` — the reference's own direct read, no channels and no timing: the
reply's `verified` is true only when the game gave the value back. `formation` maps the schema's
12 names onto this build's `Formation` members (the build qualifies its shapes: 4-2-3-1 is
`Formation4231Wide`, 5-3-2 is `Formation532WB`); `mentality` maps onto `TacticMentalities`.
`pressing_intensity`, `passing_directness` and `tempo` are refused with the reason — their value
vocabularies are not observed yet. Property names were discovered live with `reference_fields`
(issue #20).

```json
{"verified": true, "writes": [
 {"field": "formation", "property": "Formation", "value": "4-3-3", "written": 4, "readback": 4, "verified": true},
 {"field": "mentality", "property": "Mentality", "value": "positive", "written": 5, "readback": 5, "verified": true}]}
```

### `load_last_save` (write, verified live)

`{"op":"load_last_save"}` is the main menu's "Carregar Carreira Mais Recente" without a click. It
refuses while a career is already open (the continue module is the game's own "a career is
running" flag). The record the load needs is a `SI.Core.Record`, and at the menu the module has
not received it yet (`m_loadGameDataRecord` is null, `m_bindingKey` resolves to nothing), so the
op pairs the two halves: the module instance from the Unity object search, and the record from the
bindings tree. The reply names the route that supplied it.

Live (2026-11-29, Steam signed in, Inter Miami career):

```
{"dispatched": true, "via": "StartLoadingSave with the record from the bindings tree"}
```

and the game left the menu on its own: the inbox op then answered with the career's 12 messages
(8 unread) without a click anywhere.

Sent before the menu has registered its load handler, the game's `EventFmxLoadGame` fallback did
nothing at all, so the op now refuses there instead ("the main menu is not ready to load yet"):
poll `game_state` until `phase` is `main_menu`, then load.

### `load_experiment_save` (isolated live tests)

`{"op":"load_experiment_save","experiment":"scoutr-experiment-012345abcdef"}`
requests a prepared copy from the local Documents game directory. The operation checks
the name and that the file exists, then copies the game's load record and fills in the file
name, local save method and full load scope. It runs from the main menu. The response
reports dispatch and the requested name. The experiment runner waits for the career
and checks the recorded save path before running any probe.

### `game_state` (read-only)

`{"op":"game_state"}` says where the game is without changing it. `phase` is `in_game` (the
continue module exists; adds `flow_state`, `flow_state_value`, `is_processing`), `in_match` (a match
screen is open, from `MatchLoadingScreen` to `InstantResultPanel`; adds `match_panel`; checked
before the menu, whose load handler still answers during a match), `main_menu` (the load handler
is registered; adds `last_save_loadable`) or `not_ready` (booting, loading, between
scenes). `open_panels` lists the loaded `PanelID` assets the panel manager reports open. It is the
poll for a cold start, replacing a `game_continue` poll that advanced the game. Live (2026-11-30),
through MCP only: `game_launch` → bridge up in 12 s → `not_ready` → `main_menu` at about 2 min →
`game_load_career` → `in_game` (`CanContinue`) about 10 s later → `game_open_panel
FullScreenTeamSelection` → `open_panels` includes `FullScreenTeamSelection`.

`main_menu` never walks the module registry's `m_modules` list: polled while the game boots, that
walk read a half-built list and killed the game with an access violation no `catch` stops (live,
2026-11-30). The two load ops still walk it once the menu is up.

`game_launch` is MCP-side only: it answers `already_running` when the bridge pings, otherwise runs
`steam -applaunch <FM_STEAM_APP_ID, default 4530370>` and waits for the bridge (`wait_seconds`,
default 240).

### `save_game` (write, verified against the file)

`{"op":"save_game"}` is the game's "Guardar", without a click or Ctrl+S. It refuses at the main
menu (the continue module is not active, so there is no career to save) and when the save module
reports `m_canSave=false`. The write path in this build is narrow: `SaveGameHandlerModule.DoSaveGame`
is `static void DoSaveGame(SI.Core.Record)` — the record is the save descriptor only the game's own
save event carries — and `GlobalGameModule.SaveBeforeQuitting()` is the one trigger that needs no
record. The op asks for the zero-argument path first and falls back to `DoSaveGame(null)`, naming
which one ran in `via`.

Live (2026-11-29, Inter Miami career): the fallback ran and the game wrote the save —
`Carlos Silva - Inter Miami.fm` went from 19:15:50 to 20:33:40 and 26,030,575 → 26,030,900 bytes,
with the previous file moved to `last save overwrite backup.fm`. The reply still says
`verified:false`, because the bytes land after the call returns; `save_list` or the file's mtime
is the confirmation.

### `lineup_read` (read-only)

`{"op":"lineup_read"}` reports how many of the bound team selection's player slots the game
reports, and which player each slot holds where a value is readable. It resolves
`FM.UI.TacticReference.GetInstance()` (fail closed with a clear message when none is bound) and
then, in one budgeted job on the main thread:

1. opens `FirstTeamPlayerSlots` and then `FirstTeamPlayers`, one property channel at a time,
   waiting at most 2.5 s each for the game to deliver a value, and sweeps every channel before
   the reply;
2. reads the single-value slot properties `IsPlayerOnPitch`, `IsPlayerOnBench` and
   `TacticsSlotValue` directly through the reference's own `TryGetValue(uint, out int)` (no
   channel, no wait);
3. scans the bindings tree across frame slices for the tactics screen's
   `tactic-positions2.<slot>.Position` records and reads each record's `Player` entry.

The names are the ones the live game exposed through `reference_fields` on
`FM.UI.TacticReference` (issue #21); every id is resolved from that reference's own property
list and the game's registry at read time, never hardcoded. Nothing is sent, set or clicked.

- `total` is the length of the `FirstTeamPlayerSlots` list the game delivered; `filled` counts
  its entries that carry a `FM.UI.PersonReference`. `verified` is true only when both numbers
  come from that one delivered list.
- A grid whose entries are slot objects rather than players leaves `filled` null with the entry
  type named in `note` and the slot's own property names in `slot_properties`.
- `pitch.slots` lists the observed pitch records by their binding slot name. Each row has
  `player` (the game's persistent person identity) and `empty` (true for a null value or the
  game's `SI.Bindable.NullReference` sentinel, false for an identified player, null for an
  unreadable value, with its reason in `note`).
  `pitch.filled` is set only when every observed record gave a known occupancy. `pitch.total`
  counts those pitch records only. An ambiguous or removed pitch binding branch discards the
  pitch result.
- `players` is the `FirstTeamPlayers` list's own count, when it delivered player references; it
  is never added to `filled`. `scalars` holds the three single-value properties as integers
  (they describe the slot the screen has selected, not the grid).
- An empty or missing list is never turned into `0`; `reads` says, per property, whether it was
  delivered, its shape, its count and why not. A watchdog abort fails closed.

```json
{"filled": null, "total": 16, "slots": [{"index": 0, "key": "0x00000000", "empty": false,
  "type": "FM.UI.TacticsTeamSelectionIndexReference", "id": "…", "player": null}, "…"],
 "players": 11, "slot_properties": ["Player", "…"], "scalars": {"IsPlayerOnPitch": 1},
 "source": "FirstTeamPlayerSlots", "tactic": "…", "reads": ["…"], "verified": false,
 "note": "the game's FirstTeamPlayerSlots list has 16 entries of type …, not players, so how many slots are filled is a further read this build does not map yet; total is that list's own length"}
```

In an isolated FM27 27.1.1 session with the Inter Miami career open, `lineup_read` reported
`pitch.verified: true` with one player and ten empty positions. After the bridge's `quick_pick`
(below) it reported eleven occupied positions with eleven distinct person identities, and the
screen agreed (2026-11-30, no click involved).

The bench remains unread through this operation. The selection table exposed visible substitute
rows with `SubstituteString` and `TeamSelectionIndex` values such as `S1` and `11`. Those
bindings cover the visible portion of the scrolling table. The live test did not establish
complete coverage of the bench from that source.

### `open_tab` (write, navigation)

`{"op":"open_tab","panel":"FullScreenTeamSelection"}` sends the game's own
`FM.UI.OpenPrimaryTabEvent` with the loaded `SI.Bindable.PanelID` asset of that name (or numeric
id) through `EventSubsystem.SendEvent`. Without a `panel`, or with text that names no loaded asset
exactly, nothing is sent and the reply lists the loaded panels containing the text. In the game
world 45 were loaded, among them `FullScreenTeamSelection`, `SquadScreen`, `TrainingScreen`,
`ClubScreen` and `RecruitmentScreen`. `FullScreenTeamSelection` opens the match-day team
selection with the tactic, the pitch and the bench, which binds what `quick_pick` and
`lineup_read` need. The MCP tool is `game_open_panel`.

### `send_event` (bridge primitive, write)

`{"op":"send_event","event_id":N,"target":{"bound":"<reference type>"},"value":V}` dispatches one
game event and decides nothing else (ADR 0011). The target is the one value of the named type in
the bindings tree whose id pairs are set (`m_idHash` ≠ 0); the op refuses when the tree holds none,
or more than one distinct one. `target` may instead be `{"path":["Human", …]}` to resolve one
unique bound reference by binding node path (see `binding_value`). That rule comes from the team
tactic: `TacticReference.GetInstance()` carries `Tactic:<id-1>`, and
`TeamTacticReference.GetInstance()` names the right `TeamTactic:<id>` with empty id pairs, and the
game accepts an event with either and changes nothing.

`value` is built inside the call, so no game object outlives it:

| JSON | built as |
|---|---|
| `null` | the empty reference value |
| `{"int": n}` | a number |
| `{"string": "…"}` | a string |
| `{"record": {"<uint key>": V, …}}` | a `DynamicReference` over a `Record`; keys are decimal, FourCC is the caller's |
| `{"person": "id:value,…"}` | an `FM.UI.PersonReference`, checked to report the same identity back |
| `{"node": ["Human","Team","NextFixture"]}` | the unique bound value at that binding node path |

The reply is the dispatch. The team selection writes are composed on it in
`crates/fm-mcp/src/game/lineup.rs`, which reads every write back through `squad_read`:
`game_quick_pick` is event 43 with `null` on `FM.UI.TeamTacticReference`, and `game_lineup_set`
is the pick record below. Live (2026-11-30), cold start then `game_quick_pick`: one filled slot
became eleven and an eleven-man bench, confirmed by the read-back in 0.6 s.

### `ui_find` / `ui_press` / `ui_set_value` (bridge primitives)

The UI primitives drive screens that have no game event of their own, such as the manager profile
wizard. They reach the live `VisualElement` tree by the paths `ui_find` returns, and they only call
the game's own control APIs: a synthetic pointer `ClickEvent` on an `SIButton` crashed the game, so
`ui_press` never sends a pointer event (ADR 0011, ADR 0006: clicks stay last). `ui_pointer` below is
the explicit, last-resort exception.

- `{"op":"ui_find","text":"…","name":"…","type":"…","under":"…","limit":N}` (read-only) returns
  the matching elements with `path`, `name`, `type`, `text`, `value`, `enabled`, `shown` and
  `ancestors`. `value` is the `TextField` text, `SIRadioButton.value` or `Toggle.value`.
- `{"op":"ui_press","path":"…","expect":"…","submit_event":false,"toggle":false}` presses one control: a button's
  click, an `SIDropdown`'s `ShowDropdown()`, a toggle or radio, or a `NavigationSubmitEvent` for a
  navigatable element that cannot submit itself (dropdown rows). `submit_event: true` sends that
  event to any element; events only bubble upward, so it must target the element that handles it
  (`main-container` inside the quick-start tile, not the tile). `expect` refuses when the text
  differs. A table row's `SelectionCell` (the load list's radio mark), or anything inside it, is
  selected through its `StreamedListView.SetListSelection` with the cell's `SelectionIndex`; the
  row takes neither a press nor a submit event. `toggle: true` on such a row adds it to, or drops it
  from, a multi-selection list's selection instead of replacing it, through the list's
  `VirtualisationController.UpdateSelection(toggleElement: true, selectRange: false, index)`, the
  Ctrl+click path (the recruitment focus editor's scout picker, live 2026-12-03). With `toggle` the
  press reaches nothing but a table row; anywhere else it fails and presses nothing.
- `{"op":"ui_pointer","path":"…","action":"click"|"drag","to_path":"…","steps":6,"expect":"…","click_event":false}`
  (`game_ui_pointer`) is the one exception to "no pointer event": for controls
  that answer only the pointer, such as the set-piece routine toggles (bare `VisualElement`s with
  no bound events) and `FMDraggableObject` rows. `click` sends a press and a release at the centre
  of the element's `worldBound` (panel coordinates); `drag` presses at the source's centre, sends
  `steps` moves to the target's centre and releases on the target. Each step goes out as the UI
  Toolkit pointer event (`PointerDown/Move/Up`) and its mouse twin (`MouseDown/Move/Up`), built
  from a `UnityEngine.Event` through `GetPooled(Event)` so position, button and pointer id are set
  as a real mouse sets them. No `ClickEvent` is sent unless `click_event` is true: the panel makes
  its own from the release, and a synthetic one on an `SIButton` crashed the game. The reply lists
  `sent` and `failed` events and the `world_bound` and `point` used. A hidden, zero-size or
  disabled element is refused. This one-frame form sends every event to the element itself and did
  not move the set-piece screens (live 2026-12-08: the source row stayed marked `drag-over`).
- `{"op":"ui_pointer","path":"…","action":"down"|"move"|"up","to_path":"…","fraction":F}` sends one
  step of a gesture at the centre of `path`, or `F` of the way from it to the centre of `to_path`.
  The pointer event has no target, so the panel sends it to the capturing element or the one under
  the point, as for a real mouse, and the panel derives the mouse twin. Each request is answered
  after one Update tick, so down, moves and up sent as separate requests reach the game's
  drag-and-drop subsystem over frames. The reply names the element `under` the point. The
  set-piece tools send their clicks and drags this way (`game_set_piece_routine` `routine` and
  `action: "drag"`, `game_set_piece_priorities` `action: "drag"`), proven live in Portuguese and
  English 2026-12-08.
- `{"op":"ui_set_value","path":"…","value":V}` sets a `TextField`, `Slider`, `SliderInt`, `Toggle`
  or a `ScrollView`'s vertical offset. A scroll reply carries `max`, and moving the offset rebinds
  a virtualised list's ~32 rows, which is how a long dropdown is reached.

The MCP tools are `game_ui_find`, `game_ui_press`, `game_ui_pointer` and `game_ui_set_value`;
`game_manager_profile_create`, `game_new_career`, `game_new_career_club` and
`game_new_career_begin` are composed on them in
`crates/fm-mcp/src/game/profile.rs`; `game_advance`, `game_inbox_open_action`, `game_meeting`,
`game_tactic_create` and `game_set_pieces_setup` in `crates/fm-mcp/src/game/career.rs`; and
`game_match_play` in `crates/fm-mcp/src/game/match_day.rs`. None of them needed a new op.

### `newgen_flags` (read-only)

`{"op":"newgen_flags","properties":[{"property":"…","key":"…"}],"limit":24}` walks the active
bindings tree (time-bounded; at most `limit` distinct `FM.UI.PersonReference` instances, default
24, capped at 64) and opens one property channel per named property per person. It returns
`{scope, persons, truncated, complete, rows}` with the caller's keys per row. The op carries no
NewGen meaning: the caller names the properties and keys (`crates/fm-mcp/src/game/bridge.rs`
`newgen_flags` asks for the three flags `game_newgen_flags` reports). It never clicks, sends or
writes, and a channel that does not answer leaves that key out of the row instead of guessing.

### `squad_read` (read-only)

`{"op":"squad_read","filter":"…"}` walks the bindings tree and returns one row per person bound
in a record that carries an `FM.UI.PersonReference`: `person` (the identity `game_lineup_set` takes),
`player_index`, `selection_index` (the record's `Index`: 0–10 the pitch, 11 and up the bench),
the merged text and number entries by property name, and `bound_at`, the node names that held him.
`filter` keeps records whose path contains the text. The MCP tool is `game_people`.

Live (2026-11-30), team selection open after `quick_pick`: 22 people, the eleven and an eleven-man
bench (`Index` 11–21). The squad beyond the matchday list is not bound there. `lineup_set` with the
first substitute (`PlayerIndex` 2447) and `slot` 10 put him up front, and the striker went to the
bench at `Index` 11.

### `open_secondary_tab`

This internal bridge operation sends `FM.UI.SelectSubtabEvent` for one loaded `PanelID`.
Its arguments match the player's selection of a secondary tab for the current entity.
The request uses the same `panel` field as `open_tab`. An optional `asset_guid` loads a cold
panel asynchronously before dispatch. For a panel bound to an entity, `open_bound_secondary_tab`
takes the same fields and reads the entity ID from the matching entry in the game's current
secondary-tab list. It sends an event only when that ID is resolved and unique.
Read the game state to confirm the panel opened.

### `event_log_start` / `event_log_read` / `event_log_stop` (diagnostic, passive)

Start with `{"op":"event_log_start","ui":true,"writes":true,"contexts":true}`. The three flags
default to false. Start clears the 512-entry ring and adds the requested hooks. `event_log_read`
drains the ring. `event_log_stop` removes the hooks and returns the remaining entries. Both
report `dropped`, the entries the full ring evicted since the last drain.
The `patched` and `failed` fields show which hooks the current game build accepted.

| Stream | What it records |
|---|---|
| `event` | Event ID, optional name and payload from `GameInteropSubsystem.SendEvent` and `GamePlugin.SendEvent`. |
| `context` | Properties copied into typed events by the tactics and team-selection `EventContext.Serialize` methods. |
| `ui` | UI event type and available payload properties from `EventSubsystem` and `EventDispatcher`. |
| `write` | Binding key, property, path and available value from `UpdateChannelData` and `PerformChannelActions`. A batch entry may carry only the target. |
| `send` | Every event context a screen sends, of any `EventContextBase` subclass (269 in FM.UI and SI.Bindable by an offline count, plus others such as FM.GamePlugin's `EventToPluginContext`): one postfix on `EventContextBase.PrepareToSend`, which is not virtual. The entry names the context's type, its event id and status, the element it was set up on (`target`: name, type, text, USS classes, named ancestors, as `ui_find` reports them), the binding paths of its `SourceKey` and `EventRootKey`, and the event it fills. |

Pointer, mouse, wheel, layout, geometry, focus, blur, tick and idle events are dropped when
the word starts the type's own name, and hover and tooltip events wherever the word appears. A
press named `RecruitmentFocus…` is kept.

Each entry includes `seq` and `frame` so you can follow the order of one interaction.
For a focused capture, drain the log, perform one action, then read the result.
Navigation events include their typed targets. `OpenPanelEvent` reports the panel asset GUID,
anchor, binding arguments and rebind mode. `SelectSubtabEvent` reports its panel and object IDs.
Each hook lets the observed game call proceed.

Before 2026-12-04, the `FillEvent` lookup threw on every call, so each `context` entry had a
`fill_error` and no payload. The lookup is fixed, and `send` entries carry the filled event. No
`context` entry has been recorded live since the fix.

On the isolated desktop in English (2026-12-04), with every stream on:

| Press | `send` entry | Also seen |
|---|---|---|
| The holiday draft's Cancel | `ClosePanelEventContext`, target `CancelButton` (`SIButton`, class `buttons-button-secondary-default`) | `ClosePanelEvent` |
| The responsibilities entry that `game_staff_responsibilities_read` presses | `GenericActionEventContext`, target `action-button` (class `control-bar-action-button`) under `item-binding-setter` | three frames later, a write of `SelectedResponsibilityTabId` = 1 under `ControlPanelResponsibilitesFloatingBlock` |
| The competition's secondary tab (`game_standings_read`) | `SelectSubtabEventContext`, target `SecondaryTabDropdownButton` | `SelectSubtabEvent` for `CompetitionSite`, object 60 |

The game ran through all of them, and a read after stop came back empty. Every `ui` event a
real press sent had a `send` entry just before it. The ones without (`OpenPrimaryTabEvent`, and
`SelectSubtabEvent` on the holiday and job-market paths) were dispatched by the plugin's own ops.
A payload value that is a game object, such as `ClosePanelEventContext`'s `PanelID`, is shown
as its type name.

On the isolated desktop (2026-12-03), selecting Agenda emitted `FM.UI.SelectSubtabEvent`
and `SI.Bindable.Events.OpenPanelEvent`. Selecting the next month in the holiday draft
wrote `ReturnDateDropdownSelectedOption` and `ReturnDateType`. The selection was checked
on screen before cancelling the draft.

Live, at the portal after one `continue_game` (2026-11-29):

```json
{"recording": true, "entries": [
 {"context": "SendEvent", "event_id": 75, "event": "EventFmxMarkPortalMessageAsRead",
  "payload_type": "InteropReference", "payload": {"ID": "newsitem:1852404845", "...": "..."}},
 {"context": "SendEvent", "event_id": 13, "event": "EventFmxContinueGame",
  "payload_type": "InteropReference", "payload": {"ID": "game:1734438245", "...": "..."}}]}
```

The ids the tactic screen dispatches, read the same way (2026-11-29):

| id | event | what sent it | payload `ID` |
|---|---|---|---|
| 43 | `EventFmxQuickPick` | "Escolha Rápida" — fills the eleven and the bench | `TeamTactic:2003981123` |
| 826434931 | `EventFmxTeamSelectionPickPlayer` | a player chosen in a slot's dropdown | `TeamTactic:2003981123` |
| 879515246 | `EventFmxConfirmedCreateNewTactic` | the creator's Confirmar | `TeamTactic:2003981123` |
| 1515149153 | `EventFmxTacticCreatorIncrementStage` | each creator step | `TeamTactic:2003981123` |

The reference names the tactic, not the player: the payload's `m_id` is a
`List<InteropReference+Pair>`, so the pick's arguments ride as pairs. Live, at a slot pick
(2026-11-29, id 826434931, right-click on the striker → a suggested player):

```json
{"context": "SendEvent", "event_id": 826434931, "event": "EventFmxTeamSelectionPickPlayer",
 "payload_type": "InteropReference",
 "payload": {"m_id": "Il2CppSystem.Collections.Generic.List`1[SI.Interop.InteropReference+Pair]",
             "m_idHash": "1569365251", "ID": "TeamTactic:2003981123"},
 "value_type": "TypedValue",
 "value": {"m_flags": "Alive, Pooled", "IsAlive": "True", "IsPooled": "True", "IsNull": "False",
           "DataType": "Il2CppSystem.Type", "IsComparable": "False"}}
```

The third argument now binds (the prefix's `id + payload reference + typed value` form), and the
op unwraps it: the carried value is a `SI.Bindable.DynamicReference`, and a record dump shows what
it holds (2026-11-29, a striker's pick):

```json
"data_type": "SI.Bindable.DynamicReference",
"record_entries": [
  {"key": 1886680684, "data_type": "SI.Core.DynamicNumber"},
  {"key": 1903577654, "data_type": "SI.Bindable.DynamicReference"}
]
```

So the pick is a property bag: a number (the slot, most likely) and a nested reference (the
player). One more level names the player (2026-11-29, Luis Suárez):

```json
"record_entries": [
 {"key": 1886680684, "data_type": "SI.Core.DynamicNumber"},
 {"key": 1903577654, "data_type": "SI.Bindable.DynamicReference", "entries": [
   {"key": 1886157170, "data_type": "FM.UI.PersonReference",
    "identity": "825307168:28,1198877028:28268,1685218662:16783888"},
   {"key": 1635149634, "data_type": "SI.Core.DynamicNumber"},
   {"key": 1883858041, "data_type": "SI.Core.DynamicNumber"},
   {"key": 1464367445, "data_type": "SI.Bindable.DynamicReference"},
   {"key": 1414752632, "data_type": "SI.Core.DynamicNumber"}]}
]
```

### Writing a slot: the pick record

REA settled what the pick record means. The slot dropdown's handler
(`TacticTeamSelectionDropdownHandlerModule.<>c__DisplayClass4_0.<Init>b__0`, RVA 0x91aa10) reads
the option's `ptvl` (`1886680684`) as an **action**, not a slot: 1 and 4 open panels, 3 sends event
843400759, and **2 forwards the option to `EventFmxTeamSelectionPickPlayer` (826434931)** with the
dropdown's target. The slot and the player ride in the `qvJ6` (`1903577654`) bag, by FourCC:

| key | FourCC | holds |
|---|---|---|
| 1886157170 | `plyr` | the `FM.UI.PersonReference` |
| 1883858041 | `pIdy` | the player's `PlayerIndex` — the value the game takes the player from |
| 1414752632 | `TSix` | the slot's `TeamSelectionIndex` (0 the goalkeeper … 10) |
| 1635149634, 1464367445 | `avgB`, `WHyU` | not needed for the pick |

So `game_lineup_set {player, slot}` (composed in `crates/fm-mcp/src/game/lineup.rs`) sends
`DynamicReference{ptvl: 2, qvJ6: DynamicReference{plyr, pIdy, TSix}}` through `send_event` with the
bound team tactic. The player index is read off the identity: its
`1685218662` pair is `0x1000000 | PlayerIndex` (the goalkeeper `16783596` is `PlayerIndex` 6380).
The `1198877028` pair changes from one game session to the next, so identities are only good for the
session that read them. Without `pIdy` the slot received `PlayerIndex` 0, a person outside the
squad (live, 2026-11-30): the game trusts the index, so an identity must come from a read, and
`game_lineup_set` refuses, unsent, a player whose index is not in the bound selection.

Live (2026-11-30): after `quick_pick`, `lineup_set` with the striker (`PlayerIndex` 2365) and
`slot` 9 put him in slot 9, and the player who was there moved to the striker's slot 10 — the
screen's swap. `lineup_read` reports each slot's `numbers`, `TeamSelectionIndex` among them, and
`game_people` (op `squad_read`) lists every person the open screens have bound.

The bindings-tree write the earlier `lineup_set` tried (setting `Player` on the selected slot's
`tactic-positions2.<id>.Position` record) never found its slot and is no longer the op's path.

### Clearing a slot: the clear record

The dropdown's "Retirar da Posição" row is action 3. Recorded live with `game_event_log`
(2026-12-01, bench slot S5), the screen sends **`EventFmxTeamSelectionClearPlayer` (843400759)**
to the bound team tactic with the option's own record:

| key | FourCC | holds |
|---|---|---|
| 1886680684 | `ptvl` | `3`, the action |
| 1903577654 | `qvJ6` | the row's label, "Retirar da Posição" — a string here, not the pick's bag |
| 1414752632 | `TSix` | the slot's `TeamSelectionIndex` |

The game does not need the label: `game_lineup_clear {slot}` sends `DynamicReference{ptvl: 3,
TSix}` and confirms by reading that nobody holds the slot. Live, it emptied S5 (the player stayed
bound with `TeamSelectionIndex` -1) and the striker's slot 10 (the screen showed "Sem Escolhas",
the bench count dropped, and the player was no longer bound at all — so `game_lineup_set` cannot
put a cleared pitch player back; the slot's dropdown or `game_quick_pick` can). `event_log` reports
a record's scalar entries by their string form, which is how the values above were read.

Opening the picker is a right-click on a player on the pitch: its context menu lists the suggested
players for that slot, and choosing one sends the event above. Left-clicking the same player opens
his instructions instead, and clicking the slot's name cell opens his profile, so the right-click
menu is the picker's entry point.

## Note
BepInEx 6.0.0-be.793 exposes `BasePlugin`, not `BaseUnityPlugin`, so a
MonoBehaviour driver is injected at runtime and calls `Plugin.Update()`.
Inbox reading (`Inbox/Inbox.cs` and its `Inbox.*.cs` partials) is ported from **MadDogFG/fm27-assistant-mcp**
(<https://github.com/MadDogFG/fm27-assistant-mcp>), MIT-licensed: the property
channel/subscription model (`LiveTools.cs`), inbox enumeration and field names
(`NewsCommands.cs`, `InboxManagement.cs`) and the client contracts
(`mcp/inbox-tools.mjs`) are theirs; the TCP transport, main-thread driver and UI
reflection are written independently.

