# 007: One response shape for every `fm-mcp` tool

Status: implemented on 2026-11-30 in `crates/fm-mcp/src/reply.rs` and `validate.rs`, except the
bridge extension of section 3.5. The read-back (`not_confirmed`) runs in `game_quick_pick` and
`game_lineup_set` since the lineup pilot (`crates/fm-mcp/src/game/lineup.rs`); the other writes still
report their dispatch.
Decided: the payload goes into `structuredContent` as-is (a non-object under `value`); an unknown
tool is JSON-RPC `-32602`. The text below is the proposal as written.

Original status: proposed. Vocabulary follows `GLOSSARY.md` ("The agent surface"): **tool registry**,
**backend** (**save reader**, **game bridge**, **desktop fallback**), **bridge op**. Companion to the
ADR that makes the C# plugin a thin bridge of primitives: Rust validates, confirms every write by
reading back, and writes errors that state the next step. ADR 0007 (generic `{"id","op",...}`
protocol) is unchanged except for one optional extension (section 3.5).

## 1. How responses are built today

Every tool ends in `tools::call` (`crates/fm-mcp/src/tools/mod.rs:351-396`): each handler returns
`Result<String, String>`, and `result()` (`mod.rs:399-404`) wraps it as one text block plus `isError`.
There is no `structuredContent` and no `outputSchema` anywhere in the crate (grep is empty).

| # | Observation | Where |
|---|---|---|
| 1 | One `{"type":"text"}` block; success text is serialized JSON, error text is free prose. A client parses one and not the other. | `tools/mod.rs:392-404` |
| 2 | Three different success bodies: raw bridge `result` (`text()`), `{"action","result"}` for `screen_*`/`window_list`, bespoke objects for `fm_status` and `game_launch`. | `tools/bridge.rs:8`, `screen.rs:119`, `tools/status.rs:8`, `tools/bridge.rs:33,53` |
| 3 | Next steps exist only sometimes and only as prose: `game_launch` has a `"next"` field, `not_wired` and the bridge "not answering" message embed advice in the sentence. | `tools/bridge.rs:57`, `tools/stubs.rs:7`, `bridge.rs:125-130` |
| 4 | Bridge failures are `String`. `decode` passes the plugin's `error` string through unchanged; transport failures are prose naming the address. Nothing says which backend failed or whether a retry is sensible. | `bridge.rs:50`, `bridge.rs:103-122` |
| 5 | Error channel is inconsistent. Non-object `arguments` is JSON-RPC `-32602` (`lib.rs:153-157`), but an unknown tool is `isError: true` (`tools/mod.rs:390`, test `tests.rs:222`), and a missing required argument (`slot`) is `isError` (`tools/bridge.rs:218`). The spec reserves JSON-RPC errors for protocol faults, and lists an unknown tool as one. |
| 6 | No server-side input validation. `inputSchema` declares `required` and `additionalProperties:false` (`schema.rs:6-16`) but `call_tool` never checks it; handlers coerce silently: `index` -> `unwrap_or(0)` (`tools/bridge.rs:147,156`, `tools/game.rs:33`), click `x`,`y` -> `-1` (`tools/screen.rs:33-34`). A forgotten `index` replies to message 0. |
| 7 | Writes return "the dispatch, not the result": `lineup_set`, `quick_pick`, `fm_save` say "read back to see" in a doc comment, and the caller must do it. `tactics_set` read-back lives in the plugin. | `bridge.rs:266-271`, `bridge.rs:297-300`, `bridge.rs:326-331`, `tools/bridge.rs:200-205` |
| 8 | Soft failures hide in `ok` bodies: `game_launch` with a running game returns success `launched:false`; `lineup_read` signals failure by `verified:false, filled:null`. | `tools/bridge.rs:33`, `bridge.rs:365`, `tools/bridge.rs:268` |
| 9 | Three parallel lists must agree: `TOOLS`, `schema::list()`, and the `match` in `call()`. A test covers the first two only. | `tools/mod.rs:34,352`, test `mod.rs:411` |
| 10 | Tests assert `content[0].text` and `isError` by hand, per tool. | `tests.rs:199-528` |

## 2. Protocol version finding

