# Upstream notes: MadDogFG/fm27-assistant-mcp (BepInEx 6 / IL2CPP)

Source: <https://github.com/MadDogFG/fm27-assistant-mcp> @ `f83950f` (2026-11-26), MIT.
Clone: `/tmp/opencode/upstream`. Scale: ~18.8k LOC C# plugin, 314 MCP tools.
Paths below are from the clone; `plugin/` = `bepinex-plugin/FMAssistant/`.

## 1. Bootstrap

Declaration is **`BasePlugin`**, not `BaseUnityPlugin` — there is no plugin-owned `Update()`:

```csharp
[BepInPlugin(Guid, "FM Assistant", Version)]
public class Plugin : BasePlugin            // plugin/Plugin.cs:9-10
```

`Load()` starts the HTTP server *before* patching, then applies Harmony patches unless a
`patches.off` marker file sits next to the DLL, then installs the main-thread driver
(`plugin/Plugin.cs:17-70`; `HttpApi.Start()` at :23, `harmony.PatchAll()` at :38,
`MainThreadDriver.Install()` at :67).

BepInEx/Interop versions are **not pinned by NuGet**. The csproj is `net6.0` (:3) and
references DLLs by `HintPath` into the *installed* game directory, all `<Private>false</Private>`:

- `$(FMGameDir)/BepInEx/core/BepInEx.Core.dll` (:45-46), `BepInEx.Unity.IL2CPP.dll` (:57-58),
  `0Harmony.dll` (:17-18)
- `Il2CppInterop.Runtime` (:89-90), `.Common` (:77-78), `.Generator` (:81-82),
  `.HarmonySupport` (:85-86) — i.e. whatever the BepInEx 6 BE `Unity.IL2CPP-win-x64` build ships
- Game assemblies from the generated interop dir: `Assembly-CSharp.dll` (:141-142), plus
  `FM.UI`, `FM.GamePlugin`, `FM.Match`, `SI.Core`, `SI.Bindable`, `UnityEngine.*` (100+ refs)

So it **compiles against interop assemblies** (`using FM.GamePlugin; using SI.Core;`) and only
falls back to runtime lookup for optional things:

```csharp
var type = Il2CppType.Of<FM.GamePlugin.GameInteropSubsystem>();          // plugin/GameTools.cs:43
var objects = UnityEngine.Resources.FindObjectsOfTypeAll(type);          //           :44
var type = typeof(FM.UI.GameReference).Assembly.GetType("FM.UI." + name); // plugin/LiveTools.cs:288
var type = AppDomain.CurrentDomain.GetAssemblies().Select(a => a.GetType(fullName))... // :312
```

No `ClassInjector` for game types; it is used only to inject the plugin's own behaviour:
`ClassInjector.RegisterTypeInIl2Cpp<MainThreadDriver>()` + `new GameObject(...).AddComponent(
Il2CppType.Of<MainThreadDriver>())` (`plugin/MainThreadDriver.cs:105-109`). `Update()` drains a
`ConcurrentQueue<Action>` with a 64-action / 4 ms budget (`plugin/MainThread.cs:23-41`,
`plugin/MainThreadDriver.cs:73-86`). HTTP threads block on a `TaskCompletionSource`; after
5 s the read is cancelled before execution and returns `504 cancelled_before_execution`
(`plugin/LiveTools.cs:166-188`).

## 2. Getting game objects

There is no `GameModules` singleton in this plugin and no `FindObjectOfType` scan on the hot
path. Instances are **captured by Harmony prefixes** as the game calls its own methods:

| object | hook | file:line |
|---|---|---|
| `GameInteropSubsystem` | `SendEvent(uint, InteropReference, TypedValue)` prefix → `Shared.CaptureInterop` | `plugin/Patches.cs:214-231` |
| `FM.GamePlugin.GamePlugin` | `GamePlugin.SendEvent` prefix (manual patch) | `plugin/Patches.cs:472-486` |
| `SI.Core.EventDispatcher` | `EventDispatcher.SendEvent` prefix | `plugin/Patches.cs:241-257` |
| `SI.Core.EventSubsystem` | `EventSubsystem.SendEvent` prefix | `plugin/Patches.cs:259-275` |

