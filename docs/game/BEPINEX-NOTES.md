# Upstream notes: MadDogFG/fm27-assistant-mcp (BepInEx 6 / IL2CPP)

Source <https://github.com/MadDogFG/fm27-assistant-mcp> @ `f83950f` (2026-11-26), MIT; clone
`/tmp/opencode/upstream`. ~18.8k LOC C# plugin, 314 MCP tools.
`upstream/` below is their `bepinex-plugin/FMAssistant/`, not this repository's `plugin/`.

## 1. Bootstrap

`BasePlugin`, not `BaseUnityPlugin` — the plugin has no `Update()` of its own:

```csharp
[BepInPlugin(Guid, "FM Assistant", Version)]  public class Plugin : BasePlugin   // upstream/Plugin.cs:9-10
```
`Load()` starts HTTP first, then patches unless a `patches.off` marker exists, then installs the
driver: `HttpApi.Start()` (`upstream/Plugin.cs:23`), `harmony.PatchAll()` (:38), manual patches
(:52), `MainThreadDriver.Install()` (:67).

Versions are **not pinned by NuGet**. csproj is `net6.0` (:3); every reference is a `HintPath` into the installed game, `<Private>false</Private>`: `BepInEx/core/BepInEx.Core.dll` (:45-46), `BepInEx.Unity.IL2CPP.dll` (:57-58), `0Harmony.dll` (:17-18), `Il2CppInterop.Runtime` (:89-90), `.Common` (:77), `.Generator` (:81), `.HarmonySupport` (:85) — i.e. whatever BepInEx 6 BE `Unity.IL2CPP-win-x64` ships. Game types come from the generated interop assemblies (`Assembly-CSharp.dll` :141-142, plus `FM.UI`, `FM.GamePlugin`, `FM.Match`, `SI.Bindable`), so the code **compiles against interop** (`using FM.GamePlugin; using SI.Core;`) and uses runtime lookup only for optional paths: `Resources.FindObjectsOfTypeAll(Il2CppType.Of<GameInteropSubsystem>())` (`upstream/GameTools.cs:43-44`), `Assembly.GetType("FM.UI."+name)` (`upstream/LiveTools.cs:288`), `AppDomain…GetAssemblies().Select(a => a.GetType(fullName))` (:312).

`ClassInjector` is only for the plugin's own type: `RegisterTypeInIl2Cpp<MainThreadDriver>()` +
`new GameObject(...).AddComponent(Il2CppType.Of<MainThreadDriver>())`
(`upstream/MainThreadDriver.cs:105-109`). `Update()` drains a `ConcurrentQueue<Action>` at 64
actions / 4 ms (`upstream/MainThread.cs:23-41`, `upstream/MainThreadDriver.cs:73-86`). HTTP threads
wait on a `TaskCompletionSource`; after 5 s the queued read is cancelled and returns
`504 cancelled_before_execution` (`upstream/LiveTools.cs:166-188`).

## 2. Getting game objects

No `GameModules`, no `FindObjectOfType` on the hot path. Instances are **captured by Harmony
prefixes** as the game calls itself: `GameInteropSubsystem.SendEvent` → `Shared.CaptureInterop`
(`upstream/Patches.cs:214-231`), `GamePlugin.SendEvent` (:472-486), `EventDispatcher.SendEvent`
(:241-257), `EventSubsystem.SendEvent` (:259-275). Fallback and subsystem access are typed:
`SI.Core.GameSubsystems.Get<GameInteropSubsystem>()` (`upstream/LiveTools.cs:194`),
`.Get<SI.Bindable.BindingSubsystem>()` (`upstream/BindingTools.cs:28`), plus an enumeration fallback
over `GameSubsystems.s_subsystems` (`BindingTools.cs:42-59`).

The active manager is found by **walking the Bindings tree** for `node.Name == "Human"` and
casting to `FM.UI.PersonReference`; 0 or >1 candidates is an error
(`upstream/LiveTools.cs:280-281,338-349`). Other roots: `FM.UI.GameReference.GetInstance()` (:273),
`match` → `MatchCommands.CurrentReference()` (:274), `singleton:Name` →
`FM.UI.<Name>Reference.GetInstance()` via reflection (:284-291).