`PROTOCOL_VERSION = "2025-06-18"` (`lib.rs:13`), `SUPPORTED_VERSIONS` has only that (`lib.rs:17`), and
`initialize` echoes it. That revision is the one that introduced structured tool output, so
**no version bump is needed**. What it says (from the spec; re-check against
modelcontextprotocol.io before implementing, as I did not fetch the pages):

- `Tool.outputSchema` is optional JSON Schema. If given, the server MUST return `structuredContent`
  conforming to it, and clients SHOULD validate.
- `CallToolResult.structuredContent` is a JSON object. For backward compatibility a tool returning
  it SHOULD also return the serialized JSON in a `TextContent` block (our fallback).
- `isError: true` in the result is for tool-execution errors; JSON-RPC `error` is for protocol
  faults (unknown tool, malformed request). The 2025-06-18 text is silent on whether an `isError`
  result must satisfy `outputSchema`; several client SDKs skip validation when `isError` is true, so
  the schema below admits both shapes and does not rely on that.
- `capabilities.tools` stays `{}` (`lib.rs:137`); nothing new to declare. A later revision
  (2025-11-25) moves argument-validation failures into tool errors; our rule below already does.

## 3. Proposed shape

### 3.1 Result envelope

Success and failure both put the same envelope in `structuredContent`; `content` carries a text
fallback; `isError` is `!ok`.

```jsonc
// success
{ "content": [{"type":"text","text":"<compact JSON of structuredContent>"}],
  "structuredContent": { "ok": true, "backend": "game_bridge", "data": { ... },
                          "warnings": [], "truncated": null },
  "isError": false }
// failure
{ "content": [{"type":"text","text":"<compact JSON of structuredContent>"}],
  "structuredContent": { "ok": false, "error": { ... } },
  "isError": true }
```

| Field | Meaning |
|---|---|
| `ok` | Discriminator. `true` iff `isError` is false. |
| `backend` | `save_reader` \| `game_bridge` \| `desktop_fallback` \| `none` (registry-only answers such as `fm_status`). The backend that produced `data`. |
| `data` | The tool's own payload; its schema is the tool's `outputSchema.properties.data`. |
| `warnings` | Strings the caller should read but that did not fail the call (a build the reader opened on a borrowed layout, ADR 0003). |
| `truncated` | `null`, or `{returned, total, limit, next_step}` when a `limit`/size cap cut the list. |

Text fallback: compact JSON of `structuredContent` (so a client that did
`JSON.parse(content[0].text)` before now gets the envelope), capped at 64 KiB; above the cap the
text is a one-line summary plus "full payload in structuredContent" (see risks).

### 3.2 Error object

```jsonc
{ "code": "precondition_failed",
  "message": "fm_load_career needs the main menu; the game is in_game.",
  "next_step": "Call game_state; load only when phase is main_menu.",
  "backend": "game_bridge",
  "retryable": false,
  "details": { "phase": "in_game" } }
```

| Field | Type | Definition |
|---|---|---|
| `code` | enum, section 3.3 | Stable, machine-matchable. Never added to without a doc change. |
| `message` | string | What happened, in one or two sentences, with the values involved. No advice. |
| `next_step` | string, required, non-empty | The single next action, naming a tool or an argument. A test rejects empty. |
| `backend` | as in 3.1 | Which backend the failure came from; `none` for failures before any backend (validation). |
| `retryable` | bool | True iff repeating the identical call can succeed without the caller changing anything (bridge down while the game starts, timeout). False for bad arguments and wrong phase. |
| `details` | object, optional | Free-form facts for programs; never needed to act on `next_step`. |

### 3.3 Closed set of codes

| Code | Use | `retryable` | Replaces today |
|---|---|---|---|
| `invalid_argument` | Failed `inputSchema` or semantic validation (missing `slot`, bad season, club not found by name is `not_found`). | no | `tools/bridge.rs:218`, `game.rs:353,434` |
| `not_found` | A named thing absent: save, club, message index, panel. | no | `squad.rs:80,87,102`, `game.rs:473` |
| `precondition_failed` | Right call, wrong game state: phase, career not loaded, tab not open. | no | plugin refusals of `fm_load_career`/`fm_save` |
| `backend_unavailable` | Bridge not answering, driver missing, no save roots. | yes | `bridge.rs:125`, `screen.rs:39` |
| `backend_error` | The backend answered and said no; its text is in `message`. | no | `bridge.rs:113-117`, `screen.rs:57` |
| `timeout` | Backend accepted but did not answer in time. | yes | read/write timeout in `bridge.rs:55-78` |
| `not_confirmed` | A write was sent but the read-back disagrees or could not read (3.4). | no | none today |
| `not_supported` | Advertised, but this build or backend cannot do it (unwired tool, unfilterable category). | no | `tools/stubs.rs`, `tools/bridge.rs:106` |
| `internal` | Bug in `fm-mcp` (poisoned lock, serialization). | no | none |

