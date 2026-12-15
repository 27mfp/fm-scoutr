# National bindings: local proof for #262, #263 and #285

Baseline: `f8d33c7`, including #272, #288, #319 and #322. The FM 27.2.1
observation in [#285](https://github.com/27mfp/fm-scoutr/issues/285#issuecomment-7745906674)
is **22 rendered name cells, 22 unresolved, zero people**. The cells were
found; this is not evidence that any particular binding carries a person.
A subsequent isolated PT run observed 19/19 unresolved twice. Its visible
`player-name-button-template` was inside `BindingExpect → ShowPerson`,
then `DragObject` and `View`: the existing scope already reaches ShowPerson.
The 8,236 Player Database entries belong to PlayerSearchReport, not to the
national pool. A pool Overview with no table is not proof of an empty pool.

## Offline and setup

Run `dotnet run --project plugin/tests/NationalPeopleTests` (.NET 6).
This exercises the actual reader against doubles. It cannot certify the FM ABI.
For an isolated live run see [the desktop rules](README.md#isolated-desktop-for-live-tests).
With the test game stopped, set `FM_GAME_DIR` to the isolated install and
run `./plugin/build.sh`. Keep the old DLL for rollback and use the new
`plugin/dist/FmAgent.dll` in the isolated BepInEx instance only. Restart
the disposable session with a copy, never in the personal game.

## One bounded read per open view (PT and EN)

For the next observation use only InternationalSquadScreen. Let it settle
and run the command once without a filter. A separate pool retest requires
the National Shortlist view, not Overview or Player Database. Share only the projection, plus build, language and view:

```sh
set -o pipefail
fm tool game_people --args '{}' |
  jq -e 'select(has("national_binding_samples")) |
         {complete,national_name_cells,national_unresolved,
          people:(.people|length),national_binding_samples}'
```

A missing samples field is not a successful retest; check which DLL loaded.
The first three unresolved paths carry a fixed set of tags, not an ordered
trace, name, ID, record payload or exception. Interpret them as follows:

* No `button` or `binding_root`: check the visible **name template** hierarchy
  at that path. `show_person` and `binding_expect` indicate named wrappers;
  suffixes `_button` and `_root` distinguish a real SIButton or BindingRoot
  with properties from a structural wrapper. Do not expand to DragObject.
* `button` without `event`, `missing_source` or `missing_bound_node`: inspect
  whether that control has an event and the source/bound node is hydrated.
* `record`, `other_value`, `null_value` or `no_raw_value` without `typed_person`:
  ask for the binding's **type and owner within this name cell**, not its value.
* `identity_conflict`, `blank_identity`, `budget_exceeded`, `bindings_unavailable`
  or `binding_read_failed`: the cell cannot certify one identity. Do not retry
  with a broader owner or infer it from a label, link number or global task.

Pass only if each rendered player name has a unique typed reference on
its own control, no unrelated task, zero unresolved and a complete scan.
People are deduplicated; a slot index cannot be inferred. No rows from a
hidden screen or an ambiguous transition count. A1 tightens blank identities
and exposes the evidence gap; it does not claim that 22 players now resolve.

## Separate route checks (#262)

For each check, start again in national management in the isolated session.
Use the exact visible competition name in that language, e.g.:

```sh
fm tool game_staff_read --args '{}'
fm tool game_club_vision_read --args '{}'
fm tool game_supporters_read --args '{}'
fm tool game_squad_dynamics_read --args '{}'
fm tool game_promises_read --args '{}'
fm tool game_medical_read --args '{}'
fm tool game_standings_read --args '{"competition":"UEFA Nations League"}'
```

Staff must be the nation's. Vision and supporters should explicitly refuse
club-only data, even after a club visit. For dynamics, promises and medical,
record whether an actual national subtab exists: active panel and owner,
visible tab label and control type, or the explicit refusal. For the Nations
League group stage, record active competition/phase, tab name and visible
table owner/headers; an empty unknown stage is not proof of no table.
Do not infer missing selectors from the club equivalents. No issue is closed
or new coverage claimed by this diagnostic.