Fallback + subsystems are typed calls into the game's own container:

```csharp
Interop = SI.Core.GameSubsystems.Get<GameInteropSubsystem>();   // plugin/LiveTools.cs:194
var subsystem = SI.Core.GameSubsystems.Get<SI.Bindable.BindingSubsystem>(); // plugin/BindingTools.cs:28
```
…with an enumeration fallback over `SI.Core.GameSubsystems.s_subsystems` (`BindingTools.cs:42-59`).

The active manager is found by **walking the Bindings tree**, not by type lookup:

```csharp
if (node.Name == "Human") { var reference = Raw(node.Value)?.TryCast<FM.UI.PersonReference>(); ... }
// plugin/LiveTools.cs:338-349 — errors if 0 or >1 candidates (:280-281)
```
Other roots: `FM.UI.GameReference.GetInstance()` (:273), `match` → `MatchCommands.CurrentReference()`
(:274), and `singleton:Name` → `FM.UI.<Name>Reference.GetInstance()` by reflection (:284-291).

## 3. The inbox (most important)

### 3.1 Reading the list

The client asks the plugin which properties exist, then opens a **subscription handle**:

```js
const properties = await api("properties", { source, path, filter: name });   // mcp/inbox-tools.mjs:48
const opened = await api("open", { source, path, property: property.id, contexts }, true); // :59
```
Required contexts are discovered per property (`GetContextsInternal`, `plugin/LiveTools.cs:335-336,
392-393`) and supplied as `human/Human = {source:"human"}`, `team/Team = <Team handle>`,
`StringType:""`, `PortalMessagesTab:0` (`mcp/inbox-tools.mjs:24-30`; `mcp/news-tools.mjs:14-15`).

| data | property name | evidence |
|---|---|---|
| list, unread only | `HumanPortalUnreadMessages` | `mcp/inbox-tools.mjs:90` |
| list, full | `HumanPortalFilteredMessages` | `mcp/inbox-tools.mjs:90`; `plugin/NewsCommands.cs:27` |
| unread counter | `NumberUnreadMessages` (on `human`) | `plugin/InboxManagement.cs:17` |
| list length | handle value `.count` | `mcp/inbox-tools.mjs:92` |
| row type | must be `FM.UI.NewsItemReference` | `mcp/inbox-tools.mjs:101`; `plugin/NewsCommands.cs:115` |
| row identity | `InteropReference.GetPersistentIdentity()` (native 0-arg) | `plugin/NewsCommands.cs:62-63` |

Read-state commands deliberately **reject the unread-only list** (`plugin/NewsCommands.cs:27-28`).

### 3.2 One message's fields

Fields are not on `NewsItemReference`; each is a separate subscription whose source is the
**list handle** and whose `path` is the row index (`player-attributes`-style per-field channels):

| field we asked about | upstream property | note |
|---|---|---|
| subject | `NewsTitleString` | `mcp/inbox-tools.mjs:110`; `plugin/NewsCommands.cs:250` |
| body | `NewsBodyString` | `mcp/inbox-tools.mjs:111` |
| read flag | `NewsItemHasBeenRead` (`System.Boolean`) | `:112`; `plugin/NewsCommands.cs:56-59` |
| tag / important | `NewsItemIsImportant` | `:113`; only writable tag |
| requires response | `CanRespond` **and** `NewsHasResponded` | `:114-115`; pending = `canRespond && !hasResponded` (`:191`) |
| sender | **none** | no sender/author property anywhere (`grep -rni sender` → 0 hits) |
| replies offered | `SpeakTo` → `Actions` → `PrimaryNpcWithActions` → `Actions` → bucket | `mcp/news-tools.mjs:47-54` |

