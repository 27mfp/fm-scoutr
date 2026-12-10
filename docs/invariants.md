# Invariants at the save, game and plugin boundaries

These are the critical contracts checked against `5aa6bbb`, not a proof of every program path
or of Football Manager. **Structural** means the conclusion follows from the named code and
preconditions. **Fixture** means an executable example can refute the claim but cannot establish it
for every save, skin or language. **External** marks facts this process cannot prove.

## Save reader and fixed-width writer

| Contract | Argument and limit |
| --- | --- |
| **F1 · Structural:** a club framing tie is never broken by iteration order. | In [`choose_club_table`](../crates/fm-core/src/tables/clubs.rs), let E be the complete walks whose range encloses every scanned anchor. If E is a singleton, return it. If there are multiple walks, retain only those with a nonempty anchor set and full agreement on row boundary, previous footer and successor UID for **every** anchor. Return only if exactly one survives; otherwise error. Permuting walks changes neither predicate nor cardinality. A unique enclosing walk is **not** required to meet the stricter tie-breaker; uniqueness among discovered walks is not proof that the layout is registered or that all real rows were discovered. |
| **F2 · Structural:** the supported fixed-width update leaves the length and bytes outside its slot unchanged. | For a resolved nonnegative offset `p` and representable end `p+w`, [`write_le`](../crates/fm-core/src/edit/patch.rs) takes a mutable subslice of precisely `w` bytes, snapshots it and copies the same number back. The primitive neither inserts nor deletes bytes. Width comes from the chosen field, not user-provided arbitrary bytes in the edit API. By induction the untouched complement after several edits is the complement of the **union** of slots. This does not prove a borrowed layout located the intended player; [ADR 0003](adr/0003-open-unregistered-builds-on-a-borrowed-layout.md) and the separate write gate apply. |
| **F3 · Structural:** the verification manifest is a set of valid permissions, not proof that every permitted byte changed. | [`verify`](../crates/fm-core/src/edit/rewrite.rs) checks ordered entry identities; for a named section of actual decompressed size N it now requires `0 ≤ start ≤ end ≤ N` for every interval and equal input/output lengths. For each differing byte `i`, `first_outside` requires `start ≤ i < end` for at least one interval. Unnamed entries allow none and lengths must match. Overlap, empty lists and in-bounds empty intervals (including N..N) have ordinary set semantics. Comparison is of decompressed entries, **not** equality of the complete compressed files. |
| **F4 · Structural:** rejected checked candidates are not published as successful saves. | [`apply_with_progress`](../crates/fm-core/src/edit/patch/apply.rs) runs range verification and rereads the changed fields from the candidate through the reader. [`Rewrite::run_checked`](../crates/fm-core/src/edit/rewrite.rs) reopens a unique staging file and runs the check before persist/persist_noclobber. Plain `rewrite` only checks the new container opens. A journal is written **after** output publication: the result and a separate journal are not one transaction. Nor is the reader independent evidence that FM accepts a new format. |

**Counterexample fixed (F3).** With two identical synthetic sections of size N, the old verifier
returned success for a manifest permitting N..N+1: no byte difference ever queried the invalid
interval. The fix validates the manifest itself even on identical inputs. The
[`verification_requires_ranges_inside_the_decompressed_source` regression](../crates/fm-core/src/edit/rewrite/tests.rs)
also checks a reversed interval, an empty interval beyond EOF, and valid overlapping/empty
boundary cases. The fixture constructs its own tiny container; it needs no career file.

## Tool dispatcher, fog of war and observable UI

| Contract | Argument and limit |
| --- | --- |
| **M1 · Structural:** registered execution runs only after the common input, fog and write gates. | [`tools::execute_for`](../crates/fm-mcp/src/tools/mod.rs) looks up a registered tool and schema, then chains validation → fog (session for legacy, request for modern) → write guard. An error short-circuits the chain; a synthetic dry run returns its preview instead of calling the backend. [`Policy`](../crates/fm-mcp/src/lib.rs) additionally filters tools for a pinned host. Scope: these entry points and correct registry metadata, not arbitrary internal function calls. |
| **M2 · Structural, conditional:** missing/false `apply` is not a request to commit a write. | [`enforce_and_prepare`](../crates/fm-mcp/src/write_guard.rs) either returns a synthetic preview or passes the native preview flag. Dual tools invoked in read mode run as reads. Native previews may open panels or stage values; they are **not** promises of zero UI navigation. For non-exempt applying GameBridge writes, only explicit `is_live_match: false` in the observed state allows the guard to continue. This is a point-in-time check, not a lock on the game; native preview behavior still depends on the handler. Optional batch `expect` compares a count, not the identity of every item. |
| **M3 · Structural at the gate; conditional at the data source:** visibility has both a policy and a reader. | [`fog::enforce_mode`](../crates/fm-mcp/src/fog.rs) denies registered full-truth tools in On/Unset and gates explicit club selection for its managed-club set. A host pinning fog on also hides raw-row tools. Classification must be reviewed when adding a tool. A live read needs an independent source argument: e.g. [`staff`](../crates/fm-mcp/src/game/staff.rs) scopes shown controls to the active panel/table, reads names and visible cells from rows and reports `scope: rendered_rows`. That is neither a count of the whole database nor a claim about all other live tools. |
| **M4 · Structural from observations:** a sent click is not a verified state transition. | [`preferences`](../crates/fm-mcp/src/game/preferences.rs) separates a no-op (current value already matches) from a changed write. For the latter, it observes the staged value, sends one confirmation, observes closure, reopens, reads the fresh field and compares normalized values. Retry after confirmation repeats navigation, not the write. Missing bindings, conflicting state or timeout are not evidence of success. Likewise, the staff department reader requires the corresponding shown content pane, not just an acknowledged tab press. These observations assume the bridge/skin reports the correct identity; they do not prove the setting survives a future game restart. |

