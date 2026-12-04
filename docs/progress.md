# Progress

How much of managing a Football Manager career the agent surface (`fm-mcp`) covers, one row per
thing a manager does. `roadmap.md` tells the story of what was built; this file is the checklist.
Work in flight lives in GitHub issues; link a row to its issue when one exists.

Original live evidence was recorded on 2026-12-02. The coverage audit adds separate rows
for actions that were previously grouped with narrower capabilities. The score covers this
inventory. Further game screens still need to be inventoried.

**Client language** (ADR 0013, 2026-12-03): the tools find labels through the game's string table,
so they no longer need a Portuguese client.
- Portuguese: every read tool was run live and passed, except `game_match_stats_read`, which needs
  a match in progress.
- English: the same run passed 41 of 44 tools, against 34 before this change. The two tools it
  failed (the player database and the youth tab) passed after the last fix, which only added ids.
- Write tools were proven live in Portuguese only. Confirmation dialogs are answered by their
  primary or secondary button, and the cancel path was run live (`game_career_manage`
  `apply_all` with `confirm: false`).

A "done" row holds in any language once its labels have ids (`tools/lang/README.md`).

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
| Career and navigation | 10% | 15 | 12 | 80% |
| Tactics | 20% | 17 | 14 | 82% |
| Recruitment | 15% | 24 | 19.5 | 81% |
| Squad | 15% | 22 | 19 | 86% |
| Match day | 15% | 10 | 10 | 100% |
| Club | 10% | 8 | 8 | 100% |
| Staff | 5% | 6 | 5 | 83% |
| Training | 10% | 9 | 6 | 67% |
| **Total (weighted)** | 100% | 111 | 93.5 | **85%** |

## Career and navigation