Reply buckets are exactly `RequiredActions`, `OptionalActions`, `AdviceActions`, `ExitActions`
(`plugin/NewsCommands.cs:104`; `mcp/news-tools.mjs:4`). Related/reply metadata:
`NewsRelatedNewsItems`, `AttachmentsNewsItem`, `NewsItemActionDataReferences`
(`mcp/news-tools.mjs:73-75`). Each reply row is a `Record`; the plugin checks `IsDisabled`,
`IsSimpleButton`, `IsPopupButton`, `IsExitButton`, `IsContinueMatchFlowButton`,
`IsOpenPanelAction`, `Event`, `ActionResponseId`, `ActionResponseValue`,
`ConfirmationDialogData`, `OKDialogData`, `ActionTitle` (`plugin/NewsCommands.cs:144-177`).

### 3.3 Writing

| action | call | evidence |
|---|---|---|
| mark read | `GameSubsystems.Get<GameInteropSubsystem>().SendEvent(75, newsItemRef, TypedValue.Create(true))` | `plugin/NewsCommands.cs:88-91` |
| mark unread | `SendEvent(138, newsItemRef, TypedValue.Create(false))` | `plugin/NewsCommands.cs:93-102` |
| reply | `SendEvent(27, newsItemRef, MakeObjectTypedValue(record{ActionResponseId, ActionResponseValue}))` | `plugin/NewsCommands.cs:167-169, 261-264` |
| mark all read | `SendEvent((uint)InteropEventIDs.EventFmxMarkAllHumanMessagesAsRead, human, teamValue)`; preview reports `eventId = 99` | `plugin/InboxManagement.cs:35, 43-45` |
| important tag | property write `POST /api/v1/internal/update?handle=…&apply=true` with JSON `true` | `mcp/inbox-flags-and-promises-tools.mjs:104-109` |

`NewsCommands.cs:12-14` documents *why* 27 is used: `NEWS_ITEM_UI_HANDLER::playerEvent(27)`
consumes the two response fields and forwards to the server handler; the managed
`NewsResponseActionEvent`/`SpeakToActionEvent` are not called because they also navigate UI.

### 3.4 How the member names were discovered

1. `InteropEventIDs` enum → numeric event IDs (`plugin/Patches.cs:28-55`; dumped by
   `InternalCommands.Registry`, `plugin/InternalCommands.cs:154-157`).
2. `PropertyIdentifierSet.Instance.m_idToInfo` → **name↔property-ID registry**, the single most
   reusable discovery primitive: `PropertyId("NewsTitleString")` (`InternalCommands.cs:127-140`).
3. `GET /api/v1/live/properties` returns `{id, hex, name, contexts}` for any source
   (`plugin/LiveTools.cs:361-378`), and `AcceptsProperty` validates it (:388-391).
4. Harmony prefix on `SendEvent` + a generic `Describe.Object` reflection dumper logs live
   event payloads so record field hashes can be recovered (`plugin/Patches.cs:57-120, 175-189`).
5. Recovered hex keys are then hardcoded, e.g. `0x7a637056` (response id) and `0x73663370`
   (response value) in `plugin/NewsCommands.cs:168-169`.

### 3.5 Integrity pattern used on every inbox write

Preview computes a SHA-256 token over `{sessionId, epoch, human, team, identity, path, isRead,
list fingerprint, revision}` (`plugin/NewsCommands.cs:64-69`); the write recomputes it and
refuses on mismatch (:86, :97). Before and after, the row identity is re-read so list reordering
fails instead of acting on a neighbour (:62-63, :126-128). The client additionally re-walks the
full list to locate `expectedNewsIdentity` rather than trusting an index
(`mcp/inbox-flags-and-promises-tools.mjs:8-42`) and invalidates its paging cursor if the head
row changes (`mcp/inbox-tools.mjs:209-216`).

## 4. The UI tree

Present, but **development-only**. `UiTools` walks UI Toolkit `VisualElement`s:

```csharp
var manager = SI.UI.DocumentManager.Instance; manager.GetRoots(roots);   // plugin/UiTools.cs:97-108
var root = document.rootVisualElement;                                   // :296
rootCount = ((BaseRuntimePanel)panel).visualTree?.childCount ?? 0;        // :265
```
Tree export emits `{path, type, name, text, rect, visible, enabled, children}` (`:432-446`);
`text` is read only when the native class derives from `TextElement` (`:896-905`); lookup is by
`element.name` and/or visible text (`:949-1001`).

No production tool reads it. `/ui/click` is hard-disabled (`410`, `plugin/HttpApi.Diagnostics.cs:
21-22`), all `/ui/*` routes return `403` unless `FM_ASSISTANT_DEV_MODE=1` (:19-24), and UI events
are only logged for protocol recovery (`plugin/Patches.cs:191-212`). **All inbox data above comes
from Bindings, not from labels.**

## 5. Transport

Raw `TcpListener` + hand-written HTTP/1.1, no ASP.NET:

```csharp
_listener = new TcpListener(IPAddress.Loopback, Port);  // plugin/HttpApi.cs:32 (DefaultPort 27190, :14)
```
accept loop on one background thread, `ThreadPool.QueueUserWorkItem(HandleClient)` (:48-56),
manual request-line/header/`Content-Length` parsing (:87-150), response always
`Connection: close` (:257-268). `FM_ASSISTANT_PORT` overrides the port (:24-28).

Dispatch order: `/health` unauthenticated (`GET` only) → `AuthGuard.Validate` → four domain
routers → diagnostics router (`plugin/HttpApi.cs:167-211`). Statuses used: 200/400/401/403/405/
500/504 (:245-255). Envelope is `{"ok":true,...}` / `{"ok":false,"error":"…"}` (:270).

`/health` returns plugin version, loaded assembly id, `patchesApplied`, `authRequired`,
`devMode`, instance pointers, pending actions and a main-thread heartbeat
(`plugin/HttpApi.cs:222-243`; heartbeat in `plugin/MainThreadDriver.cs:60-67`).

Auth: 32 random bytes → 64-hex token, written atomically as JSON to
`%LOCALAPPDATA%\FMAssistant\session.token` with `{token,pid,port,devMode,authRequired,startedAt}`
(`plugin/AuthGuard.cs:143-190`); accepted as `Authorization: Bearer …` or
`x-fm-assistant-token`, compared with `CryptographicOperations.FixedTimeEquals` (:192-215).
The Node client re-reads the file on 401 and retries once (`mcp/fm-assistant-mcp.mjs:61-83`;
`mcp/core/auth.mjs:9-44`).

## 6. Progressive disclosure

`tools/list` returns exactly four gateway tools unless `FM_ASSISTANT_EXPOSE_ALL_TOOLS=1`:
`plugin_health`, `fm_discover`, `fm_call`, `fm_continue_game` (`mcp/fm-assistant-mcp.mjs:704-760,
815`). The real catalog is the `definitions` array in `mcp/extended-tools.mjs` — 314 tuples
`[name, description, properties, required, handler]`, converted at the bottom to both the tool
list and a name→handler map:

```js
handlers: Object.fromEntries(definitions.map(([name, , , , handler]) => [name, handler])) // :697
```
Resolution is an exact-string lookup, not a prefix convention: `fm_call` → `callTool(name, params)`
→ schema validation → `resolveToolMetadata` → `ExecutionQueue.run` (reads concurrent, writes and
shared-state tools serial) → `extended.handlers[name](args)` or a small hardcoded switch
(`mcp/fm-assistant-mcp.mjs:381-401, 476-500`). `fm_discover` filters on
`{domain, readOnly, exclusiveState, riskLevel, requiresOutOfMatch}` from `mcp/tool-catalog.mjs:19-81`,
scores name/description with a Chinese↔English synonym table (:123-172), and returns either
compact `{name, domain, readOnly, required, params}` or full `inputSchema` (:210-247).
`plugin_health` calls `/health` then probes `live/properties?source=human&filter=Team` to
separate "online" from "save loaded" (`mcp/fm-assistant-mcp.mjs:597-624`).
`fm_continue_game` reads `get_continue_game_state` and only then calls `request_continue_game`
with the returned `gameIdentity`/`choiceToken`/`mutationCursor` (:834-860).

