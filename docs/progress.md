# Progress

How much of managing a Football Manager career the agent surface (`fm-mcp`) covers, one row per
thing a manager does. `roadmap.md` tells the story of what was built; this file is the checklist.
Work in flight lives in GitHub issues; link a row to its issue when one exists.

Last updated 2026-12-02 (after #35-#39). Checked against the code and, where the game allowed,
live on the isolated test game the same day.

## How it is scored

- Each row is **done** (1), **partial** (½) or **missing** (0).
  - **done:** an MCP tool does it and it was proven live.
  - **partial:** a tool covers part of it, or covers it only on some path (named in the row).
  - **missing:** no tool does it.
- An area's coverage is its points over its rows. The total is the areas weighted as below.
- Update this file in the same pull request that adds or extends a tool, or that finds a gap. Add
  a row rather than stretch an old one, then recompute the summary.

## Summary

| Area | Weight | Rows | Points | Coverage |
|---|---|---|---|---|
| Career and navigation | 10% | 8 | 7.5 | 94% |
| Tactics | 20% | 9 | 6.5 | 72% |
| Recruitment | 15% | 9 | 7 | 78% |
| Squad | 15% | 11 | 5.5 | 50% |
| Match day | 15% | 7 | 2.5 | 36% |
| Club | 10% | 6 | 3 | 50% |
| Staff | 5% | 5 | 1 | 20% |
| Training | 10% | 4 | 1 | 25% |
| **Total (weighted)** | 100% | 59 | 34 | **57%** |

## Career and navigation

| Capability | Status | Tools / gap |
|---|---|---|
| Launch the game and read its state | done | `game_launch`, `game_state` |
| Load a career or a named save | done | `game_load_career`, `game_load_save` |
| Save, and save under a new name | done | `game_save`, `game_save_as` |
| Start a new career (profile, club, begin) | done | `game_manager_profile_create`, `game_new_career`, `game_new_career_club`, `game_new_career_begin` |
| Advance time to match day or an inbox blocker | done | `game_advance`, `game_continue` |
| Open a game screen | done | `game_open_panel` |
| Read and answer the inbox, take staff advice | done | `game_inbox_list`, `game_inbox_read`, `game_inbox_view`, `game_inbox_options`, `game_inbox_respond`, `game_inbox_open_action`, `game_advice_apply` |
| Play a season with no hand at the keyboard | partial | Squad numbering and squad registration blockers, and team talks, still need a hand |

## Tactics

| Capability | Status | Tools / gap |
|---|---|---|
| Read the stored tactics | done | `save_tactics_read` |
| Create a tactic | done | `game_tactic_create` |
| Choose the active tactic | done | `game_tactic_choose`, from the Portal or the team selection screen (#36) |
| Formation and mentality | done | `game_tactics_set` |
| Tactical roles, both phases, position or player scope | done | `game_roles_read`, `game_role_set` (#35) |
| Team instructions | partial | Only what the assistant suggests, through `game_advice_apply` (live 2026-12-01). `game_tactics_set` accepts pressing, passing and tempo but the plugin does not write them: their value vocabularies are unobserved (#20) |
| Set pieces | partial | `game_set_pieces_setup` takes the staff suggestion; no custom routines or takers |
| Player instructions | missing | Same card as the roles ("Instruções de Jogador"); plan 008 reuses its handling |
| Opposition instructions | partial | Only what the assistant suggests, through `game_advice_apply` (live 2026-12-01); no free choice of player or instruction |

## Recruitment

| Capability | Status | Tools / gap |
|---|---|---|
| Search transfer targets in the save | done | `save_transfers_search` |
| Read the recruitment screen and scout reports | done | `game_recruitment_read` |
| Read a player's report | done | `game_player_read` |
| Make a transfer offer | done | `game_transfer_offer` |
| Negotiate a contract that is open | done | `game_contract_negotiate` |
| Answer an offer for one of your players | done | `game_trade_offer` |
| Bring a player in on loan | partial | `game_transfer_offer` with `kind: loan` is implemented but not proven: outside the transfer window the game disables the loan button, and the tool then fails with "the button is disabled" and leaves the offer card open instead of reporting the game's reason (live 2026-12-02) |
| Scouting assignments and recruitment focus | partial | A director's recruitment focus advice through `game_advice_apply`, not proven live; no scouting assignments |
| Shortlist | missing | |

## Squad

| Capability | Status | Tools / gap |
|---|---|---|
| List and analyse the squad | done | `save_squad_list`, `save_squad_analyze` |
| Pick the eleven and the bench | done | `game_quick_pick`, `game_lineup_set`, `game_lineup_clear`, `game_lineup_read` (#38), `game_team_sheet` (#37), `game_people` |
| Transfer and loan listing, asking price | done | `game_transfer_status` |
| Team meeting | done | `game_meeting` |
| Squad registration | partial | `game_squad_register` works; the inbox blocker that asks for it is still cleared by hand |
| Squad numbers | partial | `game_squad_numbers_set` works; same blocker |
| Renew one of your players' contracts | partial | `game_contract_negotiate` runs the renewal once it is open (live 2026-12-01, `docs/game/README.md`); opening it from the report's "Contrato" menu takes `game_ui_press`, no tool of its own |
| Talk to a player | missing | |
| Read squad dynamics and happiness | missing | |
| Youth and reserve teams, players out on loan | missing | |
| Squad planner | missing | Decoded from the save (`tables.md`), no tool |

## Match day

| Capability | Status | Tools / gap |
|---|---|---|
| See the next fixture | done | `save_next_match` |
| Play the match | done | `game_match_play`, by the instant result |
| Read the result | partial | `game_match_play` reads the score; its orientation at a neutral venue is unknown |
| Team talks | missing | `game_match_play` with `until: team_talk` reads the groups and the players' reactions, but the statements do not show to the bridge, so a talk cannot be given |
| Substitutions during the match | missing | |
| Tactical changes during the match | missing | |
| Press conferences | missing | `game_advance` answers the press conference message by sending the assistant, without taking it |

## Club

| Capability | Status | Tools / gap |
|---|---|---|
| Monthly finances | done | `save_finances_read` |
| Live income, expenditure, wages and budgets | done | `game_club_values` |
| Read board requests | done | `game_board_requests` |
| Ask the board for something, adjust the budget | missing | #17; the BudgetAdjustment payloads are unobserved |
| Club vision and objectives | missing | |
| Facilities and affiliates | missing | Decoded from the save, no live tool |

## Staff

| Capability | Status | Tools / gap |
|---|---|---|
| Hire staff | partial | Only through staff advice (`game_advice_apply`) |
| Read the staff by department | partial | Only during a staff negotiation: `game_contract_negotiate` reports count and maximum per department |
| Advertise a vacancy and search staff | missing | |
| Dismiss staff | missing | |
| Staff responsibilities | missing | |

## Training

| Capability | Status | Tools / gap |
|---|---|---|
| Read training and mentoring | partial | Decoded from the save (`tables.md`); live only by hand (`game_open_panel` TrainingScreen, then the `game_ui_*` tools) |
| Schedule, intensity and focus | missing | |
| Individual training | partial | Only a coach's advice, through `game_advice_apply` (live 2026-12-01: a player's focus set and confirmed) |
| Mentoring groups | missing | |

## Outside the score: the save files

The percentage above is the live game. The save side is tracked in `roadmap.md` and `tables.md`:

- **Reading:** all 32 tables decoded, compared with `fmsave` on every test save.
- **Editing:** fixed-width player fields, presets and undo (`fm patch`, `fm bulk`, `fm undo`, the
  window's editor). Variable-length edits (names, contracts, transfers between clubs) are missing.
- **Window:** catalog, players, clubs, staff, comparison, backups and the editor.

## Outside the score: generic tools

`game_ui_tree`, `game_ui_find`, `game_ui_press` and `game_ui_set_value` press and read any game
control, so every row above can be done by hand through them. A row counts only when a tool does
it on its own. `game_event_log` and the `game_debug_*` tools are instruments for finding how a
screen works. `desktop_*` is the fallback driver.