| Capability | Status | Tools / gap |
|---|---|---|
| Launch the game and read its state | done | `game_launch`, `game_state` |
| Load a career or a named save | done | `game_load_career`, `game_load_save`. Isolated live tests use a named local experiment save and verify the loaded path ([#57](https://github.com/27mfp/fm-scoutr/issues/57)). |
| Save, and save under a new name | done | `game_save`, `game_save_as` |
| Start a new career (profile, club, begin) | done | `game_manager_profile_create`, `game_new_career`, `game_new_career_club`, `game_new_career_begin` |
| Advance time to match day or an inbox blocker | done | `game_advance`, `game_continue`; it stops at every new decision (a message with options) and leaves it unread for both `answer` values, and a blocker follows its message when the inbox shifts (index re-listed by id) |
| Open a game screen | done | `game_open_panel` |
| Read and answer the inbox, take staff advice | done | `game_inbox_list`, `game_inbox_read`, `game_inbox_view`, `game_inbox_options`, `game_inbox_respond`, `game_inbox_open_action`, `game_advice_apply` |
| Play a season with no hand at the keyboard | done | `game_advance` routes all blockers (`game_squad_register`, `game_squad_numbers_set`, `game_team_talk`, `game_press_conference`, `game_meeting`, `game_advice_apply`, `game_inbox_open_action`, `game_match_play`); every blocker tool and hands-free advance through deadline day proven live 2026-12-02; `answer` is `press_conference` or `none` (`first_silent` is refused: it answered decisions on its own), decisions are left to `game_inbox_respond` and `game_trade_offer` |
| Go on holiday | done | `game_holiday_go` opens `GoOnHolidayCard` from `PortalScreen` using `SelectSubtabEvent`, with navigation by label IDs available for older bridges ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), configures days, tactics/selection checkboxes and transfer offer handling, supports dry-run (`confirm: false`) and runs the holiday (`confirm: true`, proven live 2026-12-02) |
| Manager career, job security and contract | done | `game_job_market_read` reads `JobMarketReport` and `game_career_manage` reads `MyCareerMyContractCard`. Both open via `SelectSubtabEvent` with the manager ID from the Portal tab list ([#50](https://github.com/27mfp/fm-scoutr/issues/50)). Career actions `apply_all`, `resign`, and `retire` support `confirm: false` (proven live 2026-12-02) |
| Arrange friendlies | done | `game_friendly_arrange` opens `ArrangeFriendlyCard` (`PortalScreen` → `Calendário` → `Agenda` → `Marcar Amigável`), sets optional `venue`, expands opponent categories via `ChildDropdown`, selects `opponent`, and confirms the friendly (proven live 2026-12-02: Houston 2 on 30/3/2026) |
| Apply for one manager job | missing | Select a specific club rather than applying in bulk. |
| Advanced career setup | missing | Select leagues, database and start options. |
| Choose a friendly date | done | `game_friendly_arrange` accepts a date and verifies the calendar read-back. Verified in the isolated game on 31 March 2026 without booking a fixture. |
| Change or cancel a friendly | missing | Manage an existing friendly. |

## Tactics

| Capability | Status | Tools / gap |
|---|---|---|
| Read the stored tactics | done | `save_tactics_read` |
| Create a tactic | done | `game_tactic_create` |
| Choose the active tactic | done | `game_tactic_choose`, from the Portal or the team selection screen (#36) |
| Formation and mentality | done | `game_tactics_set` |
| Tactical roles, both phases, position or player scope | done | `game_roles_read`, `game_role_set` (#35) |
| Team instructions | done | `game_team_instructions_read` and `game_team_instructions_set` read and set all 18 in-possession and 9 out-of-possession team instruction tiles on `TeamInstructionsBlock` (proven live 2026-12-02) |
| Set pieces | partial | `game_set_pieces_setup` takes the staff suggestion; `game_set_pieces_manage` opens `OnThePitchSetPiecesTool` (Bolas Paradas), reads/sets set-piece type (Cantos, or a type inside the Livres and Lançamentos folders), scenario (attacking/defending), delivery (inswinging/outswinging) and aim target (proven live 2026-12-02). Gaps found 2026-12-04 ([#83](https://github.com/27mfp/fm-scoutr/issues/83)): in English `game_set_pieces_setup` recognised no suggestion and chose each step's first option; with set pieces delegated `game_set_pieces_manage` reads every field as null without an error. Since 2026-12-04 the type is chosen through the menu's folders (Livres / Largo, Lançamentos / Terço central) and read back; before, a folder's name returned `changed: false` and left the menu open, and a type inside a folder could not be chosen; a folder's name is now refused with every type, and the English aliases and partial matches are gone (the label must be the menu's own). The starting-eleven preview, when on, is turned off first: it hid every field, which then read as null |
| Set piece and penalty takers | done | `game_penalties_manage` opens `OnThePitchPenaltiesTool` (Penáltis) and reads/reorders/removes penalty takers (`move_up`/`move_down`/`remove`); `game_set_piece_takers_manage` opens `SetPieceTakerPopupCard` and reads/reorders/removes left- and right-foot set-piece takers by type (both proven live 2026-12-02). Types inside the menu's folders (Livres / Largo, Lançamentos / Terço central) are reached since 2026-12-04; before, the type could not be changed to one of them. While set pieces are delegated it refuses and names the staff member (live 2026-12-04) |
| Set-piece routines | partial | `game_set_piece_routine` reads each slot's instruction (A in the box, C creators, D recoverers with their fallback), sets one with read-back, creates a routine from a template, duplicates or removes the current one (all proven live 2026-12-03 and reverted); switching to another routine is not supported, since its numbered toggles answer only a pointer click. Since 2026-12-04 an instruction the menu greys out (another slot holds one only a single slot may hold) is refused with the slots holding it and the menu closed; before, it was pressed, left the menu open and failed as "row did not change". Throw-ins lay the routine out without these rows: none are read, and the reply says so |
| Analyse the team's performance (Data Hub) | done | `game_data_hub_read` opens Tácticas -> Central de Dados and parses the key conclusions (summary, radars, highlight cards per player and role); the last match (with xG), team, player, formation, goals and set-piece analyses come back as their texts (proven live 2026-12-03) |
| Player instructions | done | `game_player_instructions_read` and `game_player_instructions_set` on `PlayerInstructionsCard`, both phases (`in_possession` and `out_of_possession`), proven live 2026-12-02 |
| Opposition instructions | done | `game_opposition_instructions_read` and `game_opposition_instructions_set` on `OnThePitchOppositionInstructionsTool` read opponent rows and set `tight_marking`, `trigger_press`, `tackling` or `show_onto_foot` per player (proven live 2026-12-02 on Juan Mosquera) |
| Add a penalty taker | done | `game_penalties_manage` with `action: add` selects the player's row in the squad list and, with `confirm: true`, presses the add button and reads the takers back; without it, previews. A player already a taker, or a name the list does not show in full, is refused; `remove` undoes it. Proven live 2026-12-04 in Portuguese and English, including after leaving and reopening the screen. Not proven: a list long enough to scroll, a full takers list |
| Add a set-piece taker | done | `game_set_piece_takers_manage` with `action: add` and `side` left, right or both, per set-piece type, with the same preview, refusals and read-back as penalties. Proven live 2026-12-04 in Portuguese and English on Cantos / Corners and Livres / Largo (Free Kicks / Wide), Cantos unchanged by the add in Largo, after closing and reopening the popup. Not proven: a list long enough to scroll, a full takers list, a filtered squad list |
| Edit set-piece player assignments | partial | The game assigns players through rankings, not per slot: pressing a category header opens "Reordenar a sua equipa", which ranks the squad for each category, and on match day a category's instructions go to its best-ranked available players. `game_set_piece_priorities` reads a category's ranking (rank, player, number, status, the category's ratings) and the order of the categories, and moves a player one place up or down by the row's own buttons, with `confirm` and read-back (live 2026-12-04, Criadores, kept after closing and reopening the popup, then undone). The ranking is virtualised (13 rows bound at a time); the tool scrolls it to read the whole squad (30 rows) and to reach a player anywhere in it, and replies with the set piece and scenario shown. The attacking ranking is shared by Cantos and Livres / Largo: the last player moved up under Cantos showed moved under Largo, and the move was undone there. Moving Banjaqui above Palhinha in Ameaças Aéreas swapped their instructions in the starting-eleven preview. Gaps: the category order is read, not changed; the "Pedir ao Preparador de Lances de Bola Parada para atribuir" menu is not used; moving an instruction between categories on the set-piece screen is a drag the bridge cannot send |
| Read who takes each set-piece instruction | partial | `game_set_piece_routine` with `preview: true` turns on the starting-eleven preview ("Mostrar 11 titular"), reads each player's number, position and instruction and the taker, and turns it off again (live 2026-12-04, Cantos, before and after changing a slot). Throw-ins show the players without their instructions |
| Take control of delegated set pieces | missing | [#83](https://github.com/27mfp/fm-scoutr/issues/83): no tool takes control. The `SIButton` inside `TakeControlSetter` ("Assumir Controlo"), pressed with `game_ui_press`, opens the set-piece wizard, which `game_set_pieces_setup` finishes (live 2026-12-04, both languages); until then `game_set_pieces_manage` reads every field as null and `game_set_piece_routine` fails |

## Recruitment

| Capability | Status | Tools / gap |
|---|---|---|
| Search transfer targets in the save | done | `save_transfers_search` |
| Read the recruitment screen and scout reports | done | `game_recruitment_read` |
| Read a player's report | done | `game_player_read` |
| Make a transfer offer | done | `game_transfer_offer` |
| Negotiate a contract that is open | done | `game_contract_negotiate` |
| Answer an offer for one of your players | done | `game_trade_offer`; reads a cash or loan offer (`TransferOfferTool`, `kind: transfer`: club, player, fee, total, instalments, add-ons, notes) as well as a trade, and answers it (accept/reject proven live). It also reads a card whose terms were edited and the club's reply to a counteroffer, which show "Negociar Proposta" instead of accept (proven live 2026-12-04); that reply shows no accept on the card in either language; its message offers "Aceitar" / "Accept" (not run). |
| Bring a player in on loan | done | `game_transfer_offer` with `kind: loan` opens a loan offer, reads loan terms/wage share/duration and submits it in an open transfer window (proven live 2026-12-02 on Oliver Larraz) |
| Scouting assignments and recruitment focus | done | `game_scouting_read` reads live recruitment focuses, scout assignments, scouting range packages and scout priorities, optionally filtered by the exact scout name (verified against the live dropdown); `game_scouting_focus_manage` creates custom focuses through `RecruitmentFocusDialogStepOne` (positions, name, priority, modal confirm) and completes active focuses (proven live 2026-12-02) `RecruitmentFocusTool` opens by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. `RecruitmentScoutAssignmentsCard`, `ScoutingRangeCard` and `RecruitmentScoutPrioritiesCard` open the same way; when no scout has priorities, the priorities read returns `empty: true` instead of failing. |
| Shortlist | done | `game_shortlist_read` reads `RecruitmentShortlistTool` (`playertableshortlist`) and `game_shortlist_manage` adds (via `ChildDropdown` duration submenu) and removes players with modal confirmation (proven live 2026-12-02 on Teboho Mokoena) `RecruitmentShortlistTool` opens by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. |
| Transfer activity, clauses and history | done | `game_transfer_activity_read` reads `RecruitmentTransferActivityTool` (active offers, DoF offers, budget impact, and the selected player's offers with their fees, clauses, status and amount), `game_transfer_clauses_read` reads `RecruitmentClausesCard` (all/in/out/international slots and selected clause details), and `game_transfer_history_read` reads `RecruitmentTransferHistoryReport` (season ins and outs; all three proven live 2026-12-02) Activity and history open by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. |
| Manage scouting assignments, range and priorities | done | `game_scouting_focus_manage` `assign_scout`/`unassign_scout` adds or takes one scout off a focus (by `name` or `index`) through the focus editor's scout picker, toggling one row so the focus keeps its other scouts (needs the plugin's `ui_press` `toggle`); the saved scouts are read back from a reopened picker. `game_scouting_manage` `section: range` chooses the range package by `index` and answers the cost question; `section: priorities` moves a player up or down, prioritises or cancels them. Every write has a `confirm: false` path (range answers No; scouts are changed in the editor and discarded; priorities press nothing). Proven in Portuguese and English on 2026-12-03 on experiment saves. The range read now reports each package's `index` and the `selected` one, and the priorities read no longer stops at 15 rows. |
| Delete a recruitment focus | missing | The delete icon beside a focus on `RecruitmentScoutAssignmentsCard` sends `EventFmxRecruitmentFocusRemove` after a modal and removes the focus for every scout (seen live 2026-12-03). It shows only under a scout who has the focus; `complete` archives instead. |
| Rename an active recruitment focus | done | `game_scouting_focus_manage` with `action: edit`, `index` and `new_name`. Renamed and restored an existing focus in the isolated game. |
| Set transfer clauses and instalments | done | `game_transfer_offer` takes `fees` and `clauses` on a transfer: each type is added from the section's add dropdown (or its row updated), its amount set and its options chosen by index, then read back; the reply lists `fee_types` and `clause_types`. With `submit: false` on a transfer every edit, the fee and the suggestion included, is undone with the card's Undo until it reads as before, and an error undoes them too. After a submit, `game_transfer_activity_read` returns the sent offer's terms as the game words them. Proven live in Portuguese and English on 2026-12-03 (preview, error and real submit). A loan takes its own terms instead (see "Set loan terms"), and its preview is undone the same way, the switch to a loan included. |
| Set loan terms | partial | `game_transfer_offer` with `kind: loan` sets the loan's own rows through `loan_terms` (the monthly fees for the player used and not used, each wage share, the duration), adds or sets `clauses` (agreed playing time, preferred positions and roles, in the order given since a role row opens only once its position is chosen) and adds or removes `loan_options` (cup games, recall, no early termination…), each read back. Each request's row or type is checked once the card shows the loan and before the first term edit (the switch to a loan comes first and is undone with the rest); an option index out of range, an amount on a row that takes none, or a disabled row fails mid-way and is undone. The reply lists `loan_terms`, `clauses` and `loan_options` with their options, and the `clause_types`/`option_types` the add menus can still add (the game greys out the rest). With `submit: false`, or when an edit fails, Undo takes every edit back, the switch between transfer and loan included, so the card reopens as before; a card the game left as a loan opens either way. A locked card (after a withdrawal) is refused before anything is sent. Proven live in Portuguese and English on 2026-12-04 (preview, an option added back, refusals undone, a card left as a loan, a real submit that `game_transfer_activity_read` lists as a loan for 7 months, its withdrawal and the locked card). Gaps: the option to buy ("Taxa de empréstimo com opção de compra" adds its own sections, which are not driven, so purchase conditions are not set), the competition and award bonuses (they ask a further choice and are refused), the recall's expiry date and each row's lock are not set; the activity read shows a monthly amount that seems to add the wage share to the fee (28,5m € for a 20m € fee and a 2 000 € p/s share; not established). |
| Make a counteroffer | partial | `game_trade_offer` with `action: counter` edits another club's loan offer on its card, the kind taken from the card (a loan's `loan_terms`, `clauses` and `loan_options`, or `use_suggestion`), reads the terms back and, with `submit: true` (required), sends them with "Negociar Proposta" / "Negotiate Offer", then checks the card closed and the offer's message reads `responded`. `submit: false`, an edit that fails, and edits that leave the terms as the offer has them are undone with the card's Undo, the card staying open with the actions it opened with. Proven live in Portuguese and English on 2026-12-04 on a derived fixture (Santa Clara's loan-to-buy offer for Afonso Ferreirinha): previews from a closed and an open card, the suggestion, an error mid-way, a same-value refusal on the original and on the club's reply, and a real counteroffer that `game_transfer_activity_read` lists as "Negociada" / "Negotiated"; the club's reply (a new offer card) reads and previews. Gaps: a cash offer's counter (`fee`, `fees`, `clauses`) is not proven live; a trade (`TradeOfferTool`) is refused; the card's actions have no label id, so the counter matches only in Portuguese and English. |
| Withdraw an outgoing offer | done | `game_transfer_offer_withdraw` runs the transfer folder's "Cancelar Proposta de Transferência" / "Withdraw Transfer Offer" entry of the player's actions menu, listed only while an offer is out. `confirm: false` presses nothing; `confirm: true` accepts the game's question and reads the menu again until the entry is gone. Proven in Portuguese and English on 2026-12-03: the activity went from one offer to none. The entry has no label id yet, so it matches only in those two languages. A loan offer was withdrawn the same way in both languages on 2026-12-04. While an offer is out, `game_transfer_offer` points at this tool. After a withdrawal the offer card for that player opened locked in every run (why was not established): `game_transfer_offer` reads it with empty `fee_types`, refuses terms, and does not send. |
| Act on transfer clauses | partial | `game_clause_activate` with `clause: buy_back` makes a buy-back offer from the transfer folder's "Fazer Proposta de Recompra" / "Make Buy Back Offer", opening the report from the transfer clauses card first (the entry is often missing otherwise). Without `confirm` it reads the question, answers no and checks the entry is still listed; with it, the offer is out and the folder offers its withdrawal. Proven live in Portuguese and English on 2026-12-04 (preview, a real offer that `game_transfer_activity_read` lists as "Proposta feita" / "Offer Made" at 2,5M €, the refusal once it is out, `game_transfer_offer_withdraw` and the buy-back offered again); Casa Pia accepted within days. Gaps: proven on one player, who was listed on the clauses card (a player out of its view is opened elsewhere, where the entry was often missing; see [#81](https://github.com/27mfp/fm-scoutr/issues/81)); completing the move after the club accepts ("Aceitar" on the inbox decision) is not driven; release clauses and options to buy were not seen in a menu; the entry has no label id, so it matches only in Portuguese and English. |
| Trigger a contract extension clause | done | `game_clause_activate` with `clause: contract_extension` runs the contract folder's "Activar Cláusula de Prolongamento do Contrato" / "Trigger Contract Extension Clause". Without `confirm` it reads the question ("… por 1 ano(s) …"), answers no and checks the entry is still listed; with it, the entry is gone and a save written then shows `contract_end` a year later. A player without the clause is refused with the entries his folder lists. Proven live in Portuguese and English on 2026-12-04 on Prince Cissé (2030-06-30 to 2031-06-30) and refused on Alan Santos. The menu offers no undo, and the entry matches only its Portuguese or English label. |
| Offer players via TransferRoom | partial | `game_player_offer_to_clubs` opens the transfer folder's "Oferecer via TransferRoom" / "Offer via TransferRoom" card, sets it to a transfer or a loan, chooses each club in `targets` from the card's target picker (its categories: interested clubs, pitch opportunities, affiliates, human clubs) and reads back the picker's list, its selected count and the card's "Objectivos (N)" / "Targets (N)". `submit: false` returns the categories and their clubs, then undoes every edit with the card's Undo and leaves; `submit: true` presses "Oferecer jogador" / "Offer Player" and reads the menu back until the entry is gone, as it is while the clubs answer. An unknown club is refused with the categories, after undoing. Proven in Portuguese and English on 2026-12-04 on experiment copies: previews of a transfer to Pyramids and a loan to Pyramids and Al-Nasr, Real Madrid refused, Sudakov offered to Pyramids and Kamiński offered on loan to Al-Nasr and Pyramids (with several clubs the director's note names none, so the picker list and the two counts back the send), a second offer of Sudakov refused while the first was out; days later the inbox held "Pyramids rejeita apresentar proposta por Heorhii Sudakov" / "Pyramids decline to make offer for Heorhii Sudakov" and "Clubes recusam apresentar uma proposta por Jakub Kamiński" / "Clubs decline to make an offer for Jakub Kamiński", and the entry was back. Gaps: the card's checkboxes are reported, not set (a loan card ticks the loan list one, so Kamiński was listed for loan and stayed listed; the status showed at once in five runs and only after the next day in one); interested and human clubs were empty in this save; not run live: a send with no target, a card that opens as a loan, and leftover edits on opening (every run found none); the entry and the send action have no label ids, so they match only in Portuguese and English. |
| Recall or end a loan | partial | `game_loan_recall` ends the loan of a player out on loan through his transfer menu ("Retornar do Empréstimo" / "Recall From Loan"), enabled only when his loan allows a recall. `confirm: false` presses nothing; `confirm: true` accepts the question, acknowledges the notice that follows, and reads the menu again until the entry is no longer enabled. A disabled entry (no recall option, or already recalled) and a player not out on loan are refused. Proven in Portuguese and English on 2026-12-04 on experiment copies: Mohamed Lecat was recalled from Marítimo, returned the next day (inbox "Lecat termina período de empréstimo"), and a save written then lists 14 players out on loan instead of 15. Gaps: ending a loan in (a player the club borrowed) is not covered, because the save has none; the entry has no label id, so it matches only in Portuguese and English. |
| Set contract terms beyond wage | partial | `game_contract_negotiate` reads a player's contract card as `term_rows` (each row's amount or choice, its options, whether it can be removed) and, before the action, `set_terms` changes a row's amount or option, `promises` (promises stage) and `bonuses`/`clauses` (contract stage) add rows from the add menus it lists, and `remove_terms` drops rows; every edit is checked before the first one, the wage included, and read back. The card has no Undo: an edit that fails lists the ones it kept, and the way back is to change them or cancel. Sign on changed terms proposes them ("Sugerir Termos") and reports `proposed` with the answer, which may be the agent's own terms; a second sign finalises what the card then shows. When the game greys the action out (seen with a wage far below the ask), sign refuses without sending. Proven live in Portuguese and English on 2026-12-04 (promises added, set and removed; bonus, clause, length, loyalty and wage set; refusals; proposal of promises and of terms, a greyed-out proposal, finalise, cancel; the agent's own terms after a low offer). Gaps: types that ask a further choice in their menu (competition and award bonuses, seasonal landmark goal and assist bonuses, match highest earner clause) are refused; two rows with the same label cannot be told apart; the release clause's expiry date, the main promise rows (playing time, start date), contract type and status are not set; the staff card and an add-on list past 15 rows are unproven; nothing reads the signed contract back, and the inbox decision was not seen. |
| Scout a specific player | done | `game_player_action` on any player (found through the title bar's global search) runs "Observar jogador (qualquer olheiro - Por 1 Semana)" or "Observar totalmente", or Relatório -> Destacar Olheiro; proven live 2026-12-02 on Erling Haaland (dialog accepted, his menu then shows "Observação em curso") |
| Offer a player to clubs, loan him out, ask for an MLS trade | partial | Offering a player to clubs, for a transfer or a loan, is `game_player_offer_to_clubs` (see "Offer players via TransferRoom", proven live 2026-12-04). `game_player_action` reaches every entry of the report's Transferência folder (Empréstimo, Oferecer a clubes fora da MLS, Pedir para trocar para outras equipas da MLS…); dry run proven live 2026-12-02. The MLS entries are not run: they exist only in an MLS career. |

## Squad

| Capability | Status | Tools / gap |
|---|---|---|
| List and analyse the squad | done | `save_squad_list`, `save_squad_analyze` |
| Pick the eleven and the bench | done | `game_quick_pick`, `game_lineup_set`, `game_lineup_clear`, `game_lineup_read` (#38), `game_team_sheet` (#37), `game_people` |
| Transfer and loan listing, asking price | done | `game_transfer_status` |
| Team meeting | done | `game_meeting` |
| Squad registration | done | `game_squad_register` ticks/clears players or delegates via `ask_assistant: true` (`Pedir ao Adjunto para Escolher`), confirms the modal dialog, and handles both modal inbox blockers and `DontCloseOnConfirm` squad-screen registrations (proven live 2026-12-02) |
| Squad numbers | done | `game_squad_numbers_set` assigns numbers individually or delegates via `ask_assistant: true` (`Pedir a adjunto para atribuir`) and confirms the modal dialog (proven live 2026-12-02) |
| Renew one of your players' contracts | done | `game_contract_negotiate` opens a player's renewal directly from his report's "Contrato" menu (`player`) and runs the negotiation (proven live 2026-12-02 on Artur). The default entry is the Portuguese label; in English pass `entry: "Enter Contract Negotiations"` ([#69](https://github.com/27mfp/fm-scoutr/issues/69)) |
| Talk to a player | done | `game_player_talk` opens a squad player's `PlayerReport` → `Dados Pessoais` → `Interacção`, lists available categories/topics via `ChildDropdown`, opens `QuickChatDynamicCard`, reads `SpeakToMeetingAnswerActionButton` choices via shadow-DOM `hierarchy` (`h<index>`) paths, speaks choices and ends the conversation (proven live 2026-12-02 on Artur) |
| Read squad dynamics and happiness | done | `game_squad_dynamics_read` opens `SquadAtmosphereCard` (a `SquadScreen` secondary tab) and reads issues, unhappy summary, social groups and player happiness (proven live 2026-12-02) The panel opens by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. |
| Youth and reserve teams, players out on loan | done | `save_youth_and_loans_list` lists youth/reserve teams and loans from the save; `game_squad_move_player` opens any first-team, reserve or youth player's `PlayerReport` → `Desenvolvimento`, lists all affiliate/reserve availability and squad move actions via `ChildDropdown`, and executes them with modal confirmation (proven live 2026-12-02 on Jimmy Maurer in Houston 2) |
| Squad planner | done | `save_squad_planner_read` reads the 3-season planner from the save; `game_squad_planner_read` opens `RecruitmentSquadPlannerReport` live, switches season tabs (`current`/`next`/`following`), reads all 11 pitch positions and ranked players; `game_squad_planner_edit` reorders (`move_up`/`move_down`) or removes players per position/season (both proven live 2026-12-02) The panel opens by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. |
| Captains | done | `game_captains_manage` opens `SquadCaptainsCard` (`SquadScreen` → `Equipa Principal` → `Capitães`), reads captain, vice-captain and top leadership candidates, and changes captain/vice-captain or quick-picks stand-ins (proven live 2026-12-02) `SquadCaptainsCard` opens by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. |
| Medical centre and injuries | done | `game_medical_read` opens `MedicalCentreCurrentInjuriesReport` (a `SquadScreen` secondary tab) and reads current injuries, injury risk list, monitored players, and season injury summary (proven live 2026-12-02) The panel opens by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. |
| Manager promises | done | `game_promises_read` opens `SquadPromisesCard` (a `SquadScreen` secondary tab) and reads active manager promises (proven live 2026-12-02) The panel opens by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. |
| International call-ups | done | `game_internationals_read` opens `SquadInternationalsTool` (a `SquadScreen` secondary tab) and reads called-up internationals with nation, squad level, caps, goals, expectations and happiness (proven live 2026-12-02) The panel opens by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. |
| Discipline and code of conduct | done | `game_discipline_read` opens `DisciplineTool` (a `SquadScreen` secondary tab), switches between `bans`, `code_of_conduct` and `history`, and reads active/potential bans or the code of conduct fine schedule (proven live 2026-12-02) The panel opens by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. |
| Add a player to a planner position | done | `game_squad_planner_edit` with `action: add` follows the Add Player menu and reads the ranked list back. Verified in the isolated game with Antônio Carlos, then reverted. |
| Set international participation restrictions | missing | International tool reads call-ups. |
| Change the code of conduct or apply a sanction | missing | Discipline tool reads the code, bans and history. |
| Every action on a player's report | done | `game_player_action` reads the report's Acções menu (folders and actions, by hover) and runs one by its menu path with `confirm: true`, accepting its dialog; proven live 2026-12-02 by changing a player's agreed playing time and setting it back |
| Release a player | partial | `game_player_action` with `["Contrato", "Dispensar no final do contracto"]` releases him at the end of his contract (dry run proven live 2026-12-02); immediate termination is not offered for an MLS player outside the transfer window, so it is unverified |
| Youth intake | partial | `game_youth_candidates_read` reads the Candidatos da formação page: the intake preview (verdict, prospects and grade per position) proven live 2026-12-02; the candidates list after the intake day is parsed (unit test) but not yet seen live, and signing a candidate goes through `game_player_action`, unproven The page opens by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. |

## Match day

| Capability | Status | Tools / gap |
|---|---|---|
| See the next fixture | done | `save_next_match` |
| Opposition report on the next opponent | done | `game_opposition_report_read` opens Tácticas -> Adversário -> Relatório sobre os Oponentes and parses the overview (next match, the opposing manager's formation, mentality, pressing and marking, notable players, news, summary, performance radars); the formation, goals, set-piece, team and squad-depth tabs come back as their texts (proven live 2026-12-02 on San Jose) |
| Play the match | done | `game_match_play`, by the instant result |
| Read the result | done | `game_match_play` reads the score from `PostMatchNewsPanel` or `FixtureSchedule`, orienting neutral-venue fixtures by opening `PastMatchTeamReport`; `game_match_report_read` reads any played fixture's `PastMatchTeamReport` (home/away teams, score, stadium and player ratings; proven live 2026-12-02 on neutral-venue Chigaco Fire 0 - 1 Houston); the portal fixtures tile (`ResultContainer`) is read too |
| Team talks | done | `game_team_talk` reads groups, statements (`SpeakToMeetingAnswerActionButton` via shadow-DOM `h<idx>`) and player reactions on `TeamTalkPanel` and delivers a chosen statement or hands over to the assistant (proven live 2026-12-02 vs St. Louis CITY) |
| Substitutions during the match | done | `game_match_sub` opens `MatchTactics` during a live match, reads the live XI/bench with ratings and body language, substitutes `out` → `in` and confirms changes (proven live 2026-12-02: L. Foster → Duncan McGuire) |
| Tactical changes during the match | done | `game_match_tactics` opens `MatchTactics` during a live match, reads/sets mentality (Portuguese or English) and/or tactic slot 1..=3 and confirms changes (proven live 2026-12-02: Positiva → Atacar) |
| Press conferences | done | `game_press_conference` attends `PressConferenceCard` (opened via `game_inbox_open_action` with `Ir à Conferência de Imprensa`), reads each journalist question and all answer options (`SpeakToMeetingAnswerActionButton`), answers by `choices` or `auto: true` and leaves via `Sair da Conferência` (proven live 2026-12-02 across all 6 post-match questions vs Orlando City) |
| Live match stats | done | `game_match_stats_read` reads clock, score, teams, mentality, shots, shots on target, xG, possession, passes completed, corners, tackles, fouls, cards and dugout advice live from `OverviewPrototype` (proven live 2026-12-02 vs Real Salt Lake) |
| Touchline shouts | done | `game_match_shout` opens `Ordens` (`shouts-label`) during a live match, lists available team shouts and delivers a shout by index or label (proven live 2026-12-02 vs Real Salt Lake: `Muito Bem`) |

## Club

| Capability | Status | Tools / gap |
|---|---|---|
| Monthly finances | done | `save_finances_read` |
| Live income, expenditure, wages and budgets | done | `game_club_values` |
| Read board requests | done | `game_board_requests` |
| Ask the board for something, adjust the budget | done | `game_budget_adjust` adjusts the transfer/wage budget split via `ClubBudgetAdjustmentDialog` and `game_board_request_make` lists all categories/requests under `ClubVisionCard` → `Fazer Pedido à Direcção` (expanding `ChildDropdown` submenus) and submits requests with modal confirmation (proven live 2026-12-02) |
| Club vision and objectives | done | `game_club_vision_read` opens `ClubVisionCard` and reads board grade, mood, culture, objectives and highlights (proven live 2026-12-02) The panel opens by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. |
| Facilities and affiliates | done | `save_facilities_read` reads facilities and affiliate groups from the save; `game_club_facilities_read` opens `ClubFacilitiesCard` and `ClubAffiliatesCard` live to read stadium, training and youth facility details, condition ratings, and affiliate clubs (proven live 2026-12-02) `ClubFacilitiesCard` opens by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. `ClubAffiliatesCard` opens the same way. |
| League standings and competitions | done | `game_standings_read` opens `CompetitionSite` (`PortalScreen` → `Competições`) and reads all league tables (position, team, played, goal difference, points) across groups/conferences (proven live 2026-12-02 on MLS Eastern & Western Conferences) |
| Supporters profile and expectations | done | `game_supporters_read` opens `ClubSupportersCard` (`ClubScreen` → `Adeptos`) and reads supporter profile breakdown, board influence, season tickets, social media followers, average attendance and expectations (proven live 2026-12-02) `ClubSupportersCard` opens by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. |

## Staff

| Capability | Status | Tools / gap |
|---|---|---|
| Hire staff | done | `game_advice_apply` accepts staff hiring advice and `game_staff_hire` searches `StaffSearchReport`, opens `NonPlayerReport` → `Contrato` → `Abordar Para Assinar`, and drives `ContractNegotiationTool` (proven live 2026-12-02 on Hicham Aaboubou) |
| Read the staff by department | done | `save_staff_list` lists club staff grouped by department (`coaching`, `recruitment`, `medical`, `board`, `other`); during a live negotiation `game_contract_negotiate` also reports count and maximum per department |
| Advertise a vacancy and search staff | done | `save_staff_search` searches all staff in the save and `game_staff_advert_place` opens `JobCentreCard` (`Colocar Anúncio`), lists roles by department via `ChildDropdown`, and places job adverts with modal confirmation (proven live 2026-12-02 on Fisioterapeuta) |
| Dismiss staff | done | `game_staff_dismiss` opens a club staff member's `NonPlayerReport` via `ClubAllStaffTool` → `Todos os Funcionários`, triggers `Terminar Contrato` or `Rescisão Amigável`, and confirms or cancels the `GenericModalDialog` (proven live 2026-12-02 on Kenny Bundy) |
| Staff responsibilities | done | `game_staff_responsibilities_read` and `game_staff_responsibilities_set` read all responsibilities on `ClubScreen` → `Responsabilidades` and toggle `Delegar` / `Assumir controlo` with read-back confirmation (proven live 2026-12-02) |
| Assign a responsibility to a named person | missing | Existing tool toggles delegation. |

## Training

| Capability | Status | Tools / gap |
|---|---|---|
| Read training and mentoring | done | `save_training_read` reads weekly training calendars and mentoring groups from the save; live screen edits still go through `game_open_panel` + `game_ui_*` |
| Schedule, intensity and focus | done | `game_training_intensity_read`/`set` manage automatic intensity per condition band on `TrainingIntensityCard` and `game_training_schedule_set` opens future weeks in `TrainingSessionSelectCard` to read and assign individual sessions by category/slot (proven live 2026-12-02) `TrainingIntensityCard` opens by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. |
| Individual training | done | `game_individual_training_read` and `game_individual_training_set` on `TeamIndividualTrainingTool` (Resumo tab) read and set in-possession role, out-of-possession role, additional focus and intensity per player (proven live 2026-12-02 on Héctor Herrera) `TeamIndividualTrainingTool` opens by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. |
| Mentoring groups | done | `game_mentoring_manage` opens `MentoringCard` (`TrainingScreen` → Orientar), reads mentoring groups and assigns them via `ask_assistant: true` (proven live 2026-12-02) `MentoringCard` opens by `SelectSubtabEvent` ([#50](https://github.com/27mfp/fm-scoutr/issues/50)), proven in Portuguese and English on 2026-12-03. |
| Choose the training date explicitly | missing | Existing tool edits slots from an open card or the first available session. |
| Manage full training schedules | missing | Existing tool changes individual slots. |
| Create an empty mentoring group | done | `game_mentoring_manage` with `create_empty_group`, confirmed by a second read in the isolated game. |
| Delete a named mentoring group | done | `game_mentoring_manage` with `delete_group`, confirmed absent in the isolated game. |
| Edit mentoring membership manually | missing | Add, remove and move specific players between groups. |

## Further live inventory

Inspect the match controls (pause, speed, highlights, tactical controls), medical decisions,
coach assignments, new positions and traits, national teams, secondary teams and multiple
managers, and additional promises, board and career actions. Add separately testable rows for
supported actions once observed.

## Outside the score: offline MCP

| Capability | Tools |
|---|---|
| Discover and page through native save tables | `save_tables_list`, `save_table_read` |
| Import and query catalog snapshots | `save_catalog_import`, `save_catalog_list`, `save_catalog_tables`, `save_catalog_table_read` |
| Compare snapshots | `save_catalog_compare` |
| Create, list and restore backups | `save_backup_create`, `save_backup_list`, `save_backup_restore` |
| Patch player fields, apply presets and undo | `save_presets_list`, `save_patch`, `save_bulk`, `save_undo` |

## Outside the score: the save files

The percentage above tracks the manager capability checklist. The save side is tracked in `roadmap.md` and `tables.md`:

- **Reading:** all 32 tables decoded, compared with `fmsave` on every test save.
- **Editing:** fixed-width player fields, presets and undo (`fm patch`, `fm bulk`, `fm undo`, the
  window's editor). Variable-length edits (names, contracts, transfers between clubs) are missing.
- **Window:** catalog, players, clubs, staff, comparison, backups and the editor.

## Outside the score: generic tools

`game_ui_tree`, `game_ui_find`, `game_ui_press` and `game_ui_set_value` press and read any game
control, so every row above can be done by hand through them. A row counts only when a tool does
it on its own. `game_event_log` and the `game_debug_*` tools are instruments for finding how a
screen works. `game_event_log` also records UI events and binding writes when requested
([#50](https://github.com/27mfp/fm-scoutr/issues/50)). Live on 2026-12-03, the Agenda subtab
emitted `SelectSubtabEvent` and a dropdown in the holiday draft wrote
`ReturnDateDropdownSelectedOption`. The draft was cancelled. Twenty-three Club, Squad, Recruitment and Training panels (club vision, facilities, affiliates, supporters, dynamics, promises, captains, medical, internationals, discipline, youth candidates, transfer activity, history and clauses, recruitment focus, scout assignments, scouting range, scout priorities, shortlist, squad planner, training intensity, mentoring, individual training) now open by `SelectSubtabEvent` with the club's id from the screen's tab list, before any label navigation (`crates/fm-mcp/src/game/secondary_tabs.rs`). Each was proven live in Portuguese and English on 2026-12-03. `desktop_*` is the fallback driver.
