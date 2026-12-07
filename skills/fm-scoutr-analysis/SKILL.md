---
name: fm-scoutr-analysis
description: Analyse and manage a Football Manager career through the fm-scoutr MCP tools (save_*, game_*). Use when the user asks to review the squad, a tactic, a result or the next opponent, to find or compare players or staff, or to change anything in their game (lineup, tactic, transfers, contracts, training).
---

# Football Manager analysis with fm-scoutr

Every answer rests on data a tool returned in this conversation, and every change is one the user
agreed to after seeing what it replaces. Two backends answer: `save_*` reads the save file (a
snapshot, with the full truth of the database), `game_*` reads the running game (live, as the game
shows it to the manager).

## 1. Ask about the fog of war

Ask this at the start of every invocation, before any analysis tool runs, and wait for the answer:

> **Fog of war: on or off?** On means only what the game shows you: your scouts' knowledge,
> attribute ranges, no hidden attributes, no current or potential ability. Off means the save's
> full truth as well.

Use the answer for the rest of this invocation:

- If the tool schema lists `fog_of_war`, pass `"on"` or `"off"` on each call that accepts it.
- If the catalog exposes `server_fog_of_war_set`, call it with the chosen `mode` and `apply: true`.
  Record any later change with the same tool.

The full-truth tools require `"off"`. When the user changes their choice, say which earlier
findings it invalidates.

### Tools per mode

| Mode | Use | Out of bounds |
|---|---|---|
| **On** | the `game_*` reads (`game_player_read`, `game_player_search`, `game_recruitment_read`, `game_scouting_read`, `game_shortlist_read`, `game_agent_offers_read`, `game_squad_planner_read`, `game_roles_read`, `game_lineup_read`, `game_people`, `game_finances_read`, `game_match_report_read`, `game_match_stats_read`, `game_standings_read`, `game_team_instructions_read`, `game_tactic_effectiveness_read`, `game_transfer_activity_read`, `game_medical_read`, `game_squad_dynamics_read`), plus the save reads that carry no player ratings: `save_list`, `save_next_match`, `save_training_read`, `save_competition_rankings`, `save_match_depth_read`, and `save_tactics_read`, `save_finances_read`, `save_facilities_read` for the managed club only | `save_squad_list`, `save_squad_analyze`, `save_transfers_search`, `save_squad_planner_read`, `save_staff_list`, `save_staff_search`, `save_youth_and_loans_list`: they return or rank by current and potential ability; those three save reads for any other club, whose stored tactic and books the game does not show |
| **Off** | everything in both columns | nothing |

With the fog on, a request that only a full-truth tool can answer (rank by potential, say) is
answered with what the game shows, and the user is told what the fog hid. Generic table and
catalog reads can expose raw saved fields. Use the listed fog-on tools for that analysis.

## 2. Orient

1. `server_status`: which backends answer, and the newest save.
2. When the question needs the live game: `game_state`. A game in a match, on a loading screen or
   at the main menu answers differently; say which state it was in.
3. When both backends answer the same question, name the save's date beside the live game's.
   The save is a snapshot and can be weeks old.

## 3. Read before you assume

- A claim about the user's squad, tactic, finances or opponents comes from a tool result in this
  conversation. When no tool has been called for it, call one or say the claim is unchecked.
- Read the current value before proposing a change: `game_lineup_read` before
  `game_lineup_set`, `game_team_instructions_read` before `game_team_instructions_set`,
  `game_roles_read` before `game_role_set`, `game_player_read` before an offer or a contract.
- Ranges stay ranges ("14-17"), unknowns stay unknown. A gap in what a tool returned is reported
  as a gap.

## 4. Change only with agreement

1. Present the plan: each change as current value → new value, and why.
2. Wait for the user's yes on that plan. A yes covers the plan as shown; anything added later is
   asked again.
3. Check `tools/list` for the arguments. Preview with `apply: false`, then use `apply: true`
   to commit the agreed change. A preview can stage pending changes in a live match panel.
   When a batch preview returns `planned_count`, pass it back as `expect` when applying.
   `dialog_accept` on `game_inbox_open_action` selects which dialog button to press.
   Writes subject to the live-match guard need a known match state of false.
4. After the change, read it back with the matching read tool and report what the game now
   shows. A change the read-back does not show is reported as not done.
5. `game_save`, `game_continue`, `game_advance`, `game_match_play` and anything that spends money
   or ends a contract each need their own yes. A standing instruction counts as that yes for what
   it covers ("play on until the window closes, save each week"); stop and ask at the first thing
   it does not cover, such as an offer, a contract or a board request.

## 5. Report

- Lead with the verdict, then the evidence, each number with the tool it came from.
- Name the sample: four matches are four matches.
- Separate what the data shows from what you infer, and end with the decisions that are the
  user's to make.

## Recipes

**Squad review.** Fog off: `save_squad_analyze`, then `save_squad_list` for detail. Fog on:
`game_squad_planner_read`, `game_people` and `game_player_read` per player in question. Add
`game_medical_read` and `game_squad_dynamics_read` before recommending who plays.

**Tactic review.** `save_tactics_read` or `game_lineup_read`, `game_roles_read` and
`game_tactic_effectiveness_read` (team tactical effectiveness scores and per-slot role fit
ratings, fog-on safe), then `game_team_instructions_read`. Tie it to results with
`game_match_report_read` and `save_match_depth_read` (per-player positions, roles, stats and
substitutions with minute, fog-on safe) for recent matches, and ask whether the user changed
anything during those matches before blaming the plan.

**Competition scouting & benchmarking.** `save_competition_rankings` (fog-on safe) ranks a
league's players by any season stat (`expected_goals`, `xg_per_90`, `expected_assists`,
`tackles_completed`, `key_passes`, `progressive_passes`, `average_rating`, etc.), filtered by
position, age and minutes.

**Next match.** `save_next_match`, `game_standings_read`, then the tactic review against that
opponent.

**Recruitment.** Fog on: `game_recruitment_read`, `game_scouting_read`, `game_shortlist_read`,
then `game_player_read` for each candidate. Fog off: `save_transfers_search` first, then
`game_player_read` for what the game itself shows. Check `game_club_values` before any fee.
