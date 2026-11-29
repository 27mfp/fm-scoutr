# FmAgent (BepInEx 6 / IL2CPP)

Minimal bridge plugin for Football Manager 27: a loopback TCP socket whose
requests run on the game's main thread (`Update`), never on a foreign thread.
No Harmony hooks and no compile-time game types.

## Build
Requires the .NET 6 SDK and an installed FM27 with BepInEx in `BepInEx/core/`.
```sh
./build.sh                 # or: dotnet build -c Release -o dist
```

Set `FM_GAME_DIR` (or `-p:FmGameDir=...`) if the game lives elsewhere; all
references are `HintPath`s with `<Private>false</Private>`, no NuGet packages.

The structured-string helper has a dependency-free unit test suite:

```sh
dotnet run -c Release --project tests/StructuredTextTests
```

## Install
Copy `dist/FmAgent.dll` to `<Football Manager 27>/BepInEx/plugins/`.
On Linux/Proton, Wine must prefer the local proxy DLL:

```sh
WINEDLLOVERRIDES="winhttp=n,b" %command%
```
The socket is `127.0.0.1:27127` (`FM_BRIDGE_PORT` overrides), one compact JSON
object per line, one client at a time.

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
- While a job runs, a tick performs at most 8 counted operations (a channel open, close or
  list read); it never loops over rows or messages. A 200-row page advances over many
  frames, and the reply itself is assembled a few messages per tick.
- At most 12 channels exist at once; every chunk of 8 fields is unbound and removed as
  soon as it is read.
- Every channel a job opened is closed (Unbind + Remove of its private root) before the
  reply is produced, on success, deadline, cancellation or exception. Channel teardown is
  itself budgeted, and nothing of ours runs after the client's answer.
- A watchdog aborts at 10 s or 600 frames. `inbox_list` returns the completed page with
  `"partial": true`; `inbox_options` and `inbox_respond` fail closed with an error
  instead, so a stuck chain is never reported as an empty success. A stale job older
  than 15 s is expired and its channels are handed to the next job's budgeted cleanup.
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
  — never re-parsed here. A `DynamicReference` reports the property names it carries (its
  value needs another resolved-value channel). Anything else reports its `DataType` rather
  than being flattened.
- A name the club does not accept comes back with the reason, not a made-up null. A watchdog
  abort fails closed.

Captured live (Inter Miami, 2026-11-29; issue #18):

```json
{"club":"825307168:28,…","note":null,"values":[
  {"name":"ActiveBoardRequestsCount","type":"SI.Core.DynamicNumber","value":"0","note":"the game's own string form"},
  {"name":"TotalIncomeThisSeason","type":"SI.Core.DynamicNumber","value":"38959418","note":"the game's own string form"},
  {"name":"ProjectionTransferBudget","type":"SI.Bindable.DynamicReference","value":null,
   "note":"a DynamicReference carrying: ProjectionEndOfSeasonOne, ProjectionEndOfSeasonThree, ProjectionEndOfSeasonTwo, ProjectionGraphValues, Title"}]}
```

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

### `save_game` (write, verified against the file)

`{"op":"save_game"}` is the game's "Guardar", without a click or Ctrl+S. It refuses at the main
menu (the continue module is not active, so there is no career to save) and when the save module
reports `m_canSave=false`. The write path in this build is narrow: `SaveGameHandlerModule.DoSaveGame`
is `static void DoSaveGame(SI.Core.Record)` — the record is the save descriptor only the game's own
save event carries — and `GlobalGameModule.SaveBeforeQuitting()` is the one trigger that needs no
record. The op asks for the zero-argument path first and falls back to `DoSaveGame(null)`, naming
which one ran in `via`.

Live (2026-11-29, Inter Miami career): the fallback ran and the game wrote the save —
`Miguel Paulo - Inter Miami.fm` went from 19:15:50 to 20:33:40 and 26,030,575 → 26,030,900 bytes,
with the previous file moved to `last save overwrite backup.fm`. The reply still says
`verified:false`, because the bytes land after the call returns; `saves_list` or the file's mtime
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
   channel, no wait).