**Fixture evidence:** the guard tests cover true, false and unknown live-match states, count
disagreement and native versus synthetic previews. The staff test
`acknowledged_press_without_a_shown_matching_content_pane_is_not_a_staff_read` and the preferences
test `apply_reopens_preferences_to_read_back_and_refuses_a_reverted_value` distinguish observed
state from submitted input. The [live PT/EN acceptance procedure](game/README.md) is separate:
no live game or personal save was used for this audit.

## Inbox channel ownership and frame scheduling

The structural arguments below assume the serialized game-thread execution from
[ADR 0008](adr/0008-run-in-game-calls-on-the-game-thread.md) and callbacks consistent with the
game binding API; they do not bound a native method that stops returning.

| Contract | Argument and limit |
| --- | --- |
| **I1 · Structural:** each job owns at most 12 registered channels. | [`OpenChannel`](../plugin/Inbox/Inbox.Channels.cs) checks the count before creating a root; a successful open adds one channel, failed bind rolls back registration/ownership, and close removes it. Start from zero and apply induction under serialized opens. On stale takeover, old channels go into the successor's sweep, drained **before** new work. This counts managed ownership, not every native allocation or retired callback snapshot. |
| **I2 · Structural:** ordinary replies follow managed cleanup; native release is best effort. | [`ContinueCleanup`](../plugin/Inbox/Inbox.Results.cs) drains both Sweep and Owned and returns early if either is nonempty. Only then does it clear the current job and complete the task. `CloseChannel` removes managed references, attempts Unbind/Remove and handles native teardown failure. On a stale takeover (age ≥15 s), [`BeginJob`](../plugin/Inbox/Inbox.cs) fails the **old** task immediately and hands remaining channels to the successor; the ordinary completion ordering does not apply to that abandoned task. |
| **I3 · Conditional:** the scheduler limits new work per slice, not its worst-case runtime. | `Tick` returns immediately with no job. Normal work starts with eight action units and checks the four-millisecond cutoff between steps; cleanup has its own budget. A unit is not a native instruction, and a call already in progress cannot be preempted by either cutoff. A watchdog therefore cannot guarantee a four-millisecond frame or a ten-second response. |
| **I4 · Structural:** collection expires on the first eligible tick strictly after its wall deadline; not after a number of frames. | Cleanup dispatch precedes the watchdog. Build finishes without being aborted. For other steps the [predicate](../plugin/Inbox/InboxWatchdog.cs) is `now > deadline`; `Frames` is diagnostic. The list can finish as partial; response handling distinguishes a not-yet-dispatched failure from an already-dispatched but unverified response. Continued scheduling and native returns are external liveness assumptions. |

**Documentation counterexample (I4).** At 800 frames/s, 600 frames take 750 ms. They do
**not** expire a ten-second job. [The synthetic watchdog tests](../plugin/tests/StructuredTextTests/Program.cs)
exercise those exact ticks, equality vs strictly after the deadline, and the Build exception
through the same helper as production. The old 600-frame wording was wrong; the clock-first
policy remains unchanged.

## How to verify

- Rust: `cargo fmt --all -- --check`, `cargo test --locked --workspace`, and
  `cargo clippy --locked --workspace --all-targets`; the tests use synthetic fixtures by default.
- Pure C# watchdog/geometry/text checks (no game DLLs):
  `dotnet run --project plugin/tests/StructuredTextTests/StructuredTextTests.csproj`
  with a compatible .NET SDK/runtime.
- **Not proved here:** all future save formats, all languages/skins, native teardown success,
  a uniform frame-latency bound, or durable game acceptance from one successful UI readback.
  For runtime evidence record build, language, observed state and independent readback per
  [verification](verification.md); keep the write guard, partial and unverified outcomes visible.