## 3. The inbox

**List.** Client discovers the property, then opens a subscription with
`properties {source,path,filter}` → `open {source,path,property,contexts}`
(`mcp/inbox-tools.mjs:48,59`). Contexts come from `GetContextsInternal`
(`upstream/LiveTools.cs:335-336,392-393`) and are supplied as `human/Human={source:"human"}`,
`team/Team=<Team handle>`, `StringType:""`, `PortalMessagesTab:0`
(`mcp/inbox-tools.mjs:24-30`; `mcp/news-tools.mjs:14-15`).

| data | property | evidence |
|---|---|---|
| unread list / full list | `HumanPortalUnreadMessages` / `HumanPortalFilteredMessages` | `mcp/inbox-tools.mjs:90`; `upstream/NewsCommands.cs:27` |
| unread counter | `NumberUnreadMessages` on `human` | `upstream/InboxManagement.cs:17` |
| row | must be `FM.UI.NewsItemReference` | `mcp/inbox-tools.mjs:101`; `upstream/NewsCommands.cs:115` |
| row identity | `InteropReference.GetPersistentIdentity()` (native, 0-arg) | `upstream/NewsCommands.cs:62-63` |

Read-state commands refuse the unread-only list (`upstream/NewsCommands.cs:27-28`).

**One message.** Fields live on separate subscriptions whose source is the *list handle* and
whose `path` is the row index:

| field | property | note |
|---|---|---|
| subject | `NewsTitleString` | `mcp/inbox-tools.mjs:110`; `upstream/NewsCommands.cs:250` |
| body | `NewsBodyString` | `mcp/inbox-tools.mjs:111` |
| read flag | `NewsItemHasBeenRead` (`System.Boolean`) | :112; `upstream/NewsCommands.cs:56-59` |
| tag | `NewsItemIsImportant` | :113 (the only writable tag) |
| requires response | `CanRespond` + `NewsHasResponded` | :114-115; pending = `canRespond && !hasResponded` (:191) |
| sender | **none** | no sender/author property in repo (`grep -rni sender` → 0) |
| replies | `SpeakTo`→`Actions`→`PrimaryNpcWithActions`→`Actions`→bucket | `mcp/news-tools.mjs:47-54` |

Buckets: `RequiredActions`, `OptionalActions`, `AdviceActions`, `ExitActions`
(`upstream/NewsCommands.cs:104`). Related data: `NewsRelatedNewsItems`, `AttachmentsNewsItem`,
`NewsItemActionDataReferences` (`mcp/news-tools.mjs:73-75`). A reply row is a `Record` validated
on `IsDisabled`, `IsSimpleButton`, `IsPopupButton`, `IsExitButton`, `IsContinueMatchFlowButton`,
`IsOpenPanelAction`, `Event`, `ActionResponseId`, `ActionResponseValue`, `ConfirmationDialogData`,
`OKDialogData`, `ActionTitle` (`upstream/NewsCommands.cs:144-177`).

**Writes.**