The names are the ones the live game exposed through `reference_fields` on
`FM.UI.TacticReference` (issue #21); every id is resolved from that reference's own property
list and the game's registry at read time, never hardcoded. Nothing is sent, set or clicked.

- `total` is the length of the `FirstTeamPlayerSlots` list the game delivered; `filled` counts
  its entries that carry a `FM.UI.PersonReference`. `verified` is true only when both numbers
  come from that one delivered list.
- A grid whose entries are slot objects rather than players leaves `filled` null with the entry
  type named in `note` and the slot's own property names in `slot_properties` — how many of
  those hold a player is a further read this build does not map yet.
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

### `event_log_start` / `event_log_read` / `event_log_stop` (diagnostic, passive)

`{"op":"event_log_start"}` applies two Harmony prefixes and starts a 64-entry ring;
`event_log_read` drains it; `event_log_stop` unhooks and returns what was left. Every prefix
returns and the game's call proceeds — nothing is altered.

- `GameInteropSubsystem.SendEvent(uint, InteropReference, TypedValue)` — the one path every
  dispatched event goes through, this plugin's own included. Each entry is
  `{"context":"SendEvent","event_id":N,"event":"EventFmx…","payload_type":"…","payload":{…}}`:
  the id names the event through the game's own `InteropEventIDs`, and the payload reference's
  own properties (up to 24) say what it carries — on the `ID`-bearing references that is the
  entity (`person:1145176065`, `newsitem:1852404845`, `game:1734438245`). The `TypedValue` struct
  never appears in a prefix signature: it does not marshal for the Harmony-IL2CPP trampoline, so
  the prefix takes its two neighbours, and falls back to the id alone if the reference will not
  bind.
- The tactics/selection/budget `EventContext` classes' `Serialize` — the screens' write path,
  where `FillEvent` copies a context's bound values onto a fresh event and every `get_*` property
  is then read by name, code zero per type.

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

### Writing a slot: what is known and what is not

The pointer walk is gone, and a dump of the tree says why it could never work. The tree holds about
8,900 nodes (the old walk stopped at 2,048, so it never reached the slots), and the
`TacticsTeamSelectionIndexReference` that `GetInstance()` returns is **not a value in it**. What the
tree does hold, one per section that shows a slot, is the slot's *record*: a
`SI.Bindable.DynamicReference` named `tacticsteamselection`, `TacticsTeamSelectionForIndex` or
`teamselectionref`, carrying `Index`, `Player`, `Person`, `PlayerIndex` and `Tactic`. So the slot is
addressed by its own number and written on its `Player` path
(`bindings.Set(ref key, ref "Player", person, NodeFlags.None, SetFlags.Default)`).

Two things this build cannot do, both proven live (2026-11-29):

* **A property channel on the slot delivers nothing.** Opening `Player` on the slot from
  `GetInstance()` and waiting 2.5 s produced no value, twice, which is why "the key the slot is
  delivered under" cannot be learned from a channel — the key has to come from the tree, by name.
* **The slot reference exposes no readable value.** It is not an `InteropReference`, so there is no
  `TryGetValue` for its `Index`. The number comes from the pick instead: a pick's record is
  `{DynamicNumber, DynamicReference}` and the number is the slot index (`EventLog.LastPickSlotIndex`).
  No pick, no number, and `lineup_set` refuses rather than guessing one.

The remaining unknown is whether the game's selection takes the write: the op reports the `Player`
entry it reads back out of the slot's record, and the slot table on screen is the visual check. The
attempts on 2026-11-29 were cut short by the game dying mid-session, so no successful slot change has
been observed yet.

That `FM.UI.PersonReference` identity is the player the pick chose: the one value `lineup_set`
needs to write a slot.

The record's own keys, for the write: `1886680684` carries the slot (a `SI.Core.DynamicNumber`)
and `1903577654` the player bag (`SI.Bindable.DynamicReference`) whose `1886157170` entry is the
`FM.UI.PersonReference`. So a `lineup_set` can either replay that record with a different
person, or resolve the identity with `SI.Interop.InteropUtils.TryCreateReference` and write it to
the slot's node through `bindings.Set`.

Opening the picker is a right-click on a player on the pitch: its context menu lists the suggested
players for that slot, and choosing one sends the event above. Left-clicking the same player opens
his instructions instead, and clicking the slot's name cell opens his profile, so the right-click
menu is the picker's entry point.

## Note
BepInEx 6.0.0-be.793 exposes `BasePlugin`, not `BaseUnityPlugin`, so a
MonoBehaviour driver is injected at runtime and calls `Plugin.Update()`.
Inbox reading (`Inbox.cs`) is ported from **MadDogFG/fm27-assistant-mcp**
(<https://github.com/MadDogFG/fm27-assistant-mcp>), MIT-licensed: the property
channel/subscription model (`LiveTools.cs`), inbox enumeration and field names
(`NewsCommands.cs`, `InboxManagement.cs`) and the client contracts
(`mcp/inbox-tools.mjs`) are theirs; the TCP transport, main-thread driver and UI
reflection are written independently.