## 7. Safety gates

Enforced at three layers, in this order:

1. **Node gate** — `excludedTools` removes press-conference answering, all conversation tools
   and (unless `FM_ASSISTANT_MODE=autonomous`) 17 match-write tools
   (`mcp/fm-assistant-mcp.mjs:282-299`; rejection text: "match read-only, conversations by the
   player", :385-390). Assistant mode also refuses any `requiresOutOfMatch` write while
   `/api/v1/match/state` reports an active coaching match (:467-492).
2. **Build gate** — SHA-256 of `fm_Data/Plugins/x86_64/game_plugin.dll` *and* `GameAssembly.dll`
   must equal known builds, otherwise `RequireKnownProtocol()` throws for every write route
   (`plugin/RuntimeCapabilities.cs:9-17, 44-51`). Stated rules:
   `{noUiInput:true, expectedStateRequired:true, dispatchAloneIsSuccess:false,
   unknownResultAutoRetry:false}` (:158-159).
3. **Command gate** — preview token must match a fresh read; `operationId` is journaled and a
   duplicate ID or a fingerprint-equivalent intent is refused rather than replayed
   (`plugin/ContinueRequestGuard.cs:27-40`). Receipts stay `dispatched_unverified` until an
   independent read verifies them (`plugin/DispatchJournal.cs:18-19, 89-113`).

What it explicitly will not do: answer press-conference questions (`mcp/news-tools.mjs:229-230`;
only open/start/delegate handoff, :231, 279-292); execute contract-initiation actions
`PersonOfferContract`/`PersonApproachToSign` (`plugin/ActionCommands.cs:36-55`,
`silentExecutionImplemented:false`); confirm an external player's final contract in-game
(`plugin/RuntimeCapabilities.cs:150-153, 270`); set `keep`/`reminder`/`archive` flags — returns
`blocked, zeroDispatches` (`mcp/inbox-flags-and-promises-tools.mjs:56-67`); write any property or
send any event outside the production allowlists (`plugin/InternalCommands.cs:22-105, 107-121,
213, 238`); perform UI input (`410`, see §4).

## 8. Reusable files (shortlist)

| file | why |
|---|---|
| `plugin/LiveTools.cs` | The whole subscription model: properties+contexts→handle, epoch/revision, read/close, identity, 128-handle cap. |
| `plugin/InternalCommands.cs` | `PropertyIdentifierSet` name↔ID registry and the event/property allowlists. |
| `plugin/NewsCommands.cs` | Exact inbox state machine: field names, read/unread/response event IDs, reply-row validation. |
| `plugin/InboxManagement.cs` | Mark-all-read command + unread-count preflight. |
| `mcp/inbox-tools.mjs` | List paging/cursor and per-field hydration with handle budget. |
| `mcp/news-tools.mjs` | Reply/choice/session chain and press-conference handoff boundary. |
| `mcp/tool-catalog.mjs` | Domain/risk/read-only metadata + progressive-discovery scoring (data, not code). |
| `plugin/ContinueRequestGuard.cs` | Preview-token + dedup + preflight pattern for irreversible actions. |
| `plugin/DispatchJournal.cs` | `dispatched_unverified`→`verified` receipt lifecycle. |
| `plugin/Patches.cs` | What to hook (and how to capture instances) if we ever inject. |
| `plugin/HttpApi.cs` + `AuthGuard.cs` | Route/envelope/auth shape to mirror (not the parser). |
| `plugin/UiTools.cs` | UI Toolkit traversal, if we ever need labels as a fallback. |

## What we should copy vs write ourselves

**Copy as data (highest value, stack-independent)**

- Inbox property names and contexts: `HumanPortalFilteredMessages`,
  `HumanPortalUnreadMessages`, `NumberUnreadMessages`, `NewsTitleString`, `NewsBodyString`,
  `NewsItemHasBeenRead`, `NewsItemIsImportant`, `CanRespond`, `NewsHasResponded`, `SpeakTo`,
  `Actions`, `PrimaryNpcWithActions`, the four action buckets, `Human`/`Team`.
- Event IDs and semantics: 75 read, 138 unread, 27 news reply, 99 mark-all-read
  (`EventFmxMarkAllHumanMessagesAsRead`), 13 continue; reply payload keys
  `0x7a637056`/`0x73663370`; the `Event`/`Is*Button` row flags.
- The call sequences in §3.1-3.3, including "full list only for read-state", "row identity
  before and after", and "per-field subscription, closed immediately".
- The 314 tool descriptions/schemas and the `{domain, readOnly, exclusiveState, riskLevel,
  requiresOutOfMatch}` table as catalog seed — re-emit them from Rust rather than re-deriving.
- `GetPersistentIdentity()` format (comma-separated `typeId:nativeId` pairs) as the stable
  cross-reference key; `PropertyIdentifierSet` as the name→ID resolver if we get a live bridge.

**Copy as design**

- Handle lifecycle: `open(property, contexts) → read(path, depth) → close`, with an epoch that
  invalidates stale handles.
- Preview-token fingerprint over *all* state that could invalidate the action, then recompute
  immediately before dispatch.
- `operationId` journaling with fingerprint dedup; `dispatched_unverified` is not success;
  never auto-retry an unknown result.
- Read/write split execution queue; progressive disclosure of 4 meta-tools over a large catalog.
- Safety policy as an explicit allowlist at the edge, plus capability/build gating.

**Write ourselves (tied to their C#/IL2CPP/Node stack)**

- All interop plumbing: `Il2CppInterop`, `ClassInjector`, Harmony prefixes, `Il2CppType.Of<>`,
  `GameSubsystems.Get<>`, native `TypedValue`/`Record`/`Bindings` handling. Nothing here
  transfers to a Rust save-file reader.
- Their HTTP server (raw `TcpListener`) and Node MCP gateway: use Rust `axum`/`hyper` + a Rust
  MCP transport; keep only the envelope/auth/health contract.
- The C# handler bodies (314 `*Commands.cs`): their value is the sequences and property names,
  which we can call from Rust only if we build our own live bridge.
- Handle UAF/taint bookkeeping (`MarkAncestorsTainted`, `AbandonedByKey`): an artifact of
  native pointers, irrelevant to a save reader.
- Practical consequence: subject/body/reply text can come from our save reader offline, but
  read flags, importance, `CanRespond`, reply availability and any write are **live-only** in
  this design — our server must degrade explicitly when the game is not running, exactly as
  their `awaiting_response` / `no_active_save` paths do.

---
**Summary**

1. Upstream is `BasePlugin` + a Harmony-captured `GameInteropSubsystem`, not `BaseUnityPlugin`/`GameModules`; interop versions come from the installed BepInEx 6 BE, not NuGet.
2. All game data flows through `SI.Bindable.Bindings` subscriptions: `properties → open(property,contexts) → read(handle,path)` with a per-row `NewsItemReference` identity.
3. Inbox fields are separate properties (`NewsTitleString`, `NewsBodyString`, `NewsItemHasBeenRead`, `NewsItemIsImportant`, `CanRespond`/`NewsHasResponded`); there is no sender field and no tag beyond "important".
4. Writes are native events 75/138/27/99 plus one allowlisted property write; every one is preview-token gated, deduped by `operationId`, and left `dispatched_unverified`.
5. Reuse the names, IDs, sequences, metadata and guard design; rewrite the transport, MCP layer and all IL2CPP plumbing for Rust.