### 3.4 When JSON-RPC errors are used

Protocol faults only, produced in `lib.rs`: `-32700` parse, `-32600` invalid request, `-32601` unknown
method, `-32602` for unknown tool name, missing/non-string `params.name`, non-object `arguments`.
Everything that depends on a tool's own input or on a backend becomes an `isError` result with the
error object. Behaviour change: unknown tool moves from `isError` (`tools/mod.rs:390`) to `-32602`,
as the spec does.

### 3.5 Write result with read-back

Every writing tool (`read_only: false`) returns `data` of this form, plus its own fields:

```jsonc
{ "write": {
    "action": "lineup_set",
    "requested": { "slot": 10, "player": "825307168:28,..." },
    "observed":  { "slot": 10, "player": "825307168:28,..." },   // from the read-back op
    "confirmation": "confirmed",   // confirmed | pending | mismatch | unreadable
    "diff": [],                    // [{field, requested, observed}] when mismatch
    "read_back": { "tool": "lineup_read", "attempts": 2, "waited_ms": 400 }
} }
```

| `confirmation` | Meaning | Result |
|---|---|---|
| `confirmed` | Observed equals requested on every requested field. | `ok: true` |
| `pending` | Dispatched, the game completes asynchronously (`fm_save`, `fm_load_career`); the read-back is a poll the caller runs. `next_step` names it. | `ok: true`, `data.next_step` required |
| `mismatch` | Read back, differs. `diff` lists fields. | `ok: false`, code `not_confirmed`, `details.write` = this object |
| `unreadable` | Read channel could not answer (`lineup_read` `verified:false`). Never reported as success. | `ok: false`, code `not_confirmed` |

Rules: the observed value comes from a separate read op, never from the write op's own reply;
`requested` is the validated, normalised input (after Rust resolved names to identities);
read-back retries are bounded in Rust (default 3 x 200 ms, per-tool override), not in the plugin.

Optional ADR 0007 extension: a bridge reply's `error` may be a string (today) **or**
`{"code","message"}`; Rust accepts both and maps unknown codes to `backend_error`. Not required.

## 4. The Rust layer

New module `crates/fm-mcp/src/reply.rs` (envelope, errors, write result, rendering) and a new
registry shape in `tools/mod.rs`. `lib.rs` keeps only protocol faults.

```rust
// reply.rs
#[derive(Clone, Copy, Serialize)] #[serde(rename_all = "snake_case")]
pub enum Backend { SaveReader, GameBridge, DesktopFallback, None }

#[derive(Clone, Copy, Serialize)] #[serde(rename_all = "snake_case")]
pub enum Code { InvalidArgument, NotFound, PreconditionFailed, BackendUnavailable,
                BackendError, Timeout, NotConfirmed, NotSupported, Internal }

#[derive(Serialize)]
pub struct ToolError { pub code: Code, pub message: String, pub next_step: String,
                       pub backend: Backend, pub retryable: bool,
                       #[serde(skip_serializing_if = "Option::is_none")] pub details: Option<Value> }
impl ToolError {
    pub fn new(code: Code, backend: Backend, message: impl Into<String>,
               next_step: impl Into<String>) -> Self;     // retryable defaulted from Code
    pub fn with_details(self, details: Value) -> Self;
}

pub struct Reply { pub backend: Backend, pub data: Value,
                   pub warnings: Vec<String>, pub truncated: Option<Truncated> }
impl Reply { pub fn new(backend: Backend, data: impl Serialize) -> Self; }

pub type ToolResult = Result<Reply, ToolError>;

pub enum Confirmation { Confirmed, Pending, Mismatch, Unreadable }
pub struct Write { pub action: &'static str, pub requested: Value, pub observed: Option<Value>,
                   pub confirmation: Confirmation, pub diff: Vec<FieldDiff> }
/// Run `write`, then `read_back`, compare on the requested fields only.
pub fn confirm(action: &'static str, requested: Value, retry: Retry,
               write: impl FnOnce() -> Result<Value, BridgeError>,
               read_back: impl FnMut() -> Result<Value, BridgeError>) -> Result<Write, ToolError>;

/// The one place a ToolResult becomes an MCP `CallToolResult`.
pub fn render(result: ToolResult) -> Value;
pub fn envelope_schema(data: Value) -> Value;   // oneOf[success(data), failure]

// validate.rs: arguments checked against the tool's inputSchema before the handler runs
pub fn check(schema: &Value, arguments: &Value) -> Result<(), ToolError>; // -> invalid_argument

// bridge.rs: Result<Value, String> becomes a typed failure, mapped in one place
pub enum BridgeError { Unreachable { addr: String, cause: String }, Timeout { addr: String },
                       Malformed { addr: String, line: String }, Rejected { message: String } }
impl From<BridgeError> for ToolError { fn from(e: BridgeError) -> ToolError; }
```

