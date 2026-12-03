# 008: Read and set tactical roles

Status: done, 2026-12-02 (#35; verified live on tactics 1, 2 and 3). Branch `mcp/tactic-roles`. Vocabulary: **tactical role**, **phase**
and **selection slot** (`GLOSSARY.md`).

## Goal

Read the **tactical role** each **selection slot** plays in both **phases**, and set one. This
works from the team selection screen and does not depend on how far the career has progressed. It
is the largest gap in the tactics tools: `game_tactics_set` covers formation, mentality,
pressing, passing and tempo, but no tool reads or writes a player's role.

Out of this plan: player instructions (the same card's "Instruções de Jogador" button), team and
opposition instructions. They come next and reuse the card handling built here.

## What the live test showed

The test ran on the isolated test game (Houston career, November 2026) on 2026-12-02. It only
pressed the game's own controls, through `game_ui_find` and `game_ui_press`, never a pointer.
Every change was put back. Tactic 1 was read back equal to its start after each run, and tactic
1 was left active. The scripts and their JSON output are in `/tmp/fmprobe/roles/`, which is
outside the repository.

### Where a role lives

- `game_lineup_read` and `game_people` report, per slot, `IPRole` (with the ball) and `OOPRole`
  (without it). `game_people` also reports `PositionRole`, which has always equalled `IPRole` so
  far.
- Each value is a single bit of one of the game's two flags enums, `FM.UI.InPossessionRole` (50
  roles, plus `NoRole` and 6 duty bits) and `FM.UI.OutOfPossessionRole` (39 roles, plus
  `OPNoRole` and 6 duty bits).
- The constants were read from the interop assembly `BepInEx/interop/FM.UI.dll` with
  `System.Reflection.Metadata`. REA's IL2CPP metadata lists the names but not the values, and
  REA's managed inspector refuses the 10 MB assembly.
- A role is decoded without opening any screen beyond the team selection.

### How a role is changed

- **Opening the card:** the team selection table has a "Função CPB" and a "Função SPB" column.
  Each cell is an `SIButton` under `parent-anchor > buttons-hybrid-split-button`. Pressing one
  opens the role edit card (`PlayerInstructionRoleEditCard`) for that slot and phase.
- **Choosing a role:** the card lists the roles the slot's position allows as `SIRadioButton`s,
  each with its label under `title-and-suitability`. The current role's radio has the value
  `true`. Pressing another radio changes the role at once: `IPRole` or `OOPRole` changes on that
  slot and on no other.
- **No game event:** the change does not go through `GameInteropSubsystem.SendEvent`, so
  `game_event_log` records nothing. Confirmation has to be a read-back.
- **Closing:** the card closes through the `SIButton` below `close-button` (`submit_event`).
  `game_state` then no longer lists the card.

### What the sweep covered

- **Tactic 1 (4-3-3), complete:** 22 cells (11 slots × 2 phases) and 89 options. Every option
  changed exactly the one slot. Every cell was restored and closed, and the tactic ended equal to
  its start.
- **Tactic 2 (4-2-3-1), options only:** all 22 cells were opened and every option pressed. The
  run listed the options for DM pairs, the AMC and the wide AMs:
  - with the ball: "Médio Área-A-Área", "Construtor De Jogo Área-A-Área", "Criador Livre",
    "Segundo Avançado";
  - without it: "Médio Ala…", "Médio Defensivo Trabalhador / De Cobertura Lateral", "Avançado De
    Desmarcação".
- **Tactic 3 (5-2-3), options only:** cells 0 to 19 were covered. They showed the wide
  centre-backs ("Central Aberto", "Central Aberto De Antecipação / De Cobertura", "Central De
  Projecção Ofensiva") and the wing-backs ("Ala Projetado", "Ala Trabalhador", "Ala De
  Contenção").
- **Why tactics 2 and 3 have no read-back:** `game_lineup_read` returns no pitch slots while
  either of them is active (the `tactic-positions2` source answers nothing). `game_people` still
  reports every slot's roles, so the tool reads through it.
- **Why tactic 3 stopped early:** the system ran short of memory and stopped the run. It stopped
  after cell 19 had been put back. The card was then closed by hand and tactic 1 chosen again.

### The scope

The card's "Aplicar a" row has two buttons: "Posição", the default, and "Personalizado".

- **"Posição":** "Todos os jogadores nesta posição (D (D)) irão usar esta função."
- **"Personalizado":** "Apenas Duane Holmes irá usar esta função nesta posição." With it
  selected, "Ala" changed only Holmes' `IPRole`. The choice survived closing the card, and the card
  reopened on "Personalizado".
- **Back to "Posição":** pressing it drops the personalised role and brings back the position's
  role.
- **Reading the scope:** no field in `game_people` or `game_lineup_read` tells a personalised role
  from a position role. Only the card's scope sentence does.

### Labels to enum names, as verified on tactic 1

| Phase | Label | Enum | Value |
|---|---|---|---|
| CPB | Guarda-Redes / De Construção / Pragmático | `Goalkeeper` / `BallPlayingGoalkeeper` / `NoNonsenseGoalkeeper` | 1 / 4096 / 2^53 |
| CPB | Defesa Lateral, Ala, Ala Invertido, Lateral Invertido, Ala De Construção | `FullBack`, `WingBack`, `InsideWingBack`, `InsideFullBack`, `PlaymakingWingBack` | 4, 8, 2^44, 2^52, 2^55 |
| CPB | Defesa Central, Central Projetado, De Construção, Pragmático | `CentreBack`, `AdvancedCentreBack`, `BallPlayingCentreBack`, `NoNonsenseCentreBack` | 2, 16384, 2^24, 2^29 |
| CPB | Médio Defensivo, Construtor De Jogo Recuado, Pivô | `DefensiveMidfielder`, `DeepLyingPlaymaker`, `HalfBack` | 16, 32768, 2^35 |
| CPB | Médio Centro, Médio Ofensivo, Construtor De Jogo Avançado, Médio Centro Aberto, Médio Entrelinhas, Médio De Construção | `CentralMidfielder`, `AttackingMidfielder`, `AdvancedPlaymaker`, `WideCentralMidfielder`, `ChannelMidfielder`, `MidfieldPlaymaker` | 32, 512, 2^17, 2^48, 2^56, 2^57 |
| CPB | Extremo, Avançado Interior, Construtor De Jogo Aberto, Avançado Aberto, Extremo De Apoio Interior | `Winger`, `InsideForward`, `PlaymakingWinger`, `WideForward`, `InsideWinger` | 128, 2^27, 2^43, 2^45, 2^49 |
| CPB | Avançado Recuado, Avançado, De Referência, De Área, Ataca-Espaços, Falso Nove | `DeepLyingForward`, `CentreForward`, `TargetForward`, `Poacher`, `ChannelForward`, `FalseNine` | 1024, 2048, 2^18, 2^19, 2^31, 2^40 |
| SPB | Guarda-Redes, Líbero, Fixo | `OPGoalkeeper`, `OPSweeperKeeper`, `OPLineKeeper` | 1, 2, 4 |
| SPB | Defesa Lateral, Lateral Trabalhador, De Contenção | `OPFullBack`, `OPPressingFullBack`, `OPHoldingFullBack` | 512, 1024, 2048 |
| SPB | Defesa Central, Central De Antecipação, De Cobertura | `OPCentreBack`, `OPStoppingCentreBack`, `OPCoveringCentreBack` | 8, 16, 32 |
| SPB | Médio Defensivo, Recuado, De Proteção | `OPDefensiveMidfielder`, `OPDroppingDefensiveMidfielder`, `OPScreeningDefensiveMidfielder` | 32768, 65536, 2^18 |
| SPB | Médio Centro, Trabalhador, De Proteção, De Cobertura Lateral | `OPCentralMidfielder`, `OPPressingCentralMidfielder`, `OPScreeningCentralMidfielder`, `OPWideCoverCentralMidfielder` | 2^20, 2^27, 2^28, 2^29 |
| SPB | Extremo, Esforçado, Invertido De Transição, De Transição | `OPWinger`, `OPTrackingWinger`, `OPInsideOutletWinger`, `OPWideOutletWinger` | 2^38, 2^39, 2^40, 2^41 |
| SPB | Avançado, Esforçado, De Ligação | `OPCentreForward`, `OPTrackingCentreForward`, `OPCentralOutletCentreForward` | 2^42, 2^43, 2^44 |

The sweeps of tactics 2 and 3 through the finished tool paired the labels the tactic 1 sweep had
not shown:

| Phase | Label | Enum |
|---|---|---|
| CPB | Médio Área-A-Área, Construtor De Jogo Área-A-Área | `BoxToBoxMidfielder`, `BoxToBoxPlaymaker` |
| CPB | Criador Livre, Segundo Avançado | `FreeRole`, `SecondStriker` |
| SPB | Médio Defensivo Trabalhador, Médio Defensivo De Cobertura Lateral | `OPPressingDefensiveMidfielder`, `OPWideCoverDefensiveMidfielder` |
| SPB | Médio Ala, Médio Ala Esforçado, Médio Ala De Transição | `OPWideMidfielder`, `OPTrackingWideMidfielder`, `OPWideOutletWideMidfielder` |
| SPB | Avançado De Desmarcação | `OPSplittingOutletCentreForward` |
| CPB | Central Aberto, Central De Projecção Ofensiva, Ala Projetado | `WideCentreBack`, `OverlappingCentreBack`, `AdvancedWingBack` |
| SPB | Central Aberto, Central Aberto De Antecipação, Central Aberto De Cobertura | `OPWideCentreBack`, `OPStoppingWideCentreBack`, `OPCoveringWideCentreBack` |
| SPB | Ala, Ala Trabalhador, Ala De Contenção | `OPWingBack`, `OPPressingWingBack`, `OPHoldingWingBack` |

The final sweep (`/tmp/fmprobe/roles/tool_sweep.py`) ran every option of every cell of tactics 2
and 3 through `game_role_set` and put each cell back: 44 cells, no other slot changed, both
tactics read back equal to their start. Its first run on tactic 2 restored four cells by enum name
while those labels were still unmapped; the tool refused them, as designed, and they were put back
by label.

The labels are the game's Portuguese text. The enum names do not depend on the language.

## Design

The code composes the existing `ui_*` primitives in Rust (ADR 0011). The plugin does not change.
The work lives in one new module, `crates/fm-mcp/src/game/roles.rs`, and two new tools.

### The enum table

`roles.rs` holds both enums as `(name, value)` constant arrays, copied from `FM.UI.dll`, and a
`decode(phase, value)` that returns the role's enum name.

- A value that is not a single known role bit decodes to `null` and keeps its raw value in the
  reply. That covers zero, a duty bit, or a future build's new role.
- One unit test pins a few values from the table above.
- `docs/game/README.md` says where the constants came from, so the table can be regenerated for
  a new build.

### `game_roles_read`

- **Arguments:** none.
- **Requires:** the team selection screen (`FullScreenTeamSelection`). It refuses with the same
  next step as `game_lineup_read`.
- **Reads:** `squad_read` (what `game_people` uses), which works whichever tactic is active.
- **Returns, per pitch slot 0 to 10:** the selection index, the player (name and identity),
  `in_possession {role, value}` and `out_of_possession {role, value}`.
- It does not open the card, so it costs one bridge read. The scope is not reported here;
  `game_role_set` returns it.

### `game_role_set`

- **Arguments:**
  - `slot`: 0 to 10.
  - `phase`: `in_possession` or `out_of_possession`.
  - `role`: the label as the card shows it, matched ignoring case and accents, or the enum name
    (`InsideFullBack`).
  - `scope`: `position` (default) or `player`.

The steps:

1. **Validate** the arguments before touching the game.
2. **Find the row:** locate the table from the "Função CPB" header and search under it.
   `ui_find` without `under` never reaches the table rows. Match the row to `slot` by the player
   `squad_read` puts in that slot, not by the row's order.
3. **Open the card:** press the cell for the phase. Wait for `PlayerInstructionRoleEditCard` to
   show in `game_state`.
4. **Check the phase:** the card's header must read "Função com posse de bola" or "Função sem
   posse de bola". Compare it exactly: a role's description can contain the same words.
5. **Set the scope:** read the scope sentence and press "Posição" or "Personalizado" if the
   current one differs. Changing the scope can change the role by itself, so read it again.
6. **Choose the role:**
   - If the role is not among the radios, close the card and refuse with `invalid_choice`,
     listing the card's labels. Nothing has changed.
   - If it is already selected, close and report `changed: false`.
   - Otherwise press its radio.
7. **Read back** through `squad_read`, `READ_BACK_TRIES` times. The slot's value for the phase
   must decode to the role asked for, and every other slot must be as before.
8. **Close the card** on every path, including errors, and confirm it has gone.
9. **Reply:**
   - `slot`, `phase`, `scope`, `before {role, value}`, `after {role, value}`, `changed`, and
     the card's options as `{label, role}`;
   - `not_confirmed` when the read-back disagrees;
   - when another slot changed too, report it under `also_changed` rather than hide it.

Matching by enum name needs the card's label to map to an enum name. The tool gets that map from
the card itself: press each candidate, read it back, put the original back. That costs one press
per option, so the cheaper path is this:

- **Match the label first.** It works for every language.
- **Accept an enum name only by checking the radios' labels against the table above.** That
  table only knows Portuguese. In any other language the tool refuses the name and lists the
  labels instead. See the decision below.

### Tests (ScriptedServer, as in `lineup.rs`)

- `decode` for a known bit in each enum, for zero, for a duty bit, and for an unknown bit.
- Argument validation: a bad slot, phase or scope is refused before any bridge request.
- An unknown role: the card is opened, nothing is pressed, the card is closed, and the error
  lists the labels.
- A role that is already set gives `changed: false` and presses no radio.
- A set confirmed by the read-back returns `before` and `after`.
- A read-back that never shows the change returns `not_confirmed`, and the card is still closed.
- A `player` scope presses "Personalizado" first; a `position` scope over a personalised role
  presses "Posição".
- Another slot changing is reported in `also_changed`.

### Live check (isolated session, `tools/live/mcp-call.sh`)

1. `game_roles_read` on tactics 1, 2 and 3 matches `game_people` and the table cells' text.
2. On tactic 1, `game_role_set` sets a role on every pitch slot in both phases, then sets the
   original back. `game_roles_read` at the end equals the start.
3. Personalise Holmes as "Ala", then reset him with `scope: position`.
4. Asking for a role a slot does not offer (for example "Falso Nove" on the goalkeeper) is
   refused and changes nothing.
5. Run the sweep one tactic at a time, so a memory stop never leaves a card open. A full pass is
   about 13 minutes.

### Documentation

- `docs/game/README.md`: the two tools, the card, the scope, and where the enum constants come
  from.
- `docs/roadmap.md`: the roles out of "Still open".
- The tools' schema descriptions.
- `GLOSSARY.md` already has **tactical role** and **phase** (added on this branch).

## What changed while building it

- **The table's rows are not in selection order.** On tactic 2 (4-2-3-1) the rows run slots
  0-5, 7, 8, 6, 10, 9. The table sorts by the slot's `Position` mask: goalkeeper, sweeper,
  defenders, wing-backs and defensive midfielders, midfielders, attacking midfielders, strikers;
  each band right to left; inside a central position the right-sided bit (2^21) first, then none,
  then the left-sided bit (2^20). The tool sorts the same way (`table_row`) and refuses when two
  slots share a position. As a guard, on a Portuguese card it checks that the selected radio is
  the slot's current role before pressing anything, and closes the card untouched otherwise.
- **The row is found by sort, not by name.** `squad_read` carries no player name, so
  `game_roles_read` reports `person` and `player_index`, not a name.
- **The cells are searched under the table** (`Table`, below `TableLayout`), not from the
  "Função CPB" header.
- **The card reopens after a scope change.** After pressing "Posição" or "Personalizado" the
  radios show the old role for about 0.7 s. The first live run read that stale radio, and its
  restore pressed the wrong role. The tool now closes the card, presses the cell again and reads
  the radios fresh. Whether a role is already set is decided from the value read back, not from
  the radio.
- **The enum name of the current role is accepted** even when its label is not in the table,
  since the value read back already names it.
- **Labels are read by name, not by text.** The radios' labels are the `SIText` named
  `TacticalRole`; the scope buttons are `PositionButton` and `PersonalisedButton`; the scope
  sentences are `all-players-label` and `personalised-label`. Only the phase header is compared
  as Portuguese text.
- **A failed set is put back only when another slot changed.** The reply carries `also_changed`
  and `restored`.

## Found along the way (separate issues)

All four are fixed.

1. `game_tactic_choose` failed with the team selection screen open: it always opened the tactics
   screen from the menu bar's `ClubTacticsButton`, which that screen does not show. It now
   presses the screen's own `tactics-picker` in place (#36).
2. `game_lineup_read` returned no pitch slots on the first open of the team selection screen after
   a tactic change, for any tactic: the plugin's `tactic-positions2` bindings branch appears only
   from the second open. The pitch now falls back to `squad_read` (#38).
3. `game_team_sheet` joined each table row to a selection index by its row number. It now joins
   on `roles::table_order`, the position order the table sorts the eleven by (#37).
4. `tools/rea/query.py` and its README assumed REA's old output. `--format json` now writes one
   evidence object, not a `records` list (#35).

## Decision

`game_role_set` takes the card's label in any language, matched ignoring case and accents. It also
takes the enum name (`InsideFullBack`) when the card's labels are in the Portuguese table above. In
any other language an enum name is refused, and the reply lists the card's labels. Every reply
carries the enum name, decoded from the value read back, so it never depends on the language.
Decided 2026-12-02.

## Effort

M: one module of about 400 lines plus tests, two schema entries and the docs. Live verification
takes about half an hour.
