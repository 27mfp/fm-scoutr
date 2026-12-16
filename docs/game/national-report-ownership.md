# Managed squad reports: ownership gate (#262)

Baseline: `0e6c13f`, including #272, #322 and #337. With the visible managed-nation
navigation, a previously opened club report could be accepted by name before
national routing was checked. On the original code a scripted bridge returned
a club promises row through `game_promises_read`. This was reproduced offline,
not observed in a live save.

The guard runs before the three readers extract report text. A managed
nation requires a complete navigation scan, the national squad primary
without the club squad primary, and exactly one visible report on the
selected path **under that national primary**, with no club ancestors.
An overlay without a proven owner is refused. This can reject real panels
if the hierarchy is detached or the owner is beyond the bridge's 12 reported
ancestors; do not broaden the lookup without evidence of the binding.
Simply browsing a nation profile from a club is not national management.

There is a second ownership check after the text query. In a simulated
transition on `de7d572`, the once-verified national promises path was
recycled for a club report during capture and the old reader returned the
club text. A managed-nation read now rejects a changed context or report
root, text outside that path, and text with club owners. A stable club or
national report still reads normally. No navigation or live coverage is
added by this guard.

## Regression and PT/EN retest

```sh
cargo test --locked -p fm-mcp --lib managed_nation_does_not_inherit_reports
cargo test --locked -p fm-mcp --lib managed_squad_report_readback
cargo build --locked --bins -p fm-cli -p fm-mcp
```

In the [isolated desktop](README.md#isolated-desktop-for-live-tests) at
1920×1080 with a disposable copy, test one reader at a time in PT and EN,
returning to national management between checks:

```sh
target/debug/fm tool game_promises_read --args '{}'
target/debug/fm tool game_squad_dynamics_read --args '{}'
target/debug/fm tool game_medical_read --args '{}'
```

Check a fresh national squad and then the same navigation after visiting
a club. A reader must show the correct national data or refuse, never
report another club's content as the national team's. For normal club
management repeat and compare with its own UI. A refusal alone does not
prove the national feature is available.

If a real visible national report is refused, leave it open and capture
**only** the owner evidence. Use the actual report name from the failing
reader (`SquadPromisesCard`, `SquadAtmosphereCard` or
`MedicalCentreCurrentInjuriesReport`) in the second command:

```sh
target/debug/fm tool game_state --args '{}' | jq '{open_panels}'
target/debug/fm tool game_ui_find --args '{"name":"SquadPromisesCard","limit":8}' |
  jq '{complete, roots:[.matches[]|select(.shown)|{name,path,type,ancestors}]}'
```

Inspect locally before sharing; omit names, report text, IDs and saves.
This gate does not change Nations League stage selection, staff, ads, or
player database routing. It does not mark new live coverage.