`From<BridgeError>`: `Unreachable` -> `backend_unavailable`, retryable, next_step "start the game
(`game_launch`) or set `FM_BRIDGE_ADDR`"; `Timeout` -> `timeout`; `Rejected` -> `backend_error`
(plugin text kept in `message`; `next_step` from a per-op table, default "call `game_state`").
Handlers use `?` and no longer build strings.

Registry: one entry per tool replaces the three parallel lists.

```rust
pub struct Tool { pub name: &'static str, pub title: &'static str, pub read_only: bool,
                  pub destructive: bool, pub wired: bool,
                  pub backend: Backend,
                  pub output: fn() -> Value,                 // schema of `data`
                  pub run: fn(&Value) -> ToolResult }        // not_wired(...) for stubs
pub fn call(name: &str, args: &Value) -> Result<Value, RpcError> {
    let tool = find(name).ok_or_else(|| RpcError::invalid_params(format!("unknown tool {name:?}")))?;
    Ok(render(check(&schema_of(tool), args).and_then(|()| (tool.run)(args))))
}
```

`describe()` (`tools/mod.rs:330`) adds `"outputSchema": envelope_schema((tool.output)())`.

Output schemas: handwritten in `tools/schema.rs` beside the inputs (no new dependency), or derived
from `Serialize` structs via `schemars` (open question 3). Start handwritten and loose
(`"additionalProperties": true` on bridge-passthrough bodies such as `game_ui_dump`), tighten as
each handler gets a typed struct.

### 4.1 Migration of handlers

Mechanical and incremental, because the signature change is the only breaking step:

1. Add `reply.rs`; make `call()` accept both `Result<String,String>` (via an adapter
   `legacy(fn) -> fn(&Value)->ToolResult` that parses the JSON string to `data`, maps `Err(s)` to
   `backend_error`/`internal` with a generic `next_step`) and the new `ToolResult`. All 36 tools
   then emit the envelope on day one, with weak error codes.
2. Replace the adapter per handler, one domain file per PR, in the order of section 5.
3. When no `legacy` entries remain, delete the adapter and the `String` error paths.

### 4.2 Tests (`tests.rs`)

Add `jsonschema` as a dev-dependency and one table-driven test file section:

```rust
fn assert_conforms(name: &str, response: &Value) {
    let tool = describe().into_iter().find(|t| t["name"] == name).unwrap();
    let schema = jsonschema::validator_for(&tool["outputSchema"]).unwrap();
    let result = &response["result"];
    assert!(schema.is_valid(&result["structuredContent"]), "{name}: {result}");
    assert_eq!(result["isError"], json!(!result["structuredContent"]["ok"].as_bool().unwrap()));
    let text: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text, result["structuredContent"]);        // fallback equals structured (under cap)
}
```

- `every_tool_advertises_an_output_schema`: all `TOOLS` have `outputSchema` with `oneOf` of ok/failure.
- `every_tool_result_conforms`: for each tool, call with a `TestServer` canned reply (success) and
  with the bridge closed (failure); `assert_conforms`. Stubs and unknown-arg cases ride the same loop.
