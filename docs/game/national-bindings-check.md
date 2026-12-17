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

In each language, let each view settle and run the command once unfiltered:
the squad (`InternationalSquadScreen`), the rendered pool table
(`NationalPoolScreen`, not Overview or Player Database), then the
`NationalShortlistTool` overlay in `ReportBody`. Note the visible name count
and active view before and after. Share only this projection, build, language
and view, **not** identities, payloads, save paths or player names:

```sh
set -o pipefail
fm tool game_people --args '{}' |
  jq -e 'select(has("national_binding_samples")) |
         {complete,national_name_cells,national_unresolved,
          people:(.people|length),
          distinct:([.people[].person]|unique|length),
          owners:([.people[].bound_at[] |
             if startswith("InternationalSquadScreen.FirstTeamOverview.") then "squad"
             elif startswith("NationalPoolScreen.VisualElement-NationalTeam.") then "pool"
             elif startswith("NationalPoolScreen.NationalShortlistTool.") then "shortlist"
             else "other" end]|unique),
          national_embedded_diagnostics,national_binding_samples}'
```

A missing samples field is not a successful retest; check which DLL loaded.
The national-only `national_embedded_diagnostics` counts visible name labels
with each fixed tag, at most once per label per tag. Tags can overlap, so the
counts need not add up to the number of labels. It contains no slot values,
type-name strings from the game, names, IDs or keys from records. An empty
object means no eligible label reached the probe, not that the list is empty.
The first three unresolved paths carry a fixed set of tags, not an ordered
trace, name, ID, record payload or exception. Interpret them as follows:

* `embedded_context`: the visible name link was reached. Only a direct typed
  person on that label is accepted from the context, never a sibling portrait,
  nested record, rendered name or numeric link index. `embedded_link_count` or
  `embedded_person_unavailable` means the context could not be trusted.
* `embedded_empty`: the method returned no slots at all.
  `embedded_other_value`: at least one slot lacked the exact declared
  person type. `embedded_no_type`, `embedded_declared_record` and
  `embedded_declared_object` describe that slot's declaration only, not its
  payload. This path does not open records or unbox opaque slots.
* On FM 27.2.1, the getter returned empty in the squad, national pool, and
  shortlist. Only after a clean empty getter, a single rendered
  `<link="0">` can use the one record in the same label's `EmbeddedData`.
  `embedded_data_person` means one exact typed direct reference passed
  the link and record checks. Opaque keys are not read as identities,
  nested or duplicate person slots are refused, and no record keys or values
  are exposed by the telemetry. A counterpart from a wrapper that conflicts,
  or an identity repeated on another rendered label, still rejects the row.
  `embedded_data_*` refusal tags distinguish the failed shape or ownership
  check; they do not prove a player or list is absent.
* `embedded_declared_person`: a slot declared the exact person type;
  `embedded_person`: it yielded a typed reference, not necessarily a
  resolved identity. `embedded_read_failed` and `embedded_budget_exceeded`
  indicate a failed or bounded probe, not an empty context.
* No `button`, `binding_root` or `embedded_context`: check the visible **name template** hierarchy
  at that path. `show_person` and `binding_expect` indicate named wrappers;
  suffixes `_button` and `_root` distinguish a real SIButton or BindingRoot
  with properties from a structural wrapper. Do not expand to DragObject.
* `button` without `event`, `missing_source` or `missing_bound_node`: inspect
  whether that control has an event and the source/bound node is hydrated.
* `record`, `other_value`, `null_value` or `no_raw_value` without `typed_person`:
  ask for the binding's **type and owner within this name cell**, not its value.
* `duplicate_person` or `duplicate_label`: the same identity appears on
  distinct rendered names, or one template holds more than one candidate label.
* `identity_conflict`, `blank_identity`, `budget_exceeded`, `bindings_unavailable`
  or `binding_read_failed`: the cell cannot certify one identity. Do not retry
  with a broader owner or infer it from a label, link number or global task.

Pass only if each rendered player name has a unique typed reference on
its own control, no unrelated task, zero unresolved and a complete scan.
Compare `people`, `distinct` and `national_name_cells` with that view's own
visible count. On the overlay only `["shortlist"]`
is expected, never the underlying pool. Counts alone do not verify identity:
compare independently bound references locally, without following the same
name link or deriving IDs from labels. Report only match/mismatch/unavailable.
A missing comparison is not a pass. No selection index is inferred.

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