| action | call | evidence |
|---|---|---|
| read | `SendEvent(75, newsItemRef, TypedValue.Create(true))` | `upstream/NewsCommands.cs:88-91` |
| unread | `SendEvent(138, newsItemRef, TypedValue.Create(false))` | `upstream/NewsCommands.cs:93-102` |
| reply | `SendEvent(27, newsItemRef, MakeObjectTypedValue(record{respId, respValue}))` | `upstream/NewsCommands.cs:167-169,261-264` |
| all read | `SendEvent(EventFmxMarkAllHumanMessagesAsRead, human, team)`; preview says `eventId=99` | `upstream/InboxManagement.cs:35,43-45` |
| important | Update the *bound* `NewsItemIsImportant` leaf: `GameInteropSubsystem.UpdateChannelData(channel.Key, TypedValue.Create(true))`. The higher-level HTTP handle is the upstream wrapper, not a setter on the message reference. | [subscribe + update](https://github.com/MadDogFG/fm27-assistant-mcp/blob/f83950f60f2a221db9e0ea37c14453c3d3c0130e/mcp/inbox-flags-and-promises-tools.mjs#L81-L109), [native call](https://github.com/MadDogFG/fm27-assistant-mcp/blob/f83950f60f2a221db9e0ea37c14453c3d3c0130e/bepinex-plugin/FMAssistant/LiveTools.cs#L75-L81) |

`upstream/NewsCommands.cs:12-14`: `NEWS_ITEM_UI_HANDLER::playerEvent(27)` consumes the two response
fields; `NewsResponseActionEvent`/`SpeakToActionEvent` are avoided because they also navigate UI.

**How names were discovered.** (1) `InteropEventIDs` enum → numeric IDs
(`upstream/Patches.cs:28-55`; dumped via `upstream/InternalCommands.cs:154-157`).
(2) `PropertyIdentifierSet.Instance.m_idToInfo` → name↔ID registry, i.e.
`PropertyId("NewsTitleString")` (`InternalCommands.cs:127-140`) — the most reusable primitive.
(3) `GET /api/v1/live/properties` returns `{id,hex,name,contexts}` for any source
(`upstream/LiveTools.cs:361-378`); `AcceptsProperty` validates (:388-391). (4) A Harmony prefix on
`SendEvent` plus a generic reflection dumper logs real payloads so record hashes can be recovered
(`upstream/Patches.cs:57-120,175-189`); recovered keys are then hardcoded, e.g.
`0x7a637056`/`0x73663370` (`upstream/NewsCommands.cs:168-169`).

**Integrity.** Preview fingerprints `{sessionId, epoch, human, team, identity, path, isRead, list
fingerprint, revision}`; the write recomputes and refuses on mismatch
(`NewsCommands.cs:64-69,86,97`). Row identity is re-read before/after so reordering fails instead
of hitting a neighbour (:62-63,126-128). The client re-walks the full list to find
`expectedNewsIdentity` (`mcp/inbox-flags-and-promises-tools.mjs:8-42`) and drops its cursor if the
head row moves (`mcp/inbox-tools.mjs:209-216`).

## 4. UI tree

Present but **development-only**. `SI.UI.DocumentManager.Instance.GetRoots(...)`
(`upstream/UiTools.cs:97-108`), `UIDocument.rootVisualElement` (:296), `BaseRuntimePanel.visualTree`
(:265). Export emits `{path,type,name,text,rect,visible,enabled,children}` (:432-446); text only
if the native class derives `TextElement` (:896-905); lookup by `element.name`/text (:949-1001).
No production tool uses it: `/ui/click` returns 410 (`upstream/HttpApi.Diagnostics.cs:21-22`) and
every `/ui/*` route is 403 unless `FM_ASSISTANT_DEV_MODE=1` (:19-24). Inbox data is never read
from labels.

## 5. Transport

Raw `TcpListener` + hand-written HTTP/1.1: `new TcpListener(IPAddress.Loopback, Port)` with `DefaultPort = 27190` (`upstream/HttpApi.cs:14,32`), accept thread + `ThreadPool` per client (:48-56), manual header/`Content-Length` parse (:87-150), always `Connection: close` (:257-268); `FM_ASSISTANT_PORT` overrides (:24-28). Order: unauthenticated `GET /health` → `AuthGuard.Validate` → four domain routers → diagnostics (:167-211); statuses 200/400/401/403/405/500/504 (:245-255); envelope `{"ok":true,…}` / `{"ok":false,"error":…}` (:270). `/health` includes version, assembly id, `patchesApplied`, `authRequired`, `devMode`, instance pointers, pending count and a main-thread heartbeat (:222-243; `upstream/MainThreadDriver.cs:60-67`).

Auth: 32 random bytes → 64-hex token, atomically written as JSON to
`%LOCALAPPDATA%\FMAssistant\session.token` with `{token,pid,port,devMode,authRequired,startedAt}`
(`upstream/AuthGuard.cs:143-190`); accepted as `Authorization: Bearer …` or
`x-fm-assistant-token`, compared with `FixedTimeEquals` (:192-215). The Node client re-reads on
401 and retries once (`mcp/fm-assistant-mcp.mjs:61-83`; `mcp/core/auth.mjs:9-44`).

## 6. Progressive disclosure

`tools/list` ships four tools unless `FM_ASSISTANT_EXPOSE_ALL_TOOLS=1`: `plugin_health`, `fm_discover`, `fm_call`, `fm_continue_game` (`mcp/fm-assistant-mcp.mjs:704-760,815`). The catalog is the `definitions` array in `mcp/extended-tools.mjs`: 314 tuples `[name, description, properties, required, handler]`, turned into tools **and** a handler map at `:694-697`. Resolution is exact string lookup: `fm_call` → `callTool` → schema validation → `resolveToolMetadata` → `ExecutionQueue.run` (reads concurrent, writes/shared state serial) → `extended.handlers[name]` or a small switch (`mcp/fm-assistant-mcp.mjs:381-401,476-500`). `fm_discover` filters `{domain, readOnly, exclusiveState, riskLevel, requiresOutOfMatch}` (`mcp/tool-catalog.mjs:19-81`), scores with a Chinese↔English synonym table (:123-172), returns compact params or full schema (:210-247). `plugin_health` = `/health` + `live/properties?source=human&filter=Team` probe to separate online from save-loaded (`mcp/fm-assistant-mcp.mjs:597-624`). `fm_continue_game` reads `get_continue_game_state`, then `request_continue_game` with its `gameIdentity`/`choiceToken`/`mutationCursor` (:834-860).

## 7. Safety gates

(1) **Node**: `excludedTools` removes press-conference answering, all conversation tools, and 17 match-write tools unless `FM_ASSISTANT_MODE=autonomous` (`mcp/fm-assistant-mcp.mjs:282-299`; "match read-only, conversations by the player", :385-390); assistant mode also blocks any `requiresOutOfMatch` write while `/api/v1/match/state` shows an active coaching match (:467-492). (2) **Build**: SHA-256 of `game_plugin.dll` *and* `GameAssembly.dll` must match known builds or `RequireKnownProtocol()` fails every write (`upstream/RuntimeCapabilities.cs:9-17,44-51`); declared rules `{noUiInput, expectedStateRequired, dispatchAloneIsSuccess:false, unknownResultAutoRetry:false}` (:158-159). (3) **Command**: preview token must match a fresh read; duplicate `operationId` or a fingerprint-equivalent intent is refused, never replayed (`upstream/ContinueRequestGuard.cs:27-40`); receipts stay `dispatched_unverified` until independently verified (`upstream/DispatchJournal.cs:18-19,89-113`).

Refusals: press-conference answers (`mcp/news-tools.mjs:229-230`; only open/start/delegate
handoff, :231,279-292); `PersonOfferContract`/`PersonApproachToSign`
(`upstream/ActionCommands.cs:36-55`, `silentExecutionImplemented:false`); an external player's final
contract confirmation (`upstream/RuntimeCapabilities.cs:150-153,270`); `keep`/`reminder`/`archive`
flags return `blocked, zeroDispatches` (`mcp/inbox-flags-and-promises-tools.mjs:56-67`); any
event/property outside the allowlists (`upstream/InternalCommands.cs:22-105,107-121,213,238`); UI
input (410).

## 8. Reusable files

| file | why |
|---|---|
| `upstream/LiveTools.cs` | Subscription model: property+contexts→handle, epoch/revision, read/close, identity, 128-handle cap. |
| `upstream/InternalCommands.cs` | `PropertyIdentifierSet` name↔ID registry + event/property allowlists. |
| `upstream/NewsCommands.cs` | Inbox state machine: field names, event IDs, reply-row validation. |
| `upstream/InboxManagement.cs` | Mark-all-read with unread-count preflight. |
| `mcp/inbox-tools.mjs` | List paging/cursor and per-field hydration under a handle budget. |
| `mcp/news-tools.mjs` | Reply/choice/session chain and the press-conference boundary. |
| `mcp/tool-catalog.mjs` | Domain/risk/read-only metadata + discovery scoring (data, not code). |
| `upstream/ContinueRequestGuard.cs`, `DispatchJournal.cs` | Preview-token/dedup/preflight and the `dispatched_unverified`→`verified` receipt lifecycle. |
| `upstream/Patches.cs` | What to hook and how instances are captured, if we ever inject. |
| `upstream/HttpApi.cs`, `AuthGuard.cs` | Route/envelope/auth contract to mirror (not the parser). |

## What we should copy vs write ourselves

**Copy as data (stack-independent, highest value).** Property names and contexts: `HumanPortalFilteredMessages`, `HumanPortalUnreadMessages`, `NumberUnreadMessages`, `NewsTitleString`, `NewsBodyString`, `NewsItemHasBeenRead`, `NewsItemIsImportant`, `CanRespond`, `NewsHasResponded`, `SpeakTo`, `Actions`, `PrimaryNpcWithActions`, the four buckets, `Human`, `Team`. Event IDs/semantics: 75 read, 138 unread, 27 reply, 99 mark-all-read, 13 continue; reply payload keys `0x7a637056`/`0x73663370`; row flags `Event`, `Is*Button`, `IsDisabled`. The §3 call sequences (full list only for read-state, identity before/after, per-field subscribe then close). The 314 tool descriptions/schemas and the `{domain, readOnly, exclusiveState, riskLevel, requiresOutOfMatch}` table as catalog seed. `GetPersistentIdentity()` (comma-separated `typeId:nativeId`) as the cross-reference key, and `PropertyIdentifierSet` as name→ID resolver if we ever have a live bridge.

**Copy as design.** Handle lifecycle `open(property,contexts) → read(path,depth) → close` with an epoch that invalidates stale handles; preview-token fingerprint over every input that could invalidate the action, recomputed immediately before dispatch; `operationId` journaling with fingerprint dedup and `dispatched_unverified` ≠ success, never auto-retry; read/write split queue; 4 meta-tools over a large catalog; safety as an explicit edge allowlist plus build/capability gate.

**Write ourselves.** All interop plumbing (`Il2CppInterop`, `ClassInjector`, Harmony, `Il2CppType.Of<>`, `GameSubsystems.Get<>`, native `TypedValue`/`Record`/`Bindings`); the raw `TcpListener` server and the Node gateway (use Rust `axum`/MCP, keep only the contract); the 314 C# handler bodies (value is their sequences/names, which need our own bridge to execute); the UAF/taint bookkeeping (`MarkAncestorsTainted`, `AbandonedByKey`), which is native-pointer-specific. Practical: subject/body/reply text can come from our save reader offline, but read flags, importance, `CanRespond`, reply availability and every write are live-only — degrade explicitly like their `awaiting_response` / `no_active_save` paths.

---
**Summary**

1. Upstream is `BasePlugin` + Harmony-captured `GameInteropSubsystem`; BepInEx 6 BE / Il2CppInterop versions come from the installed game, not NuGet.
2. All game data flows through `SI.Bindable.Bindings` subscriptions (`properties → open(property,contexts) → read(handle,path)`); the manager is found by walking the bindings tree for `Human`.
3. Inbox fields are separate properties (`NewsTitleString`, `NewsBodyString`, `NewsItemHasBeenRead`, `NewsItemIsImportant`, `CanRespond`/`NewsHasResponded`); there is no sender field and no tag beyond "important".
4. Writes are native events 75/138/27/99 plus one allowlisted property write, each preview-token gated, `operationId`-deduped and left `dispatched_unverified`.
5. Reuse names, IDs, sequences, metadata and the guard design; rewrite transport, MCP layer and all IL2CPP plumbing in Rust.