- `every_error_states_a_next_step`: `error.next_step` non-empty, `code` in the closed set,
  `retryable` true only for `backend_unavailable` and `timeout`.
- `every_write_tool_reports_confirmation`: each `read_only:false` wired tool's success `data.write`
  has `requested`, `observed`, `confirmation`; a `TestServer` whose read-back differs yields
  `not_confirmed` with a non-empty `diff`.
- `invalid_arguments_never_reach_the_backend`: `TestServer` records zero requests when `slot` is missing.
- `protocol_faults_are_jsonrpc`: unknown tool is `error.code == -32602`; all else has `result`.
- Existing `content[0].text` assertions are rewritten to `structuredContent.data` / `.error`.

## 5. Migration order and risks

Order (each step shippable alone):

1. `reply.rs`, `validate.rs`, registry `run`/`output`, the `legacy` adapter, `outputSchema`
   loose for all tools, schema-conformance tests (4.2). Unknown tool to `-32602`.
2. `BridgeError` in `bridge.rs`; error mapping and per-op `next_step` table. Covers every bridge tool.
3. Writes with read-back, riskiest first: `lineup_set` (read via `lineup_read`), `tactics_set`
   (moves the plugin's read-back to Rust), `quick_pick`, `inbox_respond`, then the async pair
   `fm_save`, `fm_load_career`, `fm_continue`, `game_launch`.
4. Save-reader tools (`squad_*`, `transfers_search`, `tactics_get`, `next_match`, `finances_get`,
   `saves_list`) get typed `data` structs and tight schemas; `truncated` replaces ad-hoc `returned`/`total`.
5. `screen_*` and `window_list`: drop the `{"action","result"}` wrapper (the action is `data.write.action`
   or implicit), `backend: desktop_fallback`.
6. Tighten schemas on bridge passthrough tools once the plugin's reply shapes are pinned.

Risks:

| Risk | Mitigation |
|---|---|
| Clients that read `content[0].text` today: on success it stays JSON but gains the envelope (`data` nesting); on error it changes from prose to JSON. | The text fallback is the same JSON as `structuredContent`; document the break in `docs/architecture.md`; no known client outside this repo's tests and `docs/game/` scripts (grep them). |
| Size: `structuredContent` plus identical text doubles the bytes for clients that forward both to the model (`game_ui_dump`, `squad_list` up to 200 rows). | 64 KiB text cap with summary above it; `truncated`; `limit` already clamped in `tools/squad.rs:19`. |
| Read-back adds latency and a second bridge call per write; the game applies some writes after the call returns. | Bounded retry policy in `Retry`; `pending` is a legitimate outcome, not a failure. |
| `mismatch` as `isError` may make a client retry a write. | `retryable:false`, `next_step` says to read first. Writes are not idempotent-hinted (`mod.rs:343`). |
| Strict validation rejects calls that worked via silent defaults (`index` 0). | Intended; list the newly required arguments in the PR; `inputSchema` `required` is updated first. |
| Hand-written `outputSchema` drifts from handlers. | The conformance test is the guard; it runs every tool. |
| Wrong error semantics in `outputSchema` for clients that skip validation on `isError`. | Schema is `oneOf` both shapes, so validation passes either way. |

## 6. Open questions for the user

1. Success envelope (`{ok, backend, data, ...}`) or tool-specific payload directly in
   `structuredContent`? The plan picks the envelope so Rust can apply one schema, at the cost of a
   `data` nesting break for every consumer.
2. Text fallback: full JSON up to 64 KiB (plan), or always a short human summary with data only in
   `structuredContent`? The second halves tokens but breaks text-only clients.
3. Output schemas handwritten in `schema.rs`, or derived with `schemars` from typed structs
   (new dependency, typed handlers, more migration work)?
4. Is `not_confirmed` an error (plan: `isError: true`) or a success with `confirmation: mismatch`?
5. Which clients consume this server today besides Claude Code and the scripts under `docs/game/`?
6. Unknown tool as `-32602` (spec) is a visible change; accept?
7. May the plugin's `error` become `{code, message}` (ADR 0007 amendment), or stay a string until the
   thin-bridge ADR lands?
8. Should `fm_status` and the stubs report `backend: none`, or the backend they would have used?
