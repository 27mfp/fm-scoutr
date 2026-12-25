//! The tool schemas: the contract a client reads instead of the source.

use serde_json::{Value, json};

fn tool(name: &'static str, description: &'static str, properties: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": [],
            "additionalProperties": false,
        },
    })
}

fn tool_requiring(
    name: &'static str,
    description: &'static str,
    properties: Value,
    required: Value,
) -> Value {
    let mut tool = tool(name, description, properties);
    tool["inputSchema"]["required"] = required;
    tool
}

/// The `window` property every screen tool shares.
fn window_property() -> Value {
    json!({
        "type": "string", "default": "Football Manager",
        "description": "Substring of the window title; it must match exactly one window."
    })
}

/// Every tool this server advertises, in the order the registry lists them.
///
/// Each property names its type, range and meaning; enums list every accepted value,
/// and `required` holds only what a call cannot omit.
pub fn list() -> Vec<Value> {
    vec![
        // cycle
        tool(
            "game_continue",
            "Advance the running game by pressing Continue, stopping at the next event as the game \
             itself does. Returns the stoppage that ended the advance.",
            json!({
                "times": {
                    "type": "integer", "minimum": 1, "maximum": 20, "default": 1,
                    "description": "How many consecutive Continue actions to perform before returning; 1 stops at the next event. The run stops earlier wherever the game's own flow stops, and a repeat only starts from a CanContinue state."
                },
                "stop_on_match_day": {
                    "type": "boolean", "default": true,
                    "description": "Stop when a match involving the managed club is due instead of continuing past it."
                }
            }),
        ),
        tool(
            "game_set_pieces_manage",
            "Open OnThePitchSetPiecesTool (Bolas Paradas) to read or customize set pieces: \
             set_piece_type (Cantos, or a type inside the Livres or Lançamentos folder, e.g. \
             Largo or \"Lançamentos / Terço central\"; read back), scenario \
             (attacking/defending), delivery (inswinging/outswinging) and aim_for (Misto/Mixed, \
             Curto/Short, 1º Poste/Near Post, 2º Poste/Far Post, Centro/Centre).",
            json!({
                "set_piece_type": {"type": "string", "description": "Optional: a type of the set-piece type menu: Cantos / Corners, or a type inside the Livres / Free Kicks or Lançamentos / Throw-Ins folder (Largo / Wide, Terço central / Middle Third), alone or as \"Folder / Type\". A folder alone or an unknown type returns every option."},
                "scenario": {"type": "string", "enum": ["attacking", "defending", "ofensivo", "defensivo"], "description": "Optional scenario (attacking/defending or ofensivo/defensivo)."},
                "delivery": {"type": "string", "enum": ["inswinging", "outswinging", "in", "out", "dentro", "fora"], "description": "Optional corner delivery (inswinging/outswinging or dentro/fora)."},
                "aim_for": {"type": "string", "description": "Optional aim target (Misto, Curto, 1º Poste, 2º Poste, Centro / Mixed, Short, Near Post, Far Post, Centre)."}
            }),
        ),
        tool(
            "game_penalties_manage",
            "Open OnThePitchPenaltiesTool (Tactics -> Penáltis), read the ranked penalty takers \
             list, and optionally reorder or remove a taker (`move_up`, `move_down`, `remove`) or \
             add one (`add`). `add` selects the player's row in the squad list beside the takers \
             and, with `apply: true`, presses its add button and reads the takers back until \
             they list the player, who joins at the bottom. A preview reports whether the add \
             button is enabled and adds nothing; the row stays selected, since the game cannot \
             clear a selection. A player who is already a taker is refused; `remove` takes an \
             added taker out again.",
            json!({
                "player": {"type": "string", "description": "Optional player: a substring of a taker's name to reorder or remove, or the full name (as the squad list shows it) to add."},
                "action": {"type": "string", "description": "Optional action on `player`: add, move_up, move_down, or remove."}
            }),
        ),
        tool(
            "game_set_piece_takers_manage",
            "Open SetPieceTakerPopupCard (from Bolas Paradas -> taker button), optionally switch \
             `set_piece_type`, read left-foot and right-foot ranked takers, and optionally reorder \
             or remove a taker (`move_up`, `move_down`, `remove`) or add one (`add`). `add` needs \
             `side` (left, right or both): it selects the player's row in the popup's squad list \
             and, with `apply: true`, presses that side's add button and reads the takers back \
             until the side lists the player, who joins at the bottom. A preview reports \
             whether the button is enabled and adds nothing; the row stays selected, since the \
             game cannot clear a selection. A player already on that side is refused, and so is \
             an add when the popup does not show the type asked for. Takers belong to the type \
             shown: Livres is a folder of types (Largo, Longo…), opened to find the type named; \
             every call reopens the popup on the Bolas Paradas screen's type, on the attacking \
             side; throw-in types show no takers and are refused; an unknown type closes the menu and is refused with the \
             types it offers. `remove` with `side` takes an added taker out again. Refused while a staff \
             member is responsible for set pieces, or while the set-piece wizard is open; \
             game_set_pieces_setup takes control and walks the wizard.",
            json!({
                "set_piece_type": {"type": "string", "description": "Optional set piece type as the type menu words it: Cantos, or a type inside a folder, alone or after it (Largo, or Livres / Largo). Chosen on the Bolas Paradas screen with the popup closed, then the popup is reopened on it; without it the screen's type is used. Throw-in types and the defending scenario show no takers and are refused."},
                "side": {"type": "string", "description": "Foot list: left or right; for add, left, right or both (required)."},
                "player": {"type": "string", "description": "Optional player: a substring of a taker's name to reorder or remove, or the full name (as the squad list shows it) to add."},
                "action": {"type": "string", "description": "Optional action on `player`: add, move_up, move_down, or remove."}
            }),
        ),
        tool(
            "game_match_play",
            "Play the match due today through the game's own screens, without a click, resuming \
             from whatever match-day stage is on screen: fixtures, tactics, team selection (quick \
             pick), then, by default, the team selection's own instant result, which simulates \
             the match in seconds without opening any match screen. With mode watch or until \
             team_talk it walks the start confirmation, loading, team news, the team talk \
             (skipped) and the lineup cutscene to the match screen instead; a run resumed on the \
             match screen asks for the instant result there. Every step is confirmed by a read; \
             an error names the step. Returns the stages done, the score, opponent, venue and \
             outcome when found, and the final flow state. Refuses when no match-day screen is \
             open: use game_continue to reach the fixtures first.",
            json!({
                "quick_pick": {
                    "type": "string", "enum": ["if_empty", "always", "never"], "default": "if_empty",
                    "description": "The game's quick pick on the team selection screen: when the eleven are not all filled, always, or never."
                },
                "team_talk": {
                    "type": "string", "default": "skip",
                    "description": "What to do with the team talk; only skip is supported: the talk's statements do not show to the bridge. until team_talk stops there to read the groups and the players' reactions."
                },
                "mode": {
                    "type": "string", "enum": ["instant_result", "watch"], "default": "instant_result",
                    "description": "instant_result simulates the match; watch stops once the match screen is up and reports its clock and score."
                },
                "until": {
                    "type": "string", "enum": ["result", "team_selection", "team_talk"], "default": "result",
                    "description": "team_selection stops on the team selection screen, before the quick pick, so the lineup can be edited; team_talk stops on the team talk and lists its choices. Call again to go on."
                },
                "match_plan": {
                    "oneOf": [{"type": "string"}, {"type": "integer", "minimum": 0}],
                    "description": "Optional Instant Result match plan for MatchPlanPresetDropdown on InstantResultPanel: a 0-based index, exact/substring label (e.g. \"Jogar para ganhar\", \"Tentar uma vitória reforçada\", \"Jogar fechado e contra-atacar\"), or alias (none, play_for_draw, settle_for_draw, play_for_win, big_win, counter, leave_late, weather_the_storm, strangle). Omit to keep the current plan."
                }
            }),
        ),
        tool(
            "game_team_talk",
            "Read or deliver a team talk on TeamTalkPanel (pre-match, half-time or full-time). \
             Omit `statement` to read groups, statements (with assistant_recommended flag) and \
             current player reactions; pass `statement` (1-based index or substring) and optionally \
             `group` (e.g. Plantel, Defesas, Médios, Avançados) to deliver the talk, or \
             `hand_over: true` to hand over to the assistant.",
            json!({
                "group": {
                    "type": "string",
                    "description": "Optional target group (e.g. Plantel, Defesas, Médios, Avançados, Individual)."
                },
                "statement": {
                    "description": "Optional 1-based statement index (integer) or substring (string) to deliver."
                },
                "hand_over": {
                    "type": "boolean",
                    "default": false,
                    "description": "When true, hand the team talk over to the assistant (Passar para)."
                }
            }),
        ),
        tool(
            "game_match_sub",
            "During a live match (OverviewPrototype / MatchTactics), read the live lineup and \
             bench (when `out` and `in` are omitted), or substitute starting player/slot `out` \
             for bench player `in` and confirm the change with `apply: true`. A preview stages it in the tactics panel.",
            json!({
                "out": {
                    "type": "string",
                    "description": "Starting XI player name or slot (e.g. Foster, PL (C)) to take off."
                },
                "in": {
                    "type": "string",
                    "description": "Bench player name (e.g. Duncan McGuire) to bring on."
                }
            }),
        ),
        tool(
            "game_match_tactics",
            "During a live match (OverviewPrototype / MatchTactics), read the current mentality \
             (when `mentality` and `tactic_slot` are omitted), or change mentality (e.g. \
             Equilibrada, Positiva, Atacar, Balanced, Positive, Attacking) and/or switch active \
             tactic slot (1..=3), and confirm the change with `apply: true`. A preview stages it in the tactics panel.",
            json!({
                "mentality": {
                    "type": "string",
                    "description": "Target mentality (Portuguese or English, e.g. Atacar, Positiva, Equilibrada, Cautelosa, Attacking, Positive, Balanced)."
                },
                "tactic_slot": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 3,
                    "description": "Optional tactic slot 1..=3 in tactics-picker."
                }
            }),
        ),
        tool(
            "game_press_conference",
            "Attend and answer a live press conference on PressConferenceCard (opened via \
             game_inbox_open_action with \"Ir à Conferência de Imprensa\"). Omit `choices` and \
             `auto` to read the current journalist question and all answer options; pass \
             `choices` (1-based indices or substrings), `auto: true` to answer every question \
             until the end and leave, or `leave: true` to walk out immediately.",
            json!({
                "choices": {
                    "type": "array",
                    "description": "Optional ordered list of answers (1-based integer index or substring)."
                },
                "auto": {
                    "type": "boolean",
                    "default": false,
                    "description": "When true, automatically answer every question with option 1 until the conference finishes."
                },
                "leave": {
                    "type": "boolean",
                    "default": false,
                    "description": "When true, press Sair da Conferência immediately."
                }
            }),
        ),
        tool(
            "game_advance",
            "Play the career forward without a click: press Continue, clear the inbox on the way \
             (send the assistant to each press conference, then mark the rest read) and stop where the game needs a decision this tool does not take: a new \
             message with options to choose (an injury treatment, an offer, a player asking to \
             talk), a message that needs a screen, a match day (Fixtures, Tactics, SubmitTeam), \
             an unknown state, or the press limit. It never chooses for the manager: a decision \
             comes back as the blocker with its options and every other decision of the run in \
             decisions; weigh it against the player and the club or ask the user, answer it \
             (game_inbox_respond, game_trade_offer), then call again. Returns the log of every \
             step, the final flow_state, the blocker, and a next_step naming the tool to call \
             (game_inbox_respond, game_trade_offer, game_inbox_open_action, game_meeting, \
             game_tactic_create, game_set_pieces_setup, game_match_play).",
            json!({
                "days_or_times": {
                    "type": "integer", "minimum": 1, "maximum": 50, "default": 10,
                    "description": "The most Continue presses to make; the run stops earlier wherever the game needs a decision."
                },
                "answer": {
                    "type": "string", "enum": ["press_conference", "none"], "default": "press_conference",
                    "description": "press_conference sends the assistant to each press conference, before or after a match (its one silent option, \"Enviar Adjunto\"), and answers nothing else; none sends nobody to a press conference, so those stop the run as a blocker too; with either value a message with options is a decision that stops the run, and the rest are only marked read."
                }
            }),
        ),
        tool(
            "game_inbox_open_action",
            "Open one message in the inbox screen and press one of its action buttons, the ones a \
             silent answer cannot reach (they open a screen: a team meeting, the tactics wizard, \
             the set-piece wizard, a suggested team). Without action it presses the only one, or \
             lists them and presses nothing. When the press asks for confirmation (\"Tem a \
             certeza…\"), it returns the question and answers according to dialog_accept. \
             Returns the open panels after the press and the tool to call next.",
            json!({
                "index": {"type": "integer", "minimum": 0, "description": "The message's index from game_inbox_list; left out, the first unread message, else the first waiting for an answer."},
                "action": {"type": "string", "description": "The action button or dropdown label as the game shows it, matched ignoring case; a label the message does not offer is refused with the options."},
                "choice": {"type": "string", "description": "When the chosen inbox action is a dropdown (e.g. pre-season start date), the dropdown option label (or 0-based index) to select; omitted, lists dropdown_choices."},
                "dialog_accept": {"type": "boolean", "default": true, "description": "How to answer a confirmation dialog the press opens: true (the default) presses its primary button, false its secondary one."}
            }),
        ),
        tool(
            "game_inbox_view",
            "Open one message in the inbox screen and read it as the screen shows it: the sender, \
             the body and every text of its attachments in screen order (a match analysis with \
             xG and key findings, a scouting list, a report), and the staff advice cards it \
             carries, each item numbered with its subject, advice and action. Opening the message \
             marks it read; nothing is pressed in it. complete is false when an attachment held \
             more texts than one read returns.",
            json!({
                "index": {"type": "integer", "minimum": 0, "description": "The message's index from game_inbox_list; left out, the first unread message, else the first waiting for an answer."}
            }),
        ),
        tool(
            "game_advice_apply",
            "Take the actions of chosen staff advice items of one message (a coach's training \
             advice: individual training, a player trait to train, a coaching task; the \
             assistant's tactical advice for the next match; a director's recruitment focus or \
             coaching course), pressing \
             each item's action button and confirming it by the row's actioned text. Only \
             actions that apply at once are pressed; one that would open a screen is skipped \
             and reported. An action that opens a screen when pressed (approaching a staff member \
             opens the contract negotiation) stops the run and is reported as opened, with the \
             panel. Returns one result per item: applied, already_done, skipped, opened or \
             not_found.",
            json!({
                "index": {"type": "integer", "minimum": 0, "description": "The message's index from game_inbox_list."},
                "items": {
                    "type": ["array", "string"], "items": {"type": "integer", "minimum": 0},
                    "description": "Item numbers as game_inbox_view lists them, or \"all\" for every item still to be acted on."
                }
            }),
        ),
        tool(
            "game_recruitment_read",
            "Open the recruitment screen and read it: the budget and scouting tiles, the \
             transfer window, and every scout report row (name, age, nation, club, division, \
             positions, role, value range in euros, grade, recommendation, status flags), \
             scrolling the virtualised table.",
            json!({}),
        ),
        tool(
            "game_scouting_read",
            "Read the club's live scouting setup from RecruitmentScreen -> Observação: active \
             recruitment focuses (section: focuses), active scout assignments and scout roster \
             (section: assignments), scouting range packages and remaining budget (section: range), \
             or scout priorities (section: priorities). Read-only.",
            json!({
                "scout": {"type": "string", "minLength": 1, "description": "Optional exact scout name for priorities. Uses the current filter when omitted."},
                "section": {
                    "type": "string",
                    "enum": ["focuses", "assignments", "range", "priorities"],
                    "default": "focuses",
                    "description": "Which scouting sub-screen to read (default focuses)."
                }
            }),
        ),
        tool_requiring(
            "game_scouting_focus_manage",
            "Create a new recruitment focus through RecruitmentFocusDialogStepOne (action: create, \
             with optional name, positions like [\"ST\", \"AMC\"], and priority: top|standard|ongoing), \
             complete/archive an active focus (action: complete, by name or 0-based index), permanently \
             delete a focus across all scouts via RecruitmentScoutAssignmentsCard (action: delete, by \
             name or index, optional scout filter; sends EventFmxRecruitmentFocusRemove after modal), \
             rename one (action: edit), or add or take off one scout (action: assign_scout | \
             unassign_scout, with index and scout); the focus keeps its other scouts, and the \
             saved focus is read back from a reopened editor. apply: false (default) previews \
             delete/assign_scout/unassign_scout without modifying saved assignments.",
            json!({
                "action": {
                    "type": "string",
                    "enum": ["create", "complete", "delete", "edit", "assign_scout", "unassign_scout"],
                    "description": "Create, complete/archive, permanently delete, rename an active focus, or assign/unassign one of its scouts."
                },
                "scout": {
                    "type": "string", "description": "Scout name for assign_scout/unassign_scout (required) or delete (optional filter on RecruitmentScoutAssignmentsCard), case-insensitive."
                },
                "new_name": {
                    "type": "string", "description": "New focus name for edit. Requires index."
                },
                "name": {
                    "type": "string",
                    "description": "Focus name (for create, max 25 chars; for complete/delete, case-insensitive match)."
                },
                "positions": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Optional position slot codes for create (e.g. GK, DC, DL, DR, DMC, MC, AMC, AML, AMR, ST)."
                },
                "priority": {
                    "type": "string",
                    "enum": ["top", "standard", "ongoing"],
                    "description": "Optional priority level for create."
                },
                "index": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "0-based active focus index from game_scouting_read: optional for complete/delete, required for edit, assign_scout and unassign_scout."
                }
            }),
            json!(["action"]),
        ),
        tool_requiring(
            "game_scouting_manage",
            "Change the club's scouting on RecruitmentScreen -> Observação. section range: choose \
             the scouting range package at index (from game_scouting_read section range); the \
             game asks to confirm the cost, and apply: false answers No, leaving the range as \
             it was. section priorities: move_up, move_down, prioritise (first in the list) or \
             cancel (stop scouting) one player, by name, in the every-scout list (the scout filter \
             is reset to every scout first); apply: false checks the action and sends no game \
             event. Each write is read back.",
            json!({
                "section": {"type": "string", "enum": ["range", "priorities"], "description": "range: the scouting range package; priorities: the scout priorities list."},
                "index": {"type": "integer", "minimum": 0, "description": "Range package index, for section range."},
                "action": {"type": "string", "enum": ["move_up", "move_down", "prioritise", "cancel"], "description": "For section priorities."},
                "player": {"type": "string", "description": "Player name from the priorities read, for section priorities (case-insensitive)."}
            }),
            json!(["section"]),
        ),
        tool(
            "game_shortlist_read",
            "Open RecruitmentScreen -> Mais -> Listas Preferenciais (RecruitmentShortlistTool) and \
             read the active shortlist name, count and every player row (name, age, nation, club, \
             position, role, interest, estimated value, scout recommendation). Read-only.",
            json!({}),
        ),
        tool(
            "game_agent_offers_read",
            "Open RecruitmentAgentOffersCard (RecruitmentScreen -> TransferRoom -> Agent Offers / \
             Ofertas de agentes) and list all live agent/intermediary player offers (player, \
             position, club, rating, estimated value, estimated wage, status, scouting knowledge). \
             Read-only and fog-of-war safe.",
            json!({}),
        ),
        tool(
            "game_agent_offers_manage",
            "Dismiss one agent/intermediary offer (by player name or 0-based index from \
             game_agent_offers_read) or dismiss_all on RecruitmentAgentOffersCard. Dry-run by \
             default (apply: false previews without mutating).",
            json!({
                "action": {
                    "type": "string",
                    "enum": ["dismiss", "dismiss_all"],
                    "description": "dismiss: discard one offer by player or index (default); dismiss_all: press Discard All."
                },
                "player": {
                    "type": "string",
                    "description": "Player name to dismiss (case-insensitive substring match)."
                },
                "index": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "0-based offer index from game_agent_offers_read."
                }
            }),
        ),
        tool(
            "game_transferroom_read",
            "Read TransferRoom Out (TransferRoomOutTool: outgoing transfer/loan opportunities and \
             activity from interested clubs) or TransferRoom In (TransferRoomInTool: incoming \
             requirements and responses). Supports optional position/division filtering and \
             virtualised table scrolling. Fog-of-war safe and read-only.",
            json!({
                "section": {
                    "type": "string",
                    "enum": ["out", "in"],
                    "default": "out",
                    "description": "TransferRoom direction: out (Saídas TransferRoom: club demands for your players) or in (Entradas TransferRoom: your club's requirements and responses)."
                },
                "tab": {
                    "type": "string",
                    "enum": ["opportunities", "activity", "requirements", "responses"],
                    "description": "Optional top tab: opportunities (default) or activity for section out; requirements (default) or responses for section in."
                },
                "kind": {
                    "type": "string",
                    "enum": ["transfer", "loan"],
                    "default": "transfer",
                    "description": "Sub-tab: transfer (default) or loan."
                },
                "position": {
                    "type": "string",
                    "description": "Optional position/role filter for section out (e.g. \"GK\", \"DC\", \"FB\", \"DM\", \"MC\", \"AM\", \"ST\", or a localized substring)."
                },
                "division": {
                    "type": "string",
                    "description": "Optional division substring filter for section out (e.g. \"Liga Portugal\")."
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 100,
                    "default": 50,
                    "description": "Maximum number of rows to return (1..=100, default 50)."
                }
            }),
        ),
        tool_requiring(
            "game_intermediary_manage",
            "List available intermediaries for selling an own squad player (action: \"list\"), preview selecting one (action: \"hire\", apply: false, closing HireAnIntermediaryCard via CancelButton), or hire the selected intermediary (action: \"hire\", apply: true, confirming via ConfirmButton with independent read-back) in English or Portuguese.",
            json!({
                "player": {
                    "type": "string",
                    "description": "Own squad player name."
                },
                "action": {
                    "type": "string",
                    "enum": ["list", "hire"],
                    "description": "Operation to perform (default: \"list\")."
                },
                "index": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "For hire: 0-based index of the intermediary offer returned by list."
                },
                "agent": {
                    "type": "string",
                    "description": "For hire: case-insensitive agent name substring alternative to index."
                }
            }),
            json!(["player"]),
        ),
        tool(
            "game_dof_target_manage",
            "Read Director of Football transfer activity and offered DoF player actions (action: \"read\", read-only), add/remove a player as a DoF transfer target via RecruitmentDofTransferTargetCard (action: \"add\" / \"remove\", with optional transfer_type, playing_time, priority), or delegate an own player's contract renewal to the Director of Football (action: \"delegate_contract\") in English or Portuguese. apply defaults to false (dry-run preview & clean card close); pass apply: true to submit with independent read-back verification.",
            json!({
                "action": {
                    "type": "string",
                    "enum": ["read", "add", "remove", "delegate_contract"],
                    "description": "Operation to perform (default: \"read\")."
                },
                "player": {
                    "type": "string",
                    "description": "Player name (optional for read; required for add, remove, delegate_contract)."
                },
                "transfer_type": {
                    "type": "string",
                    "enum": ["transfer", "loan"],
                    "description": "For add: target transfer type (default: \"transfer\")."
                },
                "playing_time": {
                    "type": "string",
                    "description": "For add: optional Agreed Playing Time dropdown option."
                },
                "priority": {
                    "type": "string",
                    "description": "For add: optional Priority dropdown option (e.g. \"Top Target\", \"High\", \"Normal\")."
                }
            }),
        ),
        tool(
            "game_transferroom_manage",
            "Create, edit, or delete TransferRoom In club requirements on TransferRoomInTool / TransferRoomAdvertCard. Defaults to dry-run preview (apply: false), validating and closing the card cleanly without submitting. With apply: true, submits or deletes the requirement and confirms the updated count via independent read-back.",
            json!({
                "action": {
                    "type": "string",
                    "enum": ["create", "edit", "delete"],
                    "description": "Requirement operation: create, edit, or delete."
                },
                "kind": {
                    "type": "string",
                    "enum": ["transfer", "loan"],
                    "default": "transfer",
                    "description": "Sub-tab to target for edit/delete (transfer or loan)."
                },
                "index": {
                    "type": "integer",
                    "minimum": 0,
                    "default": 0,
                    "description": "0-based requirement row index for edit or delete."
                },
                "position": {
                    "type": "string",
                    "description": "In-possession pitch position (required for create): GK, DR, DC, DL, WBR, DMC, WBL, MR, MC, ML, AMR, AMC, AML, ST (or EN/PT aliases)."
                },
                "oop_position": {
                    "type": "string",
                    "description": "Optional out-of-possession pitch position (same 14 codes)."
                },
                "transfer_type": {
                    "type": "string",
                    "enum": ["transfer", "loan", "both"],
                    "description": "Optional transfer type radio choice (transfer, loan, or both)."
                },
                "role_in_possession": {
                    "type": "string",
                    "description": "Optional in-possession role label (from the card's IP role dropdown)."
                },
                "role_out_of_possession": {
                    "type": "string",
                    "description": "Optional out-of-possession role label (from the card's OOP role dropdown)."
                },
                "min_age": {
                    "type": "integer",
                    "minimum": 15,
                    "maximum": 50,
                    "description": "Optional minimum age dropdown value."
                },
                "max_age": {
                    "type": "integer",
                    "minimum": 15,
                    "maximum": 50,
                    "description": "Optional maximum age dropdown value."
                },
                "playing_time": {
                    "type": "string",
                    "description": "Optional agreed playing time dropdown label."
                }
            }),
        ),
        tool(
            "game_scout_reports_read",
            "Open RecruitmentPlayerRecommendationsCard (Relatórios de olheiros / Scout \
             Recommendations), scroll its virtualised recommendations table, and return fog-of-war \
             safe scouted player recommendations (name, age, nationality, club, division, position, \
             role, estimated_value, recommendation 1..20, recommendation_label, status) with optional \
             filters. Read-only.",
            json!({
                "min_recommendation": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 20,
                    "description": "Optional minimum scout recommendation grade (1..=20)."
                },
                "position": {
                    "type": "string",
                    "description": "Optional position or role filter (e.g. \"GK\", \"DC\", \"FB\", \"DM\", \"MC\", \"AM\", \"ST\", or a localized substring)."
                },
                "min_age": {
                    "type": "integer",
                    "minimum": 14,
                    "maximum": 60,
                    "description": "Optional minimum player age (inclusive)."
                },
                "max_age": {
                    "type": "integer",
                    "minimum": 14,
                    "maximum": 60,
                    "description": "Optional maximum player age (inclusive)."
                },
                "name": {
                    "type": "string",
                    "description": "Optional case-insensitive player name substring filter."
                },
                "club": {
                    "type": "string",
                    "description": "Optional case-insensitive club name substring filter."
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 100,
                    "default": 30,
                    "description": "Maximum number of recommended players to return (1..=100, default 30)."
                }
            }),
        ),
        tool(
            "game_loans_read",
            "Open SquadLoansCard (PLANTEL -> Empréstimos / Squad -> Loans) and read either the \
             loaned-out players table (section: \"loans\", default: player, club, status, progress, \
             loan_end, happiness, appearances, assists, goals, form, average_rating) or loan \
             suggestions (section: \"suggestions\"). Fog-of-war safe and read-only.",
            json!({
                "section": {
                    "type": "string",
                    "enum": ["loans", "suggestions"],
                    "default": "loans",
                    "description": "Tab to read: loans (default, Jogadores emprestados) or suggestions (Sugestões)."
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 100,
                    "default": 50,
                    "description": "Maximum number of loaned players to return (1..=100, default 50)."
                }
            }),
        ),
        tool(
            "game_feedback_read",
            "Open FeedbackCard (Club / Tactics -> Feedback) and read Board or Supporters feedback \
             across any of the 5 sections: overall (Desempenho Global: grade, summary, area \
             breakdown, highlights & criticisms), recruitment (signings feedback), match (recent \
             match reactions), tactics (formation, build-up, entertainment, attacking, defending), \
             or squad (manager support & dressing room atmosphere). Fog-of-war safe and read-only.",
            json!({
                "section": {
                    "type": "string",
                    "enum": ["overall", "recruitment", "match", "tactics", "squad"],
                    "default": "overall",
                    "description": "Feedback tab to read: overall (default), recruitment, match, tactics or squad."
                },
                "audience": {
                    "type": "string",
                    "enum": ["board", "supporters"],
                    "default": "board",
                    "description": "Audience toggle: board (default, Membros da Direcção) or supporters (Adeptos)."
                }
            }),
        ),
        tool(
            "game_player_search",
            "Open PlayerSearchReport (RecruitmentScreen -> Player Database / Base de dados de \
             Jogadores), optionally clear active filters and apply a built-in Quick Filter \
             (free_agents/expired_contract, loan_listed, transfer_listed, expiring_contract, \
             unhappy, goalkeepers, defenders, midfielders, forwards, all), scroll the virtualised \
             player table, and optionally combine client-side filters (position, min_age, max_age, \
             max_wage, min_recommendation, name) over fog-of-war-safe rows. Read-only.",
            json!({
                "quick_filter": {
                    "type": "string",
                    "description": "Optional built-in Quick Filter: transfer_listed, loan_listed, free_agents (expired_contract), expiring_contract, no_work_permit, homegrown, eu, non_eu, unhappy, two_footed, goalkeepers, defenders, midfielders, forwards, all."
                },
                "clear": {
                    "type": "boolean",
                    "description": "Clear active filters first (defaults to true when quick_filter is provided, false otherwise)."
                },
                "position": {
                    "type": "string",
                    "description": "Optional position/role filter (e.g. \"GK\", \"DC\"/\"CB\", \"DL\"/\"DR\"/\"FB\", \"DM\", \"MC\"/\"CM\", \"AM\"/\"W\", \"ST\"/\"CF\", or a localized role/position substring like \"Central\" or \"Extremo\")."
                },
                "min_age": {
                    "type": "integer",
                    "minimum": 14,
                    "maximum": 60,
                    "description": "Optional minimum player age (inclusive)."
                },
                "max_age": {
                    "type": "integer",
                    "minimum": 14,
                    "maximum": 60,
                    "description": "Optional maximum player age (inclusive)."
                },
                "max_wage": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "Optional maximum estimated weekly wage in currency units (matches players whose lower wage bound is <= max_wage)."
                },
                "min_recommendation": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 20,
                    "description": "Optional minimum scout recommendation grade (1..=20)."
                },
                "name": {
                    "type": "string",
                    "description": "Optional case-insensitive player name substring."
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 100,
                    "description": "Maximum matching player rows to return (default 25)."
                }
            }),
        ),
        tool_requiring(
            "game_player_search_filter",
            "Save, load, reset or delete a Player database filter scope through the game's native \
             events. Requires PlayerSearchReport open (call game_player_search first). Dry-run \
             (apply: false) reports the events without sending; apply: true dispatches \
             EventFmxSearchSetName/EventFmxFilterStore* for save, EventFmxFilterRestore* for \
             load, EventFmxSearchReset for reset and EventFmxResetFilter for delete. Returns \
             dispatch receipts and the edit-search label read back; inspect the Player database to verify the saved filter name or rows.",
            json!({
                "action": {"type": "string", "enum": ["save", "load", "reset", "delete"], "description": "Saved filter operation."},
                "scope": {"type": "string", "enum": ["filter", "attributes", "conditions"], "default": "filter", "description": "Filter scope for save/load."},
                "name": {"type": "string", "description": "Saved filter name; required for save/load, optional for reset/delete."}
            }),
            json!(["action"]),
        ),
        tool_requiring(
            "game_shortlist_manage",
            "Add, move, or remove one player (`player`) or a batch of 1–25 distinct players \
             (`players`) on the club's shortlists via PlayerReport -> Transfer / Transferência. \
             Pass either `player` or `players`, not both. When multiple shortlists exist, pass \
             `shortlist` to pick the target list for `add` or `remove`, and pass `shortlist` as \
             the destination list for `action: \"move\"` (Move To Shortlist / Mover Para Lista \
             Preferencial). For batch calls, preview with `apply: false` to obtain `planned_count`, \
             then call with `apply: true` and `expect: planned_count`.",
            json!({
                "player": {
                    "type": "string",
                    "minLength": 1,
                    "description": "Single player name as the game shows it (full or short). Pass either `player` or `players`, not both."
                },
                "players": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": 25,
                    "items": {"type": "string", "minLength": 1},
                    "description": "Batch of 1–25 distinct player names to process in sequence. Pass either `player` or `players`, not both. Preview with apply: false to get planned_count, then pass apply: true and expect: planned_count."
                },
                "action": {
                    "type": "string",
                    "enum": ["add", "remove", "move"],
                    "default": "add",
                    "description": "Whether to add the player(s) to, remove them from, or move them to a shortlist."
                },
                "shortlist": {
                    "type": "string",
                    "description": "Target shortlist name (required for action=move; required for action=add or action=remove when multiple shortlists are listed in the Transfer submenu; omit when only a single unnamed shortlist exists)."
                },
                "duration": {
                    "type": "string",
                    "default": "indefinitely",
                    "description": "For action=add or action=move, shortlist duration (e.g. indefinitely, 1 month, 3 months, 6 months, 1 year, or exact localized label)."
                }
            }),
            json!([]),
        ),
        tool(
            "game_squad_planner_read",
            "Open RecruitmentSquadPlannerReport (RecruitmentScreen -> Planeador -> Planificador do \
             Plantel), optionally switch season (current/next/following), read every pitch position \
             and its ability rating, and when `position` is given (e.g. GR, PL (C), M (C)), click \
             it to read the ranked players list. Read-only.",
            json!({
                "season": {
                    "type": "string",
                    "enum": ["current", "next", "following"],
                    "default": "current",
                    "description": "Which planner season tab to read (default current)."
                },
                "position": {
                    "type": "string",
                    "description": "Optional position label (e.g. GR, D (C), M (C), PL (C)) to inspect ranked players."
                }
            }),
        ),
        tool_requiring(
            "game_squad_planner_edit",
            "Open RecruitmentSquadPlannerReport for `season` and `position`, and add, reorder or remove a player in that position's depth chart.",
            json!({
                "season": {"type": "string", "enum": ["current", "next", "following"], "description": "Optional season tab: current (default), next, or following."},
                "position": {"type": "string", "description": "Position label (e.g. GR, D (C), PL (C))."},
                "player": {"type": "string", "description": "Exact player name for add, or a substring for an existing ranked player."},
                "action": {"type": "string", "enum": ["add", "move_up", "move_down", "remove"], "description": "Action to perform on the player's row."},
                "add_branch": {"type": "array", "maxItems": 4,
                    "items": {"type": "integer", "minimum": 0, "maximum": 49},
                    "description": "Zero-based submenu row indices in the Add Player menu. A call with a partial branch lists the next available options."}
            }),
            json!(["position", "player", "action"]),
        ),
        tool(
            "game_player_read",
            "Open a player's report by name (an open report, a name link on screen, a scout \
             report row, the player database or the club's first-team squad) and read it: positions, roles, attributes by section, feet, height, \
             reputation, personality and traits.",
            json!({
                "name": {"type": "string", "description": "The player's name as the game shows it, full (\"Oliver Larraz\") or short (\"O. Larraz\")."}
            }),
        ),
        tool(
            "game_transfer_offer",
            "Open a player's transfer offer from the report's transfer menu, shape it and send \
             it: a fee, or the director of football's suggested terms, as a transfer or a loan. \
             Returns the director's advice, the terms, the costs, the budgets, the player's \
             transfer status and the answer to the submission. With apply: false the card is \
             read and left without sending. A transfer can also carry additional fees \
             (instalments, appearance and goal bonuses) and clauses (sell-on percentages, \
             buy-back price and others); each is added or updated, set and read back. A loan \
             sets its terms (loan_terms: monthly fees, wage shares, duration), adds or sets loan \
             clauses (agreed playing time, preferred position and role, bonuses) and adds or \
             removes loan options (cup games, recall…), each read back. apply: false undoes \
             every edit, the switch to a loan included, before the card is left, and an edit \
             that fails is undone the same way.",
            json!({
                "name": {"type": "string", "description": "The player's name as the game shows it."},
                "fee": {"type": "integer", "minimum": 0, "description": "The transfer fee in euros, set on the offer's fee field and confirmed by the amount shown; not with kind loan."},
                "use_suggestion": {"type": "boolean", "description": "Take the director of football's suggested terms; excludes fee."},
                "kind": {"type": "string", "enum": ["transfer", "loan"], "description": "A permanent transfer (default) or a loan."},
                "entry": {"type": "string", "description": "The transfer menu entry to open, exactly as the game labels it; default the first offer entry it holds."},
                "fees": {"type": "array", "items": {"type": "object", "required": ["type"], "additionalProperties": false, "properties": {
                    "type": {"type": "string", "description": "The type exactly as the add menu lists it (fee_types or clause_types from a preview)."},
                    "choice": {"type": "string", "description": "Submenu entry label for a type that opens a submenu (leave out first to get details.choices)."},
                    "amount": {"type": "integer", "minimum": 0, "description": "The amount in euros, for types that take one."},
                    "option": {"type": "integer", "minimum": 0, "description": "Zero-based index into the row's first option list, chosen after the amount is set."},
                    "options": {"type": "array", "items": {"type": ["integer", "null"], "minimum": 0}, "description": "Zero-based index per option list of the row, null to leave one; excludes option."}
                }}, "description": "Additional fees to add or update, one per type; transfers only."},
                "clauses": {"type": "array", "items": {"type": "object", "required": ["type"], "additionalProperties": false, "properties": {
                    "type": {"type": "string", "description": "The type exactly as a row on the card or the add menu shows it (clauses and clause_types from a preview)."},
                    "choice": {"type": "string", "description": "Submenu entry label for a type that opens a submenu (such as loan competition or award bonuses; leave out first to get details.choices)."},
                    "amount": {"type": "integer", "minimum": 0, "description": "The amount in euros, for types that take one."},
                    "option": {"type": "integer", "minimum": 0, "description": "Zero-based index into the row's first option list, chosen after the amount is set."},
                    "options": {"type": "array", "items": {"type": ["integer", "null"], "minimum": 0}, "description": "Zero-based index per option list of the row, null to leave one; excludes option."},
                    "remove": {"type": "boolean", "description": "Loans only: drop the row with its remove button; excludes amount, options and choice."}
                }}, "description": "Clauses to add or update, one per type (or distinct choice), in the order given: a transfer's additional clauses, or a loan's clauses (a preferred role after its preferred position)."},
                "loan_terms": {"type": "array", "items": {"type": "object", "required": ["type"], "additionalProperties": false, "properties": {
                    "type": {"type": "string", "description": "The row's label as loan_terms lists it from a preview."},
                    "amount": {"type": "integer", "minimum": 0, "description": "The amount in euros, for a monthly fee."},
                    "option": {"type": "integer", "minimum": 0, "description": "Zero-based index into the row's option list (wage share, duration)."},
                    "options": {"type": "array", "items": {"type": ["integer", "null"], "minimum": 0}, "description": "Zero-based index per option list of the row; excludes option."}
                }}, "description": "Loans only: the loan's own terms to set; they are on the card already and cannot be added or removed."},
                "loan_options": {"type": "array", "items": {"type": "object", "required": ["type"], "additionalProperties": false, "properties": {
                    "type": {"type": "string", "description": "The option as a row or option_types shows it."},
                    "remove": {"type": "boolean", "description": "Drop the option's row instead of adding it."}
                }}, "description": "Loans only: options to add (from option_types) or remove (rows on the card)."}
            }),
        ),
        tool_requiring(
            "game_transfer_offer_withdraw",
            "Withdraw the club's offer for a player through his report's transfer menu \
             (\"Cancelar Proposta de Transferência\"), listed only while an offer is out. \
             apply: false (default) only checks an offer is out and can be withdrawn, pressing \
             nothing; apply: true runs the entry, accepts the game's question, and reads the \
             menu again to confirm the offer is gone. The game cannot restore a withdrawn offer.",
            json!({
                "name": {"type": "string", "description": "The player's name as the game shows it, for example from game_transfer_activity_read."}
            }),
            json!(["name"]),
        ),
        tool_requiring(
            "game_player_release",
            "End an own player's contract now, through his report's contract folder: on a free \
             (\"Release On A Free\": the club pays up his contract) or by mutual termination. \
             apply: false (default) presses the entry, reads the game's question (what the \
             release costs) and answers no, then reads the menu back to check the entry is still \
             listed; apply: true answers yes and acknowledges any notice. On a free it then \
             reads the menu back until the entry is gone; mutual termination only offers it to \
             the player, who answers later in the inbox. A question that does not name the player is never \
             accepted. A release cannot be undone. Releasing him when his contract ends is \
             game_player_action with the contract folder's own entry.",
            json!({
                "name": {"type": "string", "description": "The player's name as the game shows it, for example from save_squad_list."},
                "how": {"type": "string", "enum": ["free", "mutual"], "default": "free", "description": "free: Release On A Free (the club pays up his contract); mutual: Mutual Termination."}
            }),
            json!(["name"]),
        ),
        tool_requiring(
            "game_loan_recall",
            "End the loan of a player the club has out on loan (\"Retornar do Empréstimo\" / \
             \"Recall From Loan\") or loaned in (\"Terminar Empréstimo\" / \"Terminate Loan\"), \
             through his report's transfer menu, enabled only when the loan can be ended now. \
             apply: false (default) only checks the entry is there and enabled, pressing nothing; \
             apply: true runs it, accepts the game's question, acknowledges any notice, and reads \
             the menu again until the entry is no longer enabled. Ending a loan cannot be undone.",
            json!({
                "name": {"type": "string", "description": "The player's name as the game shows it, for example from save_youth_and_loans_list (loaned_out or loaned_in)."}
            }),
            json!(["name"]),
        ),
        tool_requiring(
            "game_clause_activate",
            "Use a clause from a player's actions menu: contract_extension triggers the \
             extension clause of an own player's contract (Contrato -> \"Activar Cláusula de \
             Prolongamento do Contrato\" / \"Trigger Contract Extension Clause\"); buy_back \
             offers the buy-back price of a player the club sold with a buy-back clause \
             (Transferência -> \"Fazer Proposta de Recompra\" / \"Make Buy Back Offer\", \
             reached from the transfer clauses card). Both entries ask a question naming the \
             player and the years or the price. apply: false (default) presses the entry, reads \
             the question and answers no, then checks the entry is still listed. apply: true \
             answers yes, only when the question names the player, and reads the menu back \
             until the entry is gone; a buy-back must then show an offer to withdraw. The menu \
             offers no undo for an extension; a buy-back offer can be withdrawn with \
             game_transfer_offer_withdraw, and the buy-back is offered again after.",
            json!({
                "name": {"type": "string", "description": "The player's name as the game shows it, for example from game_transfer_clauses_read."},
                "clause": {"type": "string", "enum": ["contract_extension", "buy_back"], "description": "The clause to use."}
            }),
            json!(["name", "clause"]),
        ),
        tool_requiring(
            "game_player_offer_to_clubs",
            "Offer one of your players to other clubs, as a transfer or a loan, through his \
             report's transfer menu (\"Oferecer via TransferRoom\" / \"Offer via TransferRoom\"), \
             which opens the offer card. kind chooses transfer (default) or loan; targets names \
             the clubs, each picked from the card's target categories (interested clubs, pitch \
             opportunities, affiliates, human clubs); without targets the offer goes out with no \
             club chosen. list_player ticks or unticks the transfer/loan list checkbox (left at \
             the card's default when omitted; a loan card ticks it by default, so sending a loan \
             also lists him unless list_player is false); explore_offers ticks or unticks the \
             keep-exploring-offers checkbox (left at the card's default when omitted). apply \
             false (default) shapes the card, reads it back with the categories and their clubs, \
             then undoes every edit and leaves, sending nothing. apply true presses \"Oferecer \
             jogador\" / \"Offer Player\", checks the card closed and that the menu no longer \
             lists the entry. The clubs answer by inbox message within days; an offer sent \
             cannot be taken back.",
            json!({
                "name": {"type": "string", "description": "The name of one of your players."},
                "kind": {"type": "string", "enum": ["transfer", "loan"], "default": "transfer", "description": "Offer him for a transfer or a loan."},
                "targets": {"type": "array", "items": {"type": "string"}, "description": "Club names, as the card's target categories list them (read them with apply false)."},
                "list_player": {"type": "boolean", "description": "Optional: tick (true) or untick (false) the card's transfer-list or loan-list checkbox. Omit to keep the card's default."},
                "explore_offers": {"type": "boolean", "description": "Optional: tick (true) or untick (false) the card's keep-exploring-offers checkbox. Omit to keep the card's default."}
            }),
            json!(["name"]),
        ),
        tool(
            "game_contract_negotiate",
            "Work the contract negotiation that is open (ContractNegotiationTool), for staff \
             approached through advice, a player whose transfer was agreed, or a contract renewal \
             opened directly from a player's report by passing player: read the person, what they \
             ask, the terms and the staff counts; optionally set the wage; then sign (finalise) \
             or cancel. Sign reports only the negotiation UI, not a verified contract. A decision may \
             follow in the inbox. A player's agent negotiates in stages, promises (Finalizar \
             Promessas) before the contract: signing a stage opens the next one and returns its \
             terms, so call sign again to agree them. Sign on changed terms proposes them (Sugerir \
             Termos): the reply's outcome says proposed and gives the person's answer, the card \
             stays open, and sign again finalises what it then shows. On a player's contract, \
             before the action, set_terms changes a row's amount or option (by the label term_rows shows), promises \
             (at the promises stage), bonuses and clauses (at the contract stage) add rows from \
             promise_types, bonus_types and clause_types, and remove_terms drops \
             removable rows; each is read back. The card has no undo: an edit that fails lists \
             the earlier ones it kept.",
            json!({
                "player": {"type": "string", "description": "Optional own player name to open a contract renewal from his report's Contrato menu when no negotiation is already open."},
                "entry": {"type": "string", "description": "Optional Contrato menu entry label when opening a renewal; defaults to \"Iniciar negociações contratuais\"."},
                "action": {"type": "string", "enum": ["read", "sign", "cancel"], "description": "read (default), sign to press the current proposal or finalisation action, or cancel to walk away (its confirmation is accepted)."},
                "wage": {"type": "integer", "minimum": 0, "description": "The weekly wage in euros to offer, set before the action."},
                "set_terms": {"type": "array", "description": "Rows to change, by label or 0-based index from term_rows (pass occurrence or index to disambiguate duplicate labels): {term?, index?, occurrence?, amount} in euros, or {term?, index?, occurrence?, option} with a 0-based choice index.", "items": {"type": "object", "properties": {"term": {"type": "string"}, "index": {"type": "integer", "minimum": 0}, "occurrence": {"type": "integer", "minimum": 0}, "amount": {"type": "integer", "minimum": 0}, "option": {"type": "integer", "minimum": 0}}}},
                "promises": {"type": "array", "description": "At the promises stage: promises to add, each {type} exactly as promise_types lists it, with an optional amount or option for the new row.", "items": {"type": "object", "properties": {"type": {"type": "string"}, "amount": {"type": "integer", "minimum": 0}, "option": {"type": "integer", "minimum": 0}}, "required": ["type"]}},
                "bonuses": {"type": "array", "description": "At the contract stage: bonuses to add, each {type} exactly as bonus_types lists it, with an optional amount or option for the new row. A type that asks a further choice in a submenu (bonus_types lists its choices) needs choice, one of those entries; without it the call is refused and lists them. A choice that opens one more level (listed under further_choices, e.g. a competition's stage) is passed as an array, one entry per level: [\"UEFA Champions League\", \"<stage>\"].", "items": {"type": "object", "properties": {"type": {"type": "string"}, "choice": {"type": ["string", "array"], "minLength": 1, "items": {"type": "string", "minLength": 1}, "minItems": 1, "description": "One submenu entry, or an array naming one entry per level."}, "amount": {"type": "integer", "minimum": 0}, "option": {"type": "integer", "minimum": 0}}, "required": ["type"]}},
                "clauses": {"type": "array", "description": "Contract clauses to add, each {type} exactly as clause_types lists it, with an optional amount or option for the new row. A type that asks a further choice in a submenu needs choice, one of the entries clause_types lists for it (an array, one entry per level, for a choice listed under further_choices).", "items": {"type": "object", "properties": {"type": {"type": "string"}, "choice": {"type": ["string", "array"], "minLength": 1, "items": {"type": "string", "minLength": 1}, "minItems": 1, "description": "One submenu entry, or an array naming one entry per level."}, "amount": {"type": "integer", "minimum": 0}, "option": {"type": "integer", "minimum": 0}}, "required": ["type"]}},
                "remove_terms": {"type": "array", "items": {"oneOf": [{"type": "string"}, {"type": "integer", "minimum": 0}, {"type": "object", "properties": {"term": {"type": "string"}, "index": {"type": "integer", "minimum": 0}, "occurrence": {"type": "integer", "minimum": 0}}}]}, "description": "Rows to remove (only rows term_rows marks removable): each entry may be a label string, a 0-based row index integer, or {term?, index?, occurrence?} to target a specific duplicate row."}
            }),
        ),
        tool(
            "game_transfer_status",
            "Read or set one of the club's own players' transfer status on the player report's \
             transfer status page: the transfer list (\"Na lista de transferências\" or \"Sem \
             estatuto definido\"), the loan list (\"Disponível para empréstimo\", \"Indisponível \
             para empréstimo\" or \"Sem estatuto definido\") and the asking price; also counts the \
             clubs interested (offers, active and rumoured interest). With no change it reads the \
             page and lists the options; a change is confirmed on the page.",
            json!({
                "name": {"type": "string", "description": "The player's name as the squad shows it."},
                "transfer_status": {"type": "string", "description": "The transfer status to set, exactly as the game labels it (see options)."},
                "loan_status": {"type": "string", "description": "The loan status to set, exactly as the game labels it (see options)."},
                "asking_price": {"type": "integer", "minimum": 0, "description": "The asking price in euros, set with the transfer status."}
            }),
        ),
        tool(
            "game_trade_offer",
            "Read an incoming offer for one of the club's own players, opened from its inbox \
             message's \"Ver Prop.\" action: a trade (TradeOfferTool, kind trade: what each club \
             gives) or a cash offer (TransferOfferTool, kind transfer: the club, the player, the \
             terms and the costs), with the Director of Football's advice and the actions; \
             optionally answer it. accept and reject cannot be taken back; when a counteroffer \
             reply card (TransferOfferTool) shows no card-level accept button and index or \
             message_id was passed, action accept falls back to the inbox message's unique enabled \
             Accept option (apply: false previews without mutating; apply: true dispatches and \
             verifies responded: true via inbox_list). advice, on a trade only, \
             asks the Director of Football first and keeps the offer open. counter, on a cash or \
             loan offer, edits its terms (the kind is the card's: a loan's loan_terms, \
             clauses and loan_options, a transfer's fee, fees and clauses; or the Director of \
             Football's suggestion); on an FM27 dynamic-card MLS trade reply it opens View \
             Offer's TradeOfferTool builder and edits its give/receive items (players, player \
             rights, draft allocations, international slots and General Allocation Money). It \
             reads them back, and with apply: true sends them (\"Negociar Proposta\" on a \
             transfer/loan, \"Make Offer\" on the trade builder), then checks the card closed \
             and the message reads responded. Edits that leave the terms as the offer has them \
             are undone and refused. apply: false undoes every edit and keeps the card open with \
             its original actions; an edit that fails is undone the same way. A counteroffer \
             cannot be taken back. shop, on your own MLS trade request (the card \"Pedir para \
             trocar para outras equipas da MLS\" opens from a player's report, game_player_action), \
             presses its one action (\"Fomentar o negócio\") with apply: true and checks the card \
             closed; interested clubs answer within days by inbox message. It cannot be taken \
             back. Reading an FM27 dynamic-card trade reply (news action 71) returns kind \
             \"trade_reply\" with its inbox options; action accept or reject previews (apply: \
             false) or dispatches the unique dispatchable inbox option (apply: true) and verifies \
             responded: true. View Offer with game_inbox_open_action also opens TradeOfferTool \
             for a manual counteroffer.",
            json!({
                "index": {"type": "integer", "minimum": 0, "description": "The inbox message holding the offer (game_inbox_list); omit when the offer is already open. Counter requires index or message_id."},
                "message_id": {"type": "string", "minLength": 1, "description": "Stable ID from game_advance's blocker or the inbox. Resolves the current message even if its index moved. Takes precedence over index."},
                "minimum_value": {"type": "object", "additionalProperties": false, "required": ["player", "term", "euros"], "properties": {
                    "player": {"type": "string", "minLength": 1}, "term": {"type": "string", "minLength": 1}, "euros": {"type": "integer", "minimum": 0}
                }, "description": "shop only, optional: copy the player and minimum-value label from give.items on your outgoing MLS request. With apply: true the exact euro amount must be read back before the request can be sent; a failed check leaves the unsent draft open."},
                "give": {"type": "array", "items": {"type": "object", "required": ["kind"], "additionalProperties": false, "properties": {
                    "kind": {"type": "string", "minLength": 1, "description": "Asset kind as the card's Add menu lists it, e.g. Player, Player Rights, Draft Allocation, International Slots or General Allocation Money."},
                    "value": {"type": "string", "minLength": 1, "description": "Dropdown option label for the asset row, e.g. a player name, pick label or slot duration."},
                    "euros": {"type": "integer", "minimum": 0, "description": "Euro amount for General Allocation Money."},
                    "remove": {"type": "boolean", "description": "Drop an existing row of this kind (optionally narrowed by value or euros) instead of adding one."}
                }}, "description": "counter on a dynamic-card trade reply: items your club gives in the counteroffer, in TradeOfferTool's Items Offered."},
                "receive": {"type": "array", "items": {"type": "object", "required": ["kind"], "additionalProperties": false, "properties": {
                    "kind": {"type": "string", "minLength": 1, "description": "Asset kind as the card's Add menu lists it, e.g. Player, Player Rights, Draft Allocation, International Slots or General Allocation Money."},
                    "value": {"type": "string", "minLength": 1, "description": "Dropdown option label for the asset row, e.g. a player name, pick label or slot duration."},
                    "euros": {"type": "integer", "minimum": 0, "description": "Euro amount for General Allocation Money."},
                    "remove": {"type": "boolean", "description": "Drop an existing row of this kind (optionally narrowed by value or euros) instead of adding one."}
                }}, "description": "counter on a dynamic-card trade reply: items your club asks for in the counteroffer, in TradeOfferTool's Items to be Received."},
                "action": {"type": "string", "enum": ["read", "accept", "reject", "advice", "counter", "shop"], "description": "read (default), accept or reject the offer, advice to ask the Director of Football, counter to send other terms back, or shop to send your own open MLS trade request to the league."},
                "use_suggestion": {"type": "boolean", "description": "counter only: take the Director of Football's suggested terms; excludes fee."},
                "fee": {"type": "integer", "minimum": 0, "description": "counter on a transfer only: the fee in euros, confirmed by the amount shown."},
                "fees": {"type": "array", "items": {"type": "object", "required": ["type"], "additionalProperties": false, "properties": {
                    "type": {"type": "string"},
                    "choice": {"type": "string"},
                    "amount": {"type": "integer", "minimum": 0},
                    "option": {"type": "integer", "minimum": 0},
                    "options": {"type": "array", "items": {"type": ["integer", "null"], "minimum": 0}}
                }}, "description": "counter on a transfer only: additional fees to add or update, as in game_transfer_offer."},
                "clauses": {"type": "array", "items": {"type": "object", "required": ["type"], "additionalProperties": false, "properties": {
                    "type": {"type": "string"},
                    "choice": {"type": "string"},
                    "amount": {"type": "integer", "minimum": 0},
                    "option": {"type": "integer", "minimum": 0},
                    "options": {"type": "array", "items": {"type": ["integer", "null"], "minimum": 0}},
                    "remove": {"type": "boolean"}
                }}, "description": "counter only: clauses to add, update or (loans) remove, as in game_transfer_offer."},
                "loan_terms": {"type": "array", "items": {"type": "object", "required": ["type"], "additionalProperties": false, "properties": {
                    "type": {"type": "string"},
                    "amount": {"type": "integer", "minimum": 0},
                    "option": {"type": "integer", "minimum": 0},
                    "options": {"type": "array", "items": {"type": ["integer", "null"], "minimum": 0}}
                }}, "description": "counter on a loan only: the loan's rows to set, as loan_terms lists them; a loan with an option to buy lists its future fee and add-ons here too."},
                "loan_options": {"type": "array", "items": {"type": "object", "required": ["type"], "additionalProperties": false, "properties": {
                    "type": {"type": "string"},
                    "remove": {"type": "boolean"}
                }}, "description": "counter on a loan only: options to add or remove, as in game_transfer_offer."}
            }),
        ),
        tool(
            "game_meeting",
            "Hold the team, player/agent, or board meeting or quick chat that is open \
             (TeamSpeakToDynamicCard, PlayerAndAgentMeetingDynamicCard, BoardMeetingDynamicCard, \
             QuickChatDynamicCard such as an agent's availability chat), round by round: each \
             round picks one option of the groups shown, then the meeting is ended with its end \
             option or its exit and the card's closing is confirmed. Returns the transcript: the \
             prompts, options seen and the one chosen in every round. First options may make \
             promises: list_only shows the prompts and options without choosing.",
            json!({
                "choices": {
                    "type": "array", "items": {"type": ["integer", "string"]},
                    "description": "One choice per round: an option's number (0 is the first, counted across groups) or its label as the game shows it. After the last the meeting ends; left out, every round takes the first option until the game offers the end."
                },
                "list_only": {"type": "boolean", "default": false, "description": "Only list the prompts, groups and options now on screen; press nothing."}
            }),
        ),
        tool(
            "game_job_interview",
            "Reject or attend a club job interview invitation from the inbox (index) and drive \
             the interview screen (BoardMeetingDynamicCard / TeamSpeakToDynamicCard / \
             *Interview*DynamicCard) round by round. Use action \"reject\" with index to decline \
             an interview offer, or action \"attend\" (default) with list_only: true to inspect \
             interview questions, board promises, budgets and options before passing choices.",
            json!({
                "index": {"type": "integer", "minimum": 0, "description": "Optional inbox message index of the job interview offer (from game_inbox_list or game_advance's blocker)."},
                "action": {
                    "type": "string",
                    "enum": ["attend", "reject", "decline"],
                    "default": "attend",
                    "description": "Whether to attend the interview (default) or reject/decline the invitation."
                },
                "choices": {
                    "type": "array", "items": {"type": ["integer", "string"]},
                    "description": "One choice per interview round: 0-based option index across groups or option label."
                },
                "list_only": {"type": "boolean", "default": false, "description": "Only inspect an already open interview. Omit index and choices; do not combine with reject or decline."}
            }),
        ),
        tool(
            "game_tactics_advice_read",
            "Read the Tactics screen's Conselho (Advice) dropdown cards: TacticsEvaluationCard \
             (\"evaluation\"), SuggestedLine-upCard (\"starting_xi\"), StaffMeetingCard \
             (\"staff_meeting\"), or all three (\"all\", default). Fog-of-war-safe read-only tool.",
            json!({
                "section": {
                    "type": "string",
                    "enum": ["evaluation", "starting_xi", "staff_meeting", "all"],
                    "default": "all",
                    "description": "Which Conselho card to read: evaluation (TacticsEvaluationCard), starting_xi (SuggestedLine-upCard), staff_meeting (StaffMeetingCard), or all."
                }
            }),
        ),
        tool(
            "game_tactics_advice_apply",
            "Apply staff tactical recommendations from the Tactics Conselho dropdown: apply the \
             assistant's suggested starting XI on SuggestedLine-upCard (section: \"starting_xi\") \
             or apply/acknowledge advice on StaffMeetingCard (section: \"staff_meeting\", action: \
             \"apply_available\" or \"confirm_all\").",
            json!({
                "section": {
                    "type": "string",
                    "enum": ["starting_xi", "staff_meeting"],
                    "default": "starting_xi",
                    "description": "Which Conselho card to act on: starting_xi (SuggestedLine-upCard) or staff_meeting (StaffMeetingCard)."
                },
                "action": {
                    "type": "string",
                    "enum": ["apply_recommended", "apply_available", "confirm_all"],
                    "description": "Action to press on the card (apply_recommended for starting_xi; apply_available or confirm_all for staff_meeting)."
                }
            }),
        ),
        tool(
            "game_match_rules_read",
            "Read the next match's competition squad rules (Regras - <Competition> / Sem Regras \
             de Jogo) from FullScreenTeamSelection's RulesVisibilityToggle, expanding and \
             collapsing the panel cleanly. Fog-of-war-safe read-only tool.",
            json!({}),
        ),
        tool(
            "game_tactic_create",
            "Create a tactic through the new tactic wizard (TacticalPlannerCreateNewTactic): style, \
             in-possession formation and out-of-possession formation, each the label the game \
             shows, matched ignoring case; a label it does not offer is refused with the options. \
             Opens the wizard from the club's tactics button when it is not open. A choice left \
             out is the first option, or a random one with random. Confirms and verifies the \
             wizard closed.",
            json!({
                "style": {"type": "string", "description": "The style, for example Gegenpress."},
                "in_possession": {"type": "string", "description": "The in-possession formation, for example 4-3-3 MD com Extremos."},
                "out_of_possession": {"type": "string", "description": "The out-of-possession formation."},
                "random": {"type": "boolean", "default": false, "description": "Draw the choices left out at random instead of taking the first option."},
                "seed": {"type": "integer", "minimum": 0, "description": "Seed for the random choices; the reply gives the one used."}
            }),
        ),
        tool(
            "game_tactic_choose",
            "Make one of the club's tactics (slots 1 to 3) the active one, the tactic the team \
             selection fields and the match is played with, through the tactics screen's tactic \
             picker; opens the screen from the menu bar when it is closed. Choose by slot, or by \
             text the tactic's label contains (\"4-3-3\", \"Posse\"), ignoring case: the slots are \
             tried in turn and, with no match, the tactic that was active is made active again. \
             With neither, nothing is pressed and the active tactic and the slots are reported. \
             Confirms the switch by the picker's header.",
            json!({
                "slot": {"type": "integer", "minimum": 1, "maximum": 3, "description": "The tactic slot to make active."},
                "name": {"type": "string", "description": "Text the tactic's label contains, as the picker shows it."}
            }),
        ),
        tool(
            "game_team_instructions_read",
            "Open TeamInstructionsBlock on FullScreenTeamSelection and read every team \
             instruction tile (passing directness, tempo, width, pressing, defensive line, \
             counter-press, etc.) for in_possession, out_of_possession, or both phases. Read-only.",
            json!({
                "phase": {
                    "type": "string",
                    "enum": ["in_possession", "out_of_possession"],
                    "description": "Filter to one phase; omit to read both in_possession and out_of_possession."
                }
            }),
        ),
        tool_requiring(
            "game_team_instructions_set",
            "Change one team instruction tile on TeamInstructionsBlock (identified by phase and \
             0-based index from game_team_instructions_read) to value by stepping its arrow \
             buttons and confirming by read-back. Unknown values restore the original value and \
             return all observed options for that tile.",
            json!({
                "phase": {
                    "type": "string",
                    "enum": ["in_possession", "out_of_possession"],
                    "description": "in_possession or out_of_possession."
                },
                "index": {
                    "type": "integer", "minimum": 0, "maximum": 30,
                    "description": "0-based tile index from game_team_instructions_read."
                },
                "value": {
                    "type": "string",
                    "description": "Target instruction label (for example \"Normal\", \"Mais lento\", \"Mais rápido\", \"Pressão alta\")."
                }
            }),
            json!(["phase", "index", "value"]),
        ),
        tool(
            "game_opposition_instructions_read",
            "Open OnThePitchOppositionInstructionsTool (FullScreenTeamSelection -> Instruções \
             sobre Oponentes) and read the opponent players table plus the assistant manager's \
             advice. Read-only.",
            json!({}),
        ),
        tool_requiring(
            "game_opposition_instructions_set",
            "Set one opposition instruction (tight_marking, trigger_press, tackling or \
             show_onto_foot) for a named opponent player on OnThePitchOppositionInstructionsTool.",
            json!({
                "player": {
                    "type": "string",
                    "description": "Opponent player name as returned by game_opposition_instructions_read."
                },
                "instruction": {
                    "type": "string",
                    "enum": ["tight_marking", "trigger_press", "tackling", "show_onto_foot"],
                    "description": "Which opposition instruction column to set."
                },
                "value": {
                    "type": "string",
                    "description": "Target dropdown option label (for example \"Sempre\", \"Nunca\", \"-\")."
                }
            }),
            json!(["player", "instruction", "value"]),
        ),
        tool(
            "game_set_pieces_setup",
            "Take the set-piece wizard (SetPieceWizard) through its six steps with the technical \
             staff's suggestion on each (the first option when none is marked), then press \
             Confirmar and stop: nothing is pressed in the set-piece editor that follows. Opens \
             the set-piece screen when it is not open. Returns what each step offered and chose, \
             and the editor's state read back. While a staff member is responsible for set \
             pieces it says who and presses nothing; with apply: true it presses Take Control \
             (TakeControlSetter) first. Once in control the screen showed no way to hand set \
             pieces back, and the wizard stays open until finished: a failed walk can be resumed \
             by calling the tool again. With the wizard finished it returns changed: false.",
            json!({}),
        ),
        tool(
            "game_load_career",
            "Load the career the game's main menu offers as the most recent one, without a click. \
             Refuses while a career is already loaded, and refuses while the menu is not ready \
             (game_state phase is not main_menu) instead of claiming a load it did not start. The \
             load runs over tens of seconds: poll game_state until phase is in_game.",
            json!({
                "experiment": {
                    "type": "string", "pattern": "^scoutr-experiment-[0-9a-f]{12}$",
                    "description": "Load a prepared local experiment save by name from the main menu."
                }
            }),
        ),
        tool(
            "game_save",
            "Save the career that is open to its own file — the game's \"Guardar\" action without a \
             click or a keyboard shortcut. It refuses at the main menu, where there is no career to \
             save, and reports what the game's save module was asked to do; the write itself happens \
             in the game over a few seconds. Use save_list afterwards to see the file it wrote.",
            json!({}),
        ),
        tool_requiring(
            "game_save_as",
            "Save the open career to a new save named name, through the FM menu's \"Gravar Jogo \
             Como\" and the save browser, without a click. It refuses a name a save on this machine \
             already has (save_list), so it never overwrites one, and returns once the file is on \
             disk. The career then goes on in the new save: the game's autosaves write to its name \
             and keep the older copies as (v02) and (v03), so save a fixture under one name and \
             play on under another.",
            json!({
                "name": {"type": "string", "description": "The new save's file name without .fm, e.g. \"Tiago Ramos - Houston teste\"."}
            }),
            json!(["name"]),
        ),
        tool_requiring(
            "game_load_save",
            "Load the save named name in place of the open career, through the FM menu's \
             \"Carregar Jogo\" and the load browser, without a click: the row whose name is \
             exactly name is selected, the details pane must name it, and only then is it loaded. \
             Progress since the last save is lost: when the game asks whether to save it, the \
             answer is no, so call game_save first to keep it. Needs a career open; at the main \
             menu use game_load_career. Returns once the loaded career is open, after tens of seconds.",
            json!({
                "name": {"type": "string", "description": "The save's file name without .fm, exactly as the game lists it (save_list)."}
            }),
            json!(["name"]),
        ),
        tool_requiring(
            "game_manager_profile_create",
            "Create a manager profile through the game's profile screens, without a click, from \
             the main menu or the profiles screen, and return to the profiles screen with it \
             selected. Every choice left out is drawn at random from what the screen offers \
             (seed replays a draw); a given choice is the label the game shows, in the game's \
             language, matched ignoring case, and one the screen does not offer is refused with \
             the options. The \
             reply lists every choice made and the coaching and mental attributes the summary \
             screen shows for them. Runs for one to two minutes.",
            json!({
                "first_name": {"type": "string", "minLength": 1, "description": "The manager's first name; the profiles screen lists profiles by it."},
                "last_name": {"type": "string", "minLength": 1, "description": "The manager's last name."},
                "pronoun": {"type": "string", "enum": ["he", "she"], "description": "Random when left out."},
                "birth_date": {"type": "string", "description": "YYYY-MM-DD, within the years the calendar offers; random between 1950 and 2000 when left out."},
                "favourite_club": {"type": "string", "description": "As the favourite club list shows it, for example Benfica. Needs favourite_club_nation; random when left out."},
                "favourite_club_nation": {"type": "string", "description": "The favourite club's nation as the list shows it, for example Portugal."},
                "favourite_club_continent": {"type": "string", "description": "Narrows the search for favourite_club_nation, for example Europa."},
                "no_favourite_club": {"type": "boolean", "default": false, "description": "Leave the favourite club unset."},
                "appearance": {"type": "integer", "minimum": 0, "description": "Index of a preset look on the appearance screen (24 in FM27)."},
                "nationality": {"type": "string", "description": "As the list shows it: an adjective that agrees with the pronoun, for example Brasileiro or Brasileira."},
                "language": {"type": "string", "description": "As the list shows it, for example Português."},
                "birthplace_country": {"type": "string", "description": "The birthplace list's country, for example Argentina."},
                "birthplace": {"type": "string", "description": "The city as the list shows it, for example Balcarce (BA). Needs birthplace_country."},
                "playing_career": {"type": "string", "description": "A playing career option, for example Campeão Nacional."},
                "technical_role": {"type": "string", "description": "A technical role area, for example Técnica, or the none option (---)."},
                "technical_job": {"type": "string", "description": "The job within the area, for example Treinador Adjunto; random when left out. Ignored for the none option."},
                "technical_recognition": {"type": "string", "description": "How well known the manager was for it, for example Reconhecido Localmente; random when left out."},
                "qualification": {"type": "string", "description": "A coaching qualification, for example Licença Nacional B."},
                "styles": {"type": "array", "items": {"type": "string"}, "maxItems": 3, "description": "Up to three management styles, for example Ofensivo; random three when left out."},
                "personality": {"type": "array", "items": {"type": "string"}, "maxItems": 2, "description": "Up to two personality traits; random two when left out."},
                "seed": {"type": "integer", "minimum": 0, "description": "Seed for the random choices; the reply gives the one used."}
            }),
            json!(["first_name", "last_name"]),
        ),
        tool(
            "game_new_career",
            "Start a new career with a manager profile, without a click, from the main menu or \
             the profiles screen, through the quick start, and stop on the team choice screen \
             (GameCreationQuickStart) with nothing chosen there. Uses the selected profile, or \
             selects the one whose first name is profile.",
            json!({
                "profile": {"type": "string", "description": "A profile's first name as the profiles screen lists it; left out, the selected profile."}
            }),
        ),
        tool(
            "game_new_career_advanced",
            "Start a new career through Advanced Setup (choosing game mode, database type/version, \
             playable nations/leagues, database size, start date and advanced start options) from \
             the main menu, profiles screen, or an already-open Advanced Setup screen. Prefer \
             database_size \"small\" (matches \"Small\" / \"Pequena\" bilingually) for fast test \
             and dogfooding saves. With apply: false (default) inspects the screen's available \
             game mode, database version, database size, nations, start date and options without \
             creating the world; leagues lists each nation on FM27's men's and women's league tabs \
             with active true where it plays, and selected_nations is every nation active on \
             either tab. With apply: true applies the requested selections and loads the \
             database (next: game_new_career_club on the team choice screen it opens).",
            json!({
                "profile": {"type": "string", "description": "Optional manager profile first name, as on game_new_career."},
                "game_mode": {"type": "string", "description": "Optional career start mode (e.g. Original, Real World / Mundo Real, Your World / O Teu Mundo; matched bilingually)."},
                "database_version": {"type": "string", "description": "Optional database type/version option label (e.g. Football Manager 27.1 or a custom editor database)."},
                "nations": {"type": "array", "items": {"type": "string"}, "description": "Optional nation names to select as playable leagues."},
                "deselect_nations": {"type": "array", "items": {"type": "string"}, "description": "Optional nation names to deselect entirely: their leagues are removed on both the men's and the women's league tab, wherever they are active."},
                "deselect_mens_leagues": {"type": "array", "items": {"type": "string"}, "description": "Optional nations whose men's leagues to remove, keeping their women's leagues."},
                "deselect_womens_leagues": {"type": "array", "items": {"type": "string"}, "description": "Optional nations whose women's leagues to remove, keeping their men's leagues (for example a nation added for its men's leagues, which FM27 also activates for women's)."},
                "database_size": {"type": "string", "description": "Optional database size option label (Small/Medium/Large/Custom or Pequena/Média/Grande/Personalizada; matched bilingually; use \"small\" for fast test saves)."},
                "start_date": {"type": "string", "description": "Optional game start date dropdown option label."},
                "options": {"type": "array", "items": {"type": "string"}, "description": "Optional advanced setup option/checkbox labels to toggle."}
            }),
        ),
        tool(
            "game_new_career_club",
            "On the team choice screen game_new_career stops on, choose the club, without a click: \
             the nation and league named (or drawn, or left as the screen shows them), then the \
             club named or one drawn at random from that league. Confirms the \
             club on the game setup screen once the database has loaded (up to a few minutes), \
             keeps the selected profile, and presses start game, so the game begins creating the \
             world. Returns while it does; next, game_new_career_begin. Also works on the team \
             choice screen game_new_career_advanced opens \
             (GameCreationAdvancedSetupChooseTeamScreen), whose league list is nation, then \
             gender, then competition among the playable nations only. For a national team use team_type: nation \
             on that screen: select the exact nation, verify its header, and stop there unless start_world is true.",
            json!({
                "team_type": {"type":"string","enum":["club","nation"],"default":"club","description":"Choose a club as usual, or a national team in Advanced Setup."},
                "start_world": {"type":"boolean","description":"National teams only: after verified selection, continue to the manager profile and start creating the world. Defaults to false."},
                "continent": {"type": "string", "description": "The nation dropdown's continent, for example Europa; narrows the search for nation."},
                "nation": {"type": "string", "description": "For a national team, required: its exact visible name in the current or specified continent. For a club: the nation of its league; left out, the nation on screen."},
                "random_nation": {"type": "boolean", "default": false, "description": "Draw the nation (and its continent, unless given) at random."},
                "league": {"type": "string", "description": "A league of the nation as the screen lists it, for example Liga Portugal 2; left out, the league selected on screen."},
                "random_league": {"type": "boolean", "default": false, "description": "Draw the league at random among the nation's."},
                "gender": {"type": "string", "enum": ["men", "women"], "description": "After Advanced Setup only: men's or women's football for the league; left out, the one on screen; when the nation changes, men's, or the only gender the nation plays."},
                "club": {"type": "string", "description": "A club as the team choice screen lists it for the league, for example Austin FC; left out, a random one."},
                "seed": {"type": "integer", "minimum": 0, "description": "Seed for the random club; the reply gives the one used."}
            }),
        ),
        tool(
            "game_new_career_begin",
            "Once the world game_new_career_club started is created, press the game's start career \
             button, without a click, and wait for the career to open (phase in_game). Refuses \
             while the world is still being created, after waiting wait_seconds for it; creating \
             it took one to five minutes on FM27. Next: game_save writes the career's first save.",
            json!({
                "wait_seconds": {"type": "integer", "minimum": 0, "maximum": 900, "default": 0, "description": "How long to wait in the call for the world to be created."}
            }),
        ),
        tool(
            "server_status",
            "Report the server build, fog-of-war mode and which backends (live game bridge, save \
             files, SQLite catalog) are configured. Diagnostic only; changes nothing.",
            json!({}),
        ),
        tool_requiring(
            "server_fog_of_war_set",
            "Set the session fog-of-war mode after asking the user. Full-truth save tools that \
             return or rank by current/potential ability are refused until this is set, and \
             blocked while mode is \"on\".",
            json!({
                "mode": {
                    "type": "string",
                    "enum": ["on", "off"],
                    "description": "\"on\" restricts analysis to what the game shows (blocking full-truth save tools and other clubs' save reads); \"off\" allows full save data."
                }
            }),
            json!(["mode"]),
        ),
        // bridge
        tool(
            "game_launch",
            "Start Football Manager through Steam and wait until the in-game bridge answers. If the \
             bridge already answers, nothing is launched. The game opens on the desktop of this \
             server's environment when Steam is started by the call. Next: poll game_state until \
             phase is main_menu, then game_load_career.",
            json!({
                "wait_seconds": {
                    "type": "integer", "minimum": 10, "maximum": 900, "default": 240,
                    "description": "How long to wait for the bridge after starting Steam."
                }
            }),
        ),
        tool(
            "game_state",
            "Report where the game is without acting: phase is in_game (a career is open, with its \
             continue flow_state and is_processing), in_match (a match screen is open; match_panel \
             names it), main_menu (ready to load; \
             last_save_loadable says whether game_load_career has a save to load) or not_ready \
             (booting, loading or between scenes — poll again). open_panels lists the game \
             screens open now. Read-only: unlike game_continue it never advances the game.",
            json!({}),
        ),
        tool(
            "game_ui_tree",
            "Dump the running game's UI as a JSON tree of windows, panels and controls, as the \
             in-process bridge sees it. Optional under, max_depth and max_nodes narrow or expand \
             the dump while preserving backwards-compatible defaults when omitted. Read-only.",
            json!({
                "under": {
                    "type": "string",
                    "description": "Optional element path from game_ui_find (e.g. \"0/1/2\") or element/panel name (or prefix) to dump only that subtree."
                },
                "max_depth": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 32,
                    "default": 16,
                    "description": "Maximum tree depth from each dumped root (clamped to 1..=32; default 16)."
                },
                "max_nodes": {
                    "type": "integer",
                    "minimum": 100,
                    "maximum": 10000,
                    "default": 2500,
                    "description": "Maximum total UI nodes returned (clamped to 100..=10000; default 2500)."
                }
            }),
        ),
        tool(
            "game_ui_find",
            "Find elements of the running game's live UI without acting: every element whose \
             text contains text (ignoring case), whose name or type equals name or type, below \
             the under path. Each match has the path game_ui_press and game_ui_set_value take \
             (good until the screen changes), its type, text, value, enabled and shown state \
             and the names of up to 32 ancestors, nearest first. complete is false when the \
             search stopped at limit. Read-only.",
            json!({
                "text": {"type": "string", "description": "Text the element shows (or a text field holds), contained, ignoring case."},
                "name": {"type": "string", "description": "The element's name, exactly."},
                "type": {"type": "string", "description": "The element's type name, exactly, for example SIButton, SIRadioButton, TextField, DropdownRow or SIScrollView."},
                "under": {"type": "string", "description": "Search only below this path from an earlier match."},
                "limit": {"type": "integer", "minimum": 1, "maximum": 200, "default": 50, "description": "At most this many matches."}
            }),
        ),
        tool_requiring(
            "game_ui_press",
            "Press one live UI element the way the game's own control does, through the \
             control's API and never a pointer event: the element's (or its nearest \
             ancestor's) radio button, checkbox, button or dropdown, or its only button below. \
             A dropdown row takes the controller's submit; a nested dropdown opens. The reply \
             is the press only, so read the effect back with game_state or game_ui_find.",
            json!({
                "path": {"type": "string", "description": "The element's path from game_ui_find."},
                "expect": {"type": "string", "description": "Text the element's text or name must contain, so a stale path fails instead of pressing something else."},
                "submit_event": {"type": "boolean", "default": false, "description": "When the element has no game control, send it the controller's submit event (some menu tiles need this)."},
                "toggle": {"type": "boolean", "default": false, "description": "On a table row, add the row to or drop it from a multi-selection list's selection, as a Ctrl+click does, instead of replacing the selection. Presses nothing but a table row."},
                "link": {"type": "integer", "minimum": 0, "description": "Follow the text's <link=\"n\"> tag with this id instead of pressing a control, as a click on a person's or club's name does."}
            }),
            json!(["path"]),
        ),
        tool_requiring(
            "game_ui_hover",
            "Dispatch UI Toolkit hover events (PointerEnterEvent, PointerOverEvent, \
             MouseEnterEvent) on one live UI element and its enclosing ActionEntry/SIButton to \
             open hover-triggered submenus such as Shortlist or Board Request categories.",
            json!({
                "path": {"type": "string", "description": "The element's path from game_ui_find."},
                "expect": {"type": "string", "description": "Text the element's text or name must contain, so a stale path fails instead of hovering something else."}
            }),
            json!(["path"]),
        ),
        tool_requiring(
            "game_ui_pointer",
            "Send synthetic pointer events to one live UI element, for the few controls that \
             answer only the pointer (a bare VisualElement toggle with no bound events, an \
             FMDraggableObject). click presses and releases the pointer at the centre of the \
             element's world bound; drag presses at the centre of path, moves in steps to the \
             centre of to_path and releases there. Each goes out as the UI Toolkit pointer \
             event and its mouse twin (PointerDown/Move/Up, MouseDown/Move/Up). Prefer \
             game_ui_press for any element with a game control: a synthetic ClickEvent on an \
             SIButton crashed the game natively, so click_event is off by default. This one-frame \
             form did not move the set-piece screens (live 2026-12-08); game_set_piece_routine and \
             game_set_piece_priorities send their gestures as steps over frames instead. The reply \
             lists the events sent, those that threw and the world bounds used, and the effect must \
             be read back with game_state or game_ui_find. Needs apply: true.",
            json!({
                "path": {"type": "string", "description": "The element's path from game_ui_find (the drag's source)."},
                "action": {"type": "string", "enum": ["click", "drag"], "description": "click, or drag from path to to_path."},
                "to_path": {"type": "string", "description": "For drag: the drop target's path from game_ui_find."},
                "steps": {"type": "integer", "minimum": 1, "maximum": 40, "default": 6, "description": "For drag: how many pointer moves between the press and the release."},
                "expect": {"type": "string", "description": "Text the element's text or name must contain, so a stale path fails instead of acting on something else."},
                "click_event": {"type": "boolean", "default": false, "description": "For click: also send a ClickEvent. Off by default; a synthetic ClickEvent on an SIButton crashed the game."}
            }),
            json!(["path", "action"]),
        ),
        tool_requiring(
            "game_ui_set_value",
            "Set the value of one live UI field through its own setter, which notifies the \
             screen: a TextField takes a string, a LongField, IntegerField, Slider or \
             SliderInt a number, a Toggle a boolean. A number inside a combobox (a transfer \
             fee: field FMCombobox in the reply) is committed as leaving the typed field does, \
             so the screen's totals follow; a scroll view takes its vertical offset and the reply gives max, its \
             largest offset, which is how a virtualised list's other rows are reached. The \
             reply carries the value the field holds afterwards.",
            json!({
                "path": {"type": "string", "description": "The field's (or scroll view's) path from game_ui_find."},
                "value": {"type": ["string", "number", "boolean"], "description": "The new value, typed for the field."}
            }),
            json!(["path", "value"]),
        ),
        tool(
            "game_debug_reference_fields",
            "List the property names one FM.UI reference type exposes in the running game — or, \
             with bound: true (and automatically as fallback for instance-shaped references), \
             inspect live bound FM.UI.*Reference instances on the open screen for their \
             GetProperties() and GetContexts(). Read-only: names/metadata only, no values, no \
             channels opened.",
            json!({
                "type": {
                    "type": "string",
                    "description": "The FM.UI reference type's name (or substring filter when bound is true), for example BoardRequestReference; the FM.UI. prefix is optional. Required unless bound is true."
                },
                "bound": {
                    "type": "boolean",
                    "default": false,
                    "description": "When true, inspect live bound FM.UI.*Reference instances on the open screen via bound_reference_fields instead of static GetInstance()."
                },
                "under": {
                    "type": "string",
                    "description": "Optional UI element path (e.g. \"0/1/2\"), panel name, or binding path substring to scope bound_reference_fields inspection (implies bound: true)."
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 2000,
                    "default": 500,
                    "description": "Maximum properties returned per bound reference type (clamped to 1..=2000; default 500; implies bound: true)."
                }
            }),
        ),
        tool_requiring(
            "game_event_log",
            "Observe the events the game dispatches — the instrument that says which action a \
             screen, a button or the game itself sends, and what it carries. \"start\" installs \
             the passive hooks and empties the ring, \"read\" drains what was recorded since, \
             \"stop\" unhooks and returns what was left. Nothing is altered: every hook returns \
             and the game's own call proceeds. Each entry carries its stream, a sequence number \
             and the frame, so one press's burst reads in order; `dropped` counts the entries the \
             full ring evicted since the last drain.",
            json!({
                "action": {
                    "type": "string",
                    "enum": ["start", "read", "stop"],
                    "default": "read",
                    "description": "start installs the hooks and clears the ring; read drains the ring; stop unhooks and returns what was left."
                },
                "ui": {
                    "type": "boolean",
                    "default": false,
                    "description": "On start, also record the screens' own UI events (stream \"ui\"), where a tab or menu press shows. Pointer and layout chatter is dropped."
                },
                "writes": {
                    "type": "boolean",
                    "default": false,
                    "description": "On start, also record binding writes (stream \"write\"): the property and its binding path, where a dropdown or toggle shows."
                },
                "contexts": {
                    "type": "boolean",
                    "default": false,
                    "description": "On start, also record every event context a screen sends, of any type (stream \"send\"): the context's type, its event id, the element it was set up on (name, type, USS classes, named ancestors), the binding paths of its source and root keys, and its filled event. Where a dialog button, a tile or a menu entry shows."
                }
            }),
            json!(["action"]),
        ),
        tool_requiring(
            "game_club_values",
            "Read named property values of the managed club, live: budgets, projections, wage \
             spending, whatever the club reference accepts. The names come from \
             game_debug_reference_fields; at most eight per call, and a name the club does not \
             accept is reported with the reason rather than answered with a made-up null. A dot \
             path traverses a DynamicReference's carried fields, for example \
             ProjectionBalance.ProjectionEndOfSeasonOne.PropertyValue. Bounded List and Record \
             values are returned as structured JSON (with person references by identity).",
            json!({
                "properties": {
                    "type": "array", "maxItems": 8,
                    "items": {"type": "string", "minLength": 1},
                    "description": "The club property names or dot paths to read, for example ProjectionTransferBudget or ProjectionBalance.ProjectionEndOfSeasonOne.PropertyValue."
                }
            }),
            json!(["properties"]),
        ),
        tool(
            "save_list",
            "List the Football Manager saves found on this machine, newest first, with the build \
             and in-game date each one carries. Read-only: it opens every save it reports.",
            json!({
                "limit": {
                    "type": "integer", "minimum": 1, "maximum": 200, "default": 20,
                    "description": "How many saves to describe, newest first; the total found is always reported."
                },
                "root": {
                    "type": "string",
                    "description": "A directory to scan instead of the default Sports Interactive and Steam Proton locations."
                }
            }),
        ),
        // screen
        tool(
            "desktop_window_list",
            "List the windows the desktop compositor knows, with their monitor, workspace, \
             position and size. Read-only: the starting point before capturing or clicking.",
            json!({}),
        ),
        tool(
            "desktop_capture",
            "Capture the game window to a PNG and report where the image is and how big the \
             window is. Read-only; the caller reads the image.",
            json!({
                "window": window_property(),
                "out": {
                    "type": "string",
                    "description": "Where to write the PNG; omit for a path in the temp folder."
                }
            }),
        ),
        tool_requiring(
            "desktop_click",
            "Click one point of the game window, given in window-local pixels. Refuses when the \
             window is not visible on its monitor or the point is outside it.",
            json!({
                "window": window_property(),
                "x": {"type": "integer", "minimum": 0, "description": "Pixels from the window's left edge."},
                "y": {"type": "integer", "minimum": 0, "description": "Pixels from the window's top edge."}
            }),
            json!(["x", "y"]),
        ),
        tool_requiring(
            "desktop_key",
            "Press and release one key in the game window, with optional modifiers.",
            json!({
                "window": window_property(),
                "key": {
                    "type": "string",
                    "description": "XKB key name, for example Return, Escape, Down, Tab, space, a."
                },
                "mods": {
                    "type": "string", "default": "",
                    "description": "Modifier names separated by +, for example SUPER or SHIFT+CTRL; empty for none."
                }
            }),
            json!(["key"]),
        ),
        tool_requiring(
            "desktop_type",
            "Type text into the game window, as a keyboard would.",
            json!({
                "window": window_property(),
                "text": {"type": "string", "description": "The text to type."}
            }),
            json!(["text"]),
        ),
        tool(
            "game_inbox_list",
            "Read the manager's inbox from the running game: every message with its title, body, \
             read state and whether it can be answered, plus the sender and its job. Read-only.",
            json!({
                "detail": {
                    "type": "boolean", "default": true,
                    "description": "Include importance, priority, time, age, deadline, action and attachments. Costs extra reads in the game."
                },
                "sender": {
                    "type": "boolean", "default": true,
                    "description": "Resolve who sent each message and their club job. The most expensive part of the read."
                },
                "unread_only": {
                    "type": "boolean", "default": false,
                    "description": "Return only the messages the game still reports as unread."
                },
                "limit": {
                    "type": "integer", "minimum": 1, "maximum": 200,
                    "description": "Return at most this many messages, after unread_only; omit for all."
                }
            }),
        ),
        tool_requiring(
            "game_inbox_read",
            "Read one inbox message in full: the whole body, the actions the game offers, its \
             attachments and whether it carries a suggestion. Read-only.",
            json!({
                "index": {
                    "type": "integer", "minimum": 0,
                    "description": "The message's index in game_inbox_list's list, which is the order the game shows."
                }
            }),
            json!(["index"]),
        ),
        tool_requiring(
            "game_inbox_options",
            "Read the responses a news message offers: the label the game shows, the action id and \
             whether the agent could dispatch it silently. Read-only: it does not dispatch a reply. \
             chain=true is required because walking the native chain is still experimental; the \
             default false fails closed without touching the game.",
            json!({
                "index": {
                    "type": "integer", "minimum": 0,
                    "description": "The message's index in game_inbox_list's list."
                },
                "chain": {
                    "type": "boolean", "default": false,
                    "description": "Must be true to walk the native response chain, which is still experimental; the default false fails closed without touching the game."
                }
            }),
            json!(["index"]),
        ),
        tool_requiring(
            "game_inbox_respond",
            "Reply to one news message by dispatching an offered silent response (native event 27). \
             This is the only inbox tool that writes to the game. It refuses options that need a \
             popup, navigation, a match workflow or a confirmation unless accept_confirmation=true, \
             and it re-reads the message afterwards; verified=false means the game does not yet \
             report responded=true, not that nothing was sent. Requires apply: true.",
            json!({
                "index": {
                    "type": "integer", "minimum": 0,
                    "description": "The message's index in game_inbox_list's list."
                },
                "option_index": {
                    "type": "integer", "minimum": 0,
                    "description": "The option's index in game_inbox_options' options list."
                },
                "accept_confirmation": {
                    "type": "boolean", "default": false,
                    "description": "Allow an option that carries a confirmation dialog; false refuses it."
                }
            }),
            json!(["index", "option_index"]),
        ),
        tool(
            "game_debug_inbox_fields",
            "List every property the game exposes for the first inbox message, with its value. \
             Use it to discover fields the named tools do not cover. Read-only.",
            json!({}),
        ),
        tool(
            "save_next_match",
            "Report the club's next match and the one after it: date, kick-off, competition id, \
             opponent, venue and stadium, from the save's fixture list. Only the first team's \
             matches count unless team_slot names another squad (U21, U18, B team). Read-only.",
            json!({
                "save": {
                    "type": "string",
                    "description": "Path to a save; omit to use the newest save on this machine."
                },
                "club": {
                    "type": "string",
                    "description": "Club name, short name or uid; omit for the club the save says you manage. A name that matches no club is invalid_argument."
                },
                "team_slot": {
                    "type": "integer",
                    "minimum": 0,
                    "default": 0,
                    "description": "Which of the club's teams: 0 is the first team (default); higher slots are its reserve and youth teams."
                }
            }),
        ),
        // squad
        tool(
            "save_squad_list",
            "List the players in one squad of the managed club, with the player UIDs the other \
             tools take.",
            json!({
                "save": {
                    "type": "string",
                    "description": "Path to the save to read; the newest save on this machine when omitted."
                },
                "club": {
                    "type": "string",
                    "description": "Club name or FM club UID; the managed club when omitted."
                },
                "limit": {
                    "type": "integer", "minimum": 1, "maximum": 200, "default": 100,
                    "description": "How many players to return, best ability first."
                }
            }),
        ),
        tool(
            "save_squad_analyze",
            "Summarise one squad of the managed club by depth, ability, contract situation or \
             development, with the weakest positions named.",
            json!({
                "save": {
                    "type": "string",
                    "description": "Path to the save to read; the newest save on this machine when omitted."
                },
                "club": {
                    "type": "string",
                    "description": "Club name or FM club UID; the managed club when omitted."
                }
            }),
        ),
        tool(
            "save_squad_planner_read",
            "Read the human manager's squad planner from the save: three seasons of 27 numbered \
             depth slots, with player names, ages, positions and current ability resolved. Read-only.",
            json!({
                "save": {
                    "type": "string",
                    "description": "Path to the save to read; the newest save on this machine when omitted."
                },
                "season_offset": {
                    "type": "integer", "minimum": 0, "maximum": 2,
                    "description": "Filter to one season: 0 for current, 1 for next, 2 for the season after; omit for all three."
                }
            }),
        ),
        tool(
            "save_training_read",
            "Read the managed club's weekly training calendars and mentoring groups from the save. \
             Read-only.",
            json!({
                "save": {
                    "type": "string",
                    "description": "Path to the save to read; the newest save on this machine when omitted."
                },
                "team_slot": {
                    "type": "integer", "minimum": 0,
                    "description": "Filter to one team slot of the managed club (0 for first team); omit for all teams."
                }
            }),
        ),
        tool(
            "save_facilities_read",
            "Read a club's corporate facilities rating and its affiliate club groups from the save. \
             Read-only.",
            json!({
                "save": {
                    "type": "string",
                    "description": "Path to the save to read; the newest save on this machine when omitted."
                },
                "club": {
                    "type": "string",
                    "description": "Club name or FM club UID; the managed club when omitted."
                }
            }),
        ),
        tool(
            "save_staff_list",
            "List a club's staff from the save, grouped by department (coaching, recruitment, \
             medical, board, other) with ability, job, wage, contract end and attributes. Read-only.",
            json!({
                "save": {
                    "type": "string",
                    "description": "Path to the save to read; the newest save on this machine when omitted."
                },
                "club": {
                    "type": "string",
                    "description": "Club name or FM club UID; the managed club when omitted."
                },
                "department": {
                    "type": "string",
                    "enum": ["coaching", "recruitment", "medical", "board", "other"],
                    "description": "Filter to one staff department; omit for all departments."
                },
                "limit": {
                    "type": "integer", "minimum": 1, "maximum": 200, "default": 100,
                    "description": "Maximum number of staff members to return, highest ability first."
                }
            }),
        ),
        tool(
            "save_youth_and_loans_list",
            "List a club's youth and reserve players (non-first-team slots and affiliate B-teams), \
             players out on loan at other clubs, and players loaned in, from the save. Read-only.",
            json!({
                "save": {
                    "type": "string",
                    "description": "Path to the save to read; the newest save on this machine when omitted."
                },
                "club": {
                    "type": "string",
                    "description": "Club name or FM club UID; the managed club when omitted."
                },
                "limit": {
                    "type": "integer", "minimum": 1, "maximum": 200, "default": 100,
                    "description": "Maximum number of players returned per section, highest ability first."
                }
            }),
        ),
        tool(
            "save_staff_search",
            "Search staff across the entire save by department, job, minimum current ability, \
             maximum wage, free-agent status and specific coaching/scouting/medical attributes, \
             sorted strongest first. Read-only.",
            json!({
                "save": {
                    "type": "string",
                    "description": "Path to the save to read; the newest save on this machine when omitted."
                },
                "department": {
                    "type": "string",
                    "enum": ["coaching", "recruitment", "medical", "board", "other"],
                    "description": "Filter to one staff department."
                },
                "job": {
                    "type": "string",
                    "description": "Filter by exact staff job label (for example scout, coach, physio, assistant_manager, director_of_football)."
                },
                "min_ability": {
                    "type": "integer", "minimum": 1, "maximum": 200,
                    "description": "Minimum current ability."
                },
                "max_wage": {
                    "type": "integer", "minimum": 0,
                    "description": "Maximum weekly wage in euros."
                },
                "free_agent": {
                    "type": "boolean",
                    "description": "true for staff with no contract, false for staff under contract; omit for both."
                },
                "attribute": {
                    "type": "string",
                    "description": "Require a specific staff attribute (for example judging_player_ability, physiotherapy, tactical_knowledge, working_with_youngsters)."
                },
                "min_attribute": {
                    "type": "integer", "minimum": 1, "maximum": 100,
                    "description": "Minimum value (1-100 internal scale, where 5 per displayed point) for the attribute filter (default 1)."
                },
                "include_own_club": {
                    "type": "boolean", "default": false,
                    "description": "Include staff already at the managed club (default false)."
                },
                "limit": {
                    "type": "integer", "minimum": 1, "maximum": 100, "default": 25,
                    "description": "Maximum number of staff members to return."
                }
            }),
        ),
        // tactics
        tool(
            "save_tactics_read",
            "Read a club's stored tactics: formation, mentality, team instructions and the \
             selected lineup for each slot the save holds.",
            json!({
                "save": {
                    "type": "string",
                    "description": "Path to the save to read; the newest save on this machine when omitted."
                },
                "club": {
                    "type": "string",
                    "description": "Club name or FM club UID; the managed club when omitted."
                }
            }),
        ),
        tool(
            "game_tactics_set",
            "Change the managed club's active tactic. Supply at least one of formation, mentality, \
             pressing_intensity, passing_directness, or tempo; fields that are omitted keep their \
             current value. Mentality is applied through the active tactic's live mentality \
             selector (mentality-tweaked-state -> MentalitiesEditCardOptionList) and verified \
             against its read-back text. To change another slot, make it active first.",
            json!({
                "formation": {
                    "type": "string",
                    "enum": ["4-4-2", "4-4-1-1", "4-2-3-1", "4-3-3", "4-1-4-1", "4-1-2-1-2", "4-3-1-2", "3-5-2", "3-4-3", "3-1-4-2", "5-3-2", "5-2-1-2"],
                    "description": "The shape to play, written as defence-midfield-attack lines."
                },
                "mentality": {
                    "type": "string",
                    "enum": ["very_defensive", "defensive", "cautious", "balanced", "positive", "attacking", "very_attacking"],
                    "description": "The overall risk the team takes, from very defensive to very attacking."
                },
                "pressing_intensity": {
                    "type": "string",
                    "enum": ["much_lower", "lower", "standard", "higher", "much_higher"],
                    "description": "How hard the team closes down opponents, relative to standard."
                },
                "passing_directness": {
                    "type": "string",
                    "enum": ["much_shorter", "shorter", "standard", "longer", "much_longer"],
                    "description": "How direct the team passes, from much shorter to much longer."
                },
                "tempo": {
                    "type": "string",
                    "enum": ["much_lower", "lower", "standard", "higher", "much_higher"],
                    "description": "How quickly the team moves the ball, relative to standard."
                }
            }),
        ),
        tool(
            "game_open_panel",
            "Open a game-world screen through the game's own OpenPrimaryTabEvent, without a \
             click. panel names one of the PanelID assets the game has loaded (for example \
             FullScreenTeamSelection for the team selection and tactics screen, SquadScreen, \
             TrainingScreen), by exact name or numeric id. Without a panel, or with text that \
             matches no name exactly, nothing is sent and the reply lists the loaded panels \
             containing that text. The reply reports dispatch; a screen's own read confirms it.",
            json!({
                "panel": {
                    "type": "string",
                    "description": "Exact PanelID asset name or numeric id; omit or give partial text to list."
                }
            }),
        ),
        tool(
            "game_quick_pick",
            "Let the game choose the eleven and the bench with its own quick pick (the screen's \
             \"Escolha Rápida\") and confirm it by reading the selection back: the reply is the \
             pitch (selection indexes 0-10) and the bench, each with the identity \
             game_lineup_set takes. Pass mode (0..6, alias such as quick_pick, unrestricted, \
             rotate, youth, manage_starting_xi, pick_roles, clear, or menu label) to use the \
             Quick Pick dropdown modes, or list_only: true to list the available dropdown modes.",
            json!({
                "mode": {
                    "type": ["integer", "string"],
                    "description": "Optional Quick Pick dropdown mode: 0-based index (0..6), canonical alias (quick_pick, unrestricted, rotate, youth, manage_starting_xi, pick_roles, clear), or PT/EN menu label. Omit for default Quick Pick."
                },
                "list_only": {
                    "type": "boolean",
                    "default": false,
                    "description": "Only list the available Quick Pick dropdown options without changing the lineup."
                }
            }),
        ),
        tool(
            "game_roles_read",
            "Read every pitch slot's tactical role in both phases: in_possession (the table's \
             \"Função CPB\", the game's IPRole) and out_of_possession (\"Função SPB\", OOPRole), \
             each as {role, value}: the game's enum name (for example InsideFullBack, \
             OPPressingFullBack) and the raw bit it stores. role is null for a value no known role \
             uses. Read-only and language-independent; works whichever tactic is active. It does \
             not say whether a role is the position's or personalised for the player; \
             game_role_set reports that. Requires the team selection screen (game_open_panel \
             FullScreenTeamSelection).",
            json!({}),
        ),
        tool_requiring(
            "game_role_set",
            "Set one pitch slot's tactical role in one phase, through the role card the team \
             selection table's role cell opens, and confirm it by reading the roles back. role is \
             the label the card shows (any language, ignoring case and accents) or the enum name \
             game_roles_read reports (taken only when the card is in Portuguese). A role the card \
             does not offer is refused with the card's options. scope position (the default) \
             sets the role for every player in the slot's position and drops a personalised one; \
             player personalises it for the slot's player only. The reply has before, after, the \
             card's options, the scope shown before, and any other slot the change moved \
             (also_changed). It fails as not_confirmed when the read-back does not show the role, \
             after putting the original back. The card is closed on every path. Requires the team \
             selection screen (game_open_panel FullScreenTeamSelection).",
            json!({
                "slot": {
                    "type": "integer",
                    "minimum": 0,
                    "maximum": 10,
                    "description": "The pitch slot's selection index, 0 the goalkeeper to 10, as game_roles_read numbers it."
                },
                "phase": {
                    "type": "string",
                    "enum": ["in_possession", "out_of_possession"],
                    "description": "in_possession for the role with the ball (Função CPB), out_of_possession without it (Função SPB)."
                },
                "role": {
                    "type": "string",
                    "description": "The role's label as the card shows it (for example Lateral Invertido), or its enum name (InsideFullBack) on a Portuguese card."
                },
                "scope": {
                    "type": "string",
                    "enum": ["position", "player"],
                    "default": "position",
                    "description": "position: every player in the slot's position; player: only the slot's player (the card's Personalizado)."
                }
            }),
            json!(["slot", "phase", "role"]),
        ),
        tool_requiring(
            "game_player_instructions_read",
            "Read a pitch slot's player instructions in one phase, through PlayerInstructionsCard \
             (\"Instruções de Jogador\" on the role card), then close both cards. Reports every \
             instruction group (for example AttackingWidth, Shooting, PassingRisk) with its \
             current value and whether it is editable for the current role. Requires the team \
             selection screen (game_open_panel FullScreenTeamSelection).",
            json!({
                "slot": {
                    "type": "integer",
                    "minimum": 0,
                    "maximum": 10,
                    "description": "The pitch slot's selection index, 0 the goalkeeper to 10, as game_roles_read numbers it."
                },
                "phase": {
                    "type": "string",
                    "enum": ["in_possession", "out_of_possession"],
                    "description": "in_possession for instructions with the ball, out_of_possession without it."
                },
                "scope": {
                    "type": "string",
                    "enum": ["position", "player"],
                    "default": "position",
                    "description": "position: every player in the slot's position; player: only the slot's player."
                }
            }),
            json!(["slot", "phase"]),
        ),
        tool_requiring(
            "game_player_instructions_set",
            "Set one or more player instructions for a pitch slot in one phase through \
             PlayerInstructionsCard (\"Instruções de Jogador\" on the role card), stepping each \
             group to the requested value and confirming by read-back, then close both cards. \
             Locked groups are refused; unknown values restore the original value and return the \
             group's available options. Requires the team selection screen (game_open_panel \
             FullScreenTeamSelection).",
            json!({
                "slot": {
                    "type": "integer",
                    "minimum": 0,
                    "maximum": 10,
                    "description": "The pitch slot's selection index, 0 the goalkeeper to 10, as game_roles_read numbers it."
                },
                "phase": {
                    "type": "string",
                    "enum": ["in_possession", "out_of_possession"],
                    "description": "in_possession for instructions with the ball, out_of_possession without it."
                },
                "scope": {
                    "type": "string",
                    "enum": ["position", "player"],
                    "default": "position",
                    "description": "position: every player in the slot's position; player: only the slot's player."
                },
                "instructions": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "group": {"type": "string"},
                            "value": {"type": "string"}
                        },
                        "required": ["group", "value"]
                    },
                    "description": "List of {group, value} instructions to set (for example {\"group\": \"AttackingWidth\", \"value\": \"Normal\"})."
                }
            }),
            json!(["slot", "phase", "instructions"]),
        ),
        tool(
            "game_lineup_read",
            "Read the lineup of the tactic bound to the tactics screen. The pitch result reads \
             the screen's position records and gives each slot's name, player identity and empty \
             state when known. Its filled count covers the pitch records only. The top-level \
             slots and counts come from the tactic's property channels and may cover a different \
             set of slots. A null count means the read could not determine it. This call is \
             read-only and requires the team selection screen (game_open_panel \
             FullScreenTeamSelection); it refuses otherwise. game_team_sheet reads the same \
             lineup by name.",
            json!({}),
        ),
        tool_requiring(
            "game_lineup_set",
            "Put a player into one team selection slot, the pick a slot's dropdown sends, and \
             confirm it by reading the selection back. The player is a person identity from \
             game_people (identities change between game sessions); the slot is its selection \
             index, 0 the goalkeeper to 10, 11 and up the bench. The player must be in the \
             selection the screen has bound (a game_people row); any other is refused unsent. \
             A player already selected \
             swaps with the slot's occupant, and the reply names who moved where. It fails as \
             not_confirmed when the selection does not show the player in the slot. Requires the \
             team selection screen (game_open_panel FullScreenTeamSelection).",
            json!({
                "player": {
                    "type": "string",
                    "description": "A person identity as game_people reports it (its person field), for example 825307168:28,1198877028:6526219,1685218662:16779581."
                },
                "slot": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "The slot's selection index, as game_people's selection_index numbers it: 0-10 the pitch, 11 and up the bench."
                }
            }),
            json!(["player", "slot"]),
        ),
        tool_requiring(
            "game_lineup_clear",
            "Take whoever holds one team selection slot out of the selection, the clear a slot's \
             dropdown sends (\"Remove from position\"), and confirm it by reading the selection \
             back. The slot is its selection index, 0 the goalkeeper to 10, 11 and up the bench. \
             An empty slot sends nothing. It fails as not_confirmed when the slot still holds a \
             person. Requires the team selection screen (game_open_panel \
             FullScreenTeamSelection).",
            json!({
                "slot": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "The slot's selection index, as game_people's selection_index numbers it: 0-10 the pitch, 11 and up the bench."
                }
            }),
            json!(["slot"]),
        ),
        tool(
            "game_team_sheet",
            "Read the team selection screen's player table by name: the eleven (selection \
             indexes 0-10, each with its pitch position and role abbreviations), the bench (S1 \
             to S9, selection index 10 + n) and the players left out, each with shirt number, \
             positions, status badge (for example NIn not registered, Les injured), goals, \
             assists and average rating. Selected players carry the person identity \
             game_lineup_set takes. Read-only; requires the team selection screen \
             (game_open_panel FullScreenTeamSelection).",
            json!({}),
        ),
        tool(
            "game_squad_register",
            "Register players for the competition on the open squad registration card (a \
             signing message's \"Inscrição do Plantel\" action or a registration inbox blocker), \
             or ask the assistant to pick the squad (ask_assistant: true), then with apply: true \
             send the list (also when nothing changed: a new signing arrives ticked, and only \
             sending the list answers his message); apply: false (default) previews without \
             sending. Each row is found by name, set, and read back. A locked row (a loanee, a \
             closed window) is refused. The reply gives each player's registration, the card's \
             quota lines and whether the list was sent. A player left unregistered shows NIn in \
             the team sheet and cannot be picked.",
            json!({
                "players": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Player names as the card shows them (full, or initial and last name). Optional when ask_assistant is true."
                },
                "ask_assistant": {"type": "boolean", "description": "Ask the assistant to pick the squad registration (CanAskAssistant) before any explicit players overrides and confirmation (default false)."},
                "register": {"type": "boolean", "description": "true (default) to register, false to take off the list."}
            }),
        ),
        tool(
            "game_squad_numbers_set",
            "Give players shirt numbers on the open squad numbers screen (a signing message's \
             \"Atribuir Numeração\" action or a squad numbers inbox blocker), or ask the \
             assistant to auto-assign them (ask_assistant: true), then with apply: true send the \
             numbers (also when nothing changed); apply: false (default) previews without sending. \
             Each explicit row is found by name, its number picked from its own list, and read \
             back. A number another player wears is refused unsent, naming the holder and listing \
             the free numbers.",
            json!({
                "numbers": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {"type": "string"},
                            "number": {"type": "integer", "minimum": 1, "maximum": 99}
                        },
                        "required": ["name", "number"]
                    },
                    "description": "The players and the numbers they should wear. Optional when ask_assistant is true."
                },
                "ask_assistant": {"type": "boolean", "description": "Ask the assistant to auto-assign squad numbers before any explicit overrides and confirmation (default false)."}
            }),
        ),
        tool(
            "game_people",
            "List the persons the open game screens have bound, read from the game's bindings \
             without a click: one row per person, with the identity game_lineup_set takes, \
             player_index, selection_index (0-10 the pitch slots, 11 and up the bench on the \
             team selection screen) and the bound records' text and number entries by the \
             game's property names. With the team selection screen open (game_open_panel \
             FullScreenTeamSelection) the rows are the eleven and the bench. filter keeps \
             records whose bindings path contains the text.",
            json!({
                "filter": {
                    "type": "string",
                    "description": "Keep only rows whose bindings path contains this text."
                }
            }),
        ),
        // transfers
        tool(
            "save_transfers_search",
            "Search for players the club could sign, filtered by name, position, age, fee, \
             current ability, nationality, league and contract expiry. Players of clubs of the \
             other gender are left out, and the strongest are returned first. Every filter is \
             optional and combines with the others.",
            json!({
                "name": {
                    "type": "string",
                    "description": "Full or partial player name; omit to search by the other filters."
                },
                "position": {
                    "type": "string",
                    "enum": ["goalkeeper", "centre_back", "left_back", "right_back", "defensive_midfielder", "central_midfielder", "attacking_midfielder", "left_winger", "right_winger", "striker"],
                    "description": "The player's preferred position."
                },
                "max_age": {
                    "type": "integer", "minimum": 15, "maximum": 50,
                    "description": "Oldest age to include, in years."
                },
                "max_fee": {
                    "type": "integer", "minimum": 0,
                    "description": "Highest transfer fee to include, in whole currency units; 0 limits the search to free transfers."
                },
                "min_ability": {
                    "type": "integer", "minimum": 1, "maximum": 200,
                    "description": "Lowest current ability to include, on Football Manager's 1-200 scale."
                },
                "domestic_only": {
                    "type": "boolean",
                    "description": "Only players with the nationality of the club's country (first or second nationality), who take no international roster slot."
                },
                "league": {
                    "type": "string", "minLength": 1,
                    "description": "Exact case-insensitive division name, unique in FM_SCOUTR_NAMES or the app's names.csv (database_id,name). Only other clubs with confirmed first-team membership in the active season. Requires dated fixtures and promotion/relegation rules; closed leagues such as MLS, off-season and ambiguous data are unsupported. Combines with contract_expiry_months; requires fog of war off."
                },
                "contract_expiry_months": {
                    "type": "integer", "minimum": 1, "maximum": 24,
                    "description": "Include only other clubs' current contracts with a verified expiry between the in-game save date and this many calendar months later (inclusive). Excludes loanees and unverified dates. This is offline scouting, not a fog-of-war-safe live result."
                },
                "limit": {
                    "type": "integer", "minimum": 1, "maximum": 100, "default": 20,
                    "description": "Maximum number of players to return."
                }
            }),
        ),
        // contracts
        // match
        // club
        tool(
            "game_board_requests",
            "Read the board requests the managed club currently carries, through the live club \
             chain: each request's name, dates, status and outcome as the game reports them. \
             Read-only: it opens property channels and never sends an event. Asking the board \
             for a change is a write and is not wired yet.",
            json!({}),
        ),
        tool(
            "game_club_vision_read",
            "Open ClubVisionCard (ClubScreen -> Visão do Clube) and read the board's overall \
             grade, board and supporters mood, club culture, current season objectives (with \
             importance and progress) and recent board highlights/criticisms. Read-only.",
            json!({}),
        ),
        tool(
            "game_club_vision_negotiate",
            "Read and drive ClubVisionNegotiationCard (opened from the offseason board vision \
             meeting via game_inbox_open_action with action \"Negociar\"/\"Negotiate\"): inspect \
             board messages, club-vision and 5-year-plan objectives (with importance and whether \
             each is removable), remove/suggest/undo/reset/confirm objectives, select per-competition \
             season expectations with live budget preview (Stage 2), and advance or finish the \
             meeting. Pass action \"read\" (default) to inspect; pass apply: true to execute.",
            json!({
                "action": {
                    "type": "string",
                    "enum": ["read", "remove", "suggest", "confirm", "select_expectation", "next", "finish", "undo", "reset"],
                    "default": "read",
                    "description": "Action to perform on ClubVisionNegotiationCard (default \"read\")."
                },
                "tab": {
                    "type": "string",
                    "enum": ["vision", "five_year_plan"],
                    "description": "Optional Stage 1 tab to switch to before reading or acting."
                },
                "objective": {
                    "type": ["integer", "string"],
                    "description": "For action \"remove\": 0-based index or name substring of a removable objective."
                },
                "competition": {
                    "type": "string",
                    "description": "For action \"select_expectation\": competition name substring (defaults to first competition)."
                },
                "expectation": {
                    "type": ["integer", "string"],
                    "description": "For action \"select_expectation\": 0-based option index or label substring."
                },
                "apply": {
                    "type": "boolean",
                    "default": false,
                    "description": "Dry-run preview by default (false); set true to press the control."
                }
            }),
        ),
        tool(
            "game_season_expectations_set",
            "Read and set per-competition Season Expectations (\"Expectativas da Época\" / \
             \"Mudar Expectativas da Época\") in an inbox message, inspecting live transfer and \
             wage budget previews, pressing chosen competition expectation options, and optionally \
             confirming the inbox decision. Dry-run by default (apply: false).",
            json!({
                "index": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "Optional inbox message index; defaults to the currently open message."
                },
                "selections": {
                    "type": "array",
                    "description": "Optional list of {competition, expectation} choices to select before confirming.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "competition": {
                                "type": "string",
                                "description": "Competition name substring (e.g. \"Liga Portugal\", \"UEFA Conference League\")."
                            },
                            "expectation": {
                                "type": ["integer", "string"],
                                "description": "0-based option index or label substring."
                            }
                        },
                        "required": ["expectation"]
                    }
                },
                "submit_decision": {
                    "type": "boolean",
                    "default": true,
                    "description": "When apply is true, also press the inbox Confirm decision (default true; set false to preview updated budgets first)."
                },
                "apply": {
                    "type": "boolean",
                    "default": false,
                    "description": "Dry-run preview by default (false); set true to apply selections and confirm."
                }
            }),
        ),
        tool(
            "game_squad_bonuses_set",
            "Read and set collective squad win bonuses (low / normal / high) per competition \
             (league, cups, continental) on the inbox \"Prémios colectivos a serem decididos\" / \
             \"Squad Bonuses\" message (CollectiveWinBonusBlocks), and optionally confirm the \
             inbox decision. Dry-run by default (apply: false).",
            json!({
                "index": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "Optional inbox message index; defaults to the currently open message."
                },
                "league": {
                    "type": "string",
                    "description": "Optional league bonus tier: low (fraco), normal, or high (alto)."
                },
                "cups": {
                    "type": "string",
                    "description": "Optional domestic cups bonus tier: low (fraco), normal, or high (alto)."
                },
                "continental": {
                    "type": "string",
                    "description": "Optional continental competition bonus tier: low (fraco), normal, or high (alto)."
                },
                "submit_decision": {
                    "type": "boolean",
                    "default": true,
                    "description": "When apply is true, also press the inbox Confirm decision (default true)."
                },
                "apply": {
                    "type": "boolean",
                    "default": false,
                    "description": "Dry-run preview by default (false); set true to select tiers and confirm."
                }
            }),
        ),
        tool(
            "game_finances_read",
            "Open ClubFinancesCard (ClubScreen -> Finanças / Finances) and read live overall \
             balance, season profit/loss projection, transfer/wage/scouting budgets, and monthly \
             income and expenditure breakdowns. Read-only and fog-of-war safe (no save file needed).",
            json!({}),
        ),
        tool(
            "game_club_facilities_read",
            "Open ClubFacilitiesCard (Infra-estruturas) and ClubAffiliatesCard (Clubes Parceiros) \
             under ClubScreen -> Perfil do clube and read stadium, training, youth facilities and \
             affiliated clubs live. Read-only.",
            json!({}),
        ),
        tool(
            "game_board_request_make",
            "Open ClubVisionCard -> Fazer Pedido à Direcção to list all available board request \
             categories and requests (expanding each ChildDropdown submenu), or submit a specific \
             request (by passing `request`, and optionally `category`) and confirm the resulting \
             GenericModalDialog.",
            json!({
                "request": {
                    "type": "string",
                    "description": "Optional request label (case-insensitive exact or substring match) to submit; omit to list all available board requests."
                },
                "category": {
                    "type": "string",
                    "description": "Optional category name filter (e.g. Finanças, Equipa Técnica, Estádio, Rede)."
                }
            }),
        ),
        tool(
            "game_budget_adjust",
            "Open ClubBudgetAdjustmentDialog to read or adjust transfer/wage budgets \
             (kind: \"transfer_wage\", default) or scouting/transfer budgets \
             (kind: \"scouting\", via ClubFinancesCard -> Adjust Scouting Budget) via slider ratio \
             (0.0 to 1.0), and confirm (apply: true) or cancel (apply: false, default).",
            json!({
                "kind": {
                    "type": "string",
                    "enum": ["transfer_wage", "scouting"],
                    "description": "Which budget slider to open: transfer_wage (default) or scouting (Scouting <-> Transfer budget)."
                },
                "ratio": {
                    "type": "number", "minimum": 0.0, "maximum": 1.0,
                    "description": "Optional slider position from 0.0 to 1.0; omit to read current budgets only."
                }
            }),
        ),
        tool(
            "game_mls_read",
            "Read MLS league-specific rules from the game's own panels. view: \"league_specific\" \
             (default) reads salary cap, transfer budget with General/Targeted Allocation Money \
             and player slots; \"draft_allocations\" reads SuperDraft picks by year and round; \
             \"trade_values\" reads estimated draft-pick trade values; \"waiver_list\" reads the \
             players found and waiver pick order. Read-only.",
            json!({
                "view": {
                    "type": "string",
                    "enum": ["league_specific", "draft_allocations", "trade_values", "waiver_list"],
                    "default": "league_specific",
                    "description": "Which MLS panel to read."
                }
            }),
        ),
        tool_requiring(
            "game_mls_salary_cap_adjust",
            "Open an MLS player's Contract -> Adjust Salary Cap Impact dialog, preview a GAM \
             buy-down by target cap_impact_pw (euros per week) or slider step, and with apply: true \
             confirm it and read the new cap impact and GAM balance back from a reopened dialog. \
             Without apply the slider is previewed and the dialog cancelled.",
            json!({
                "player": {
                    "type": "string",
                    "minLength": 1,
                    "description": "The player's name as the game shows it, for example \"Duncan McGuire\"."
                },
                "cap_impact_pw": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "Target weekly salary-cap impact in euros; the tool picks the slider step whose preview shows it."
                },
                "step": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "Raw slider step from 0 to the maximum step the dialog reports."
                }
            }),
            json!(["player"]),
        ),
        tool(
            "game_mls_draft",
            "Open the MLS draft room (CompetitionTransfersDraftTool) and read its round, next \
             club, available actions and visible prospects, or run one of its action buttons: \
             see_next_pick, skip_to_next_pick, complete_draft or pass. draft_player selects a \
             named prospect row (scrolling the virtualised prospect table if needed) and presses \
             Draft; auto_draft asks the Assistant's Pick menu for a recommendation, selects the \
             recommended prospect and presses Draft. With apply: false (default) the action is \
             previewed without drafting; with apply: true it is pressed and the draft room state \
             is read back.",
            json!({
                "action": {
                    "type": "string",
                    "enum": ["read", "see_next_pick", "skip_to_next_pick", "complete_draft", "pass", "draft_player", "auto_draft"],
                    "default": "read",
                    "description": "read (default), see_next_pick, skip_to_next_pick, complete_draft, pass, draft_player (with player) or auto_draft (with optional pick)."
                },
                "player": {
                    "type": "string",
                    "minLength": 1,
                    "description": "draft_player only: the prospect name as the draft table shows it, for example \"Nguyen Manh Hung\"."
                },
                "pick": {
                    "type": "string",
                    "minLength": 1,
                    "description": "auto_draft only, optional: an entry label from the Assistant's Pick menu (for example a position or list type); omitted, the first enabled entry is chosen."
                }
            }),
        ),
        tool(
            "game_mls_contract_budget",
            "Apply an MLS GAM or TAM contract-budget adjustment to the open contract \
             negotiation when its salary-cap warning asks for one. With apply: false (default) \
             it only checks the open ContractNegotiationTool for the warning and reports the \
             planned allocation events; with apply: true it sends the game's own UseGam/UseTam, \
             increment, validate and set events to the bound ContractEditSessionReference and \
             verifies the salary-cap warning cleared. Finalise the contract with \
             game_contract_negotiate afterwards to commit the terms.",
            json!({
                "allocation": {
                    "type": "string",
                    "enum": ["gam", "tam"],
                    "default": "gam",
                    "description": "Which MLS allocation money to apply: gam (General Allocation Money) or tam (Targeted Allocation Money)."
                },
                "euros": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "Allocation amount in euros to validate with the game; required with apply: true."
                }
            }),
        ),
        tool_requiring(
            "game_mls_waiver_claim",
            "Open a player currently on CompetitionWaiverListTool, run Transfer -> Claim Player \
             From Waivers (preview unless apply: true), answer the confirmation dialog, and read \
             the waiver list back to verify the player left it.",
            json!({
                "player": {
                    "type": "string",
                    "minLength": 1,
                    "description": "The waiver-list player's name as the game shows it, for example \"Jonathan Sirois\"."
                }
            }),
            json!(["player"]),
        ),
        tool(
            "game_staff_responsibilities_read",
            "Open the Staff Responsibilities menu on ClubScreen (Responsabilidades) and read \
             every responsibility group, item, current assignee and whether it can be delegated \
             or taken over. Read-only.",
            json!({}),
        ),
        tool(
            "game_staff_advert_place",
            "Open JobCentreCard (RecruitmentScreen -> Mais -> Recrutamento de Equipa Técnica -> \
             Anúncios) and list all staff roles available under Colocar Anúncio (grouped by \
             department), or place a job advert for a matching `role` (and optional `department`).",
            json!({
                "role": {
                    "type": "string",
                    "description": "Optional role label (case-insensitive exact or substring match) to advertise; omit to list all available roles."
                },
                "department": {
                    "type": "string",
                    "description": "Optional department filter (e.g. Treino, Observação, Médico)."
                }
            }),
        ),
        tool_requiring(
            "game_staff_dismiss",
            "Open a club staff member's NonPlayerReport via ClubScreen -> Equipa Técnica -> \
             Todos os Funcionários, trigger Terminar Contrato (mode: terminate) or Rescisão \
             Amigável (mode: mutual), and confirm (apply: true) or cancel (apply: false, \
             default) the resulting GenericModalDialog.",
            json!({
                "staff": {
                    "type": "string",
                    "description": "Staff member name (case-insensitive exact or substring match)."
                },
                "mode": {
                    "type": "string",
                    "enum": ["terminate", "mutual"],
                    "default": "terminate",
                    "description": "Dismissal mode: terminate (Terminar Contrato) or mutual (Rescisão Amigável)."
                }
            }),
            json!(["staff"]),
        ),
        tool_requiring(
            "game_staff_responsibilities_set",
            "Toggle a staff responsibility on ClubScreen -> Responsabilidades by pressing its \
             \"Delegar\" or \"Assumir controlo\" button, confirming by reading the assignee back.",
            json!({
                "responsibility": {
                    "type": "string",
                    "description": "Responsibility name or unique substring from game_staff_responsibilities_read."
                }
            }),
            json!(["responsibility"]),
        ),
        tool_requiring(
            "game_staff_responsibility_assign",
            "Give one staff responsibility (ClubScreen -> Responsibilities popup) to a named \
             person through the row's staff dropdown. apply: false (default) opens the dropdown, \
             lists who it offers and closes it again, changing nothing; apply: true picks the \
             person, presses the popup's Confirm and reads the row back from a reopened popup. A \
             pick that does not show is undone with the popup's Reset. A disabled dropdown and \
             a name the dropdown does not offer are refused. Undo by assigning the previous \
             holder, which the reply reports under before.",
            json!({
                "responsibility": {"type": "string", "description": "The responsibility's name from game_staff_responsibilities_read; an exact name wins, else a substring that matches one row."},
                "person": {"type": "string", "description": "The staff member's name as the dropdown shows it."}
            }),
            json!(["responsibility", "person"]),
        ),
        tool_requiring(
            "game_staff_hire",
            "Search for a staff member in StaffSearchReport (RecruitmentScreen -> Mais -> \
             Recrutamento de Equipa Técnica -> Base de dados da equipa técnica), open their \
             NonPlayerReport -> Contrato -> Abordar Para Assinar, and read or act on the \
             ContractNegotiationTool (optional action: sign|cancel|suggest and wage).",
            json!({
                "staff": {"type": "string", "description": "Staff member name (e.g. from save_staff_search)."},
                "action": {"type": "string", "enum": ["sign", "cancel", "suggest"], "description": "Optional negotiation action to forward to game_contract_negotiate."},
                "wage": {"type": "integer", "description": "Optional weekly wage in euros to offer before acting."}
            }),
            json!(["staff"]),
        ),
        tool(
            "game_squad_dynamics_read",
            "Open SquadAtmosphereCard (SquadScreen -> Dinâmica -> Visão Geral) and read player \
             issues (severity, player, reason, support/oppose, promise), unhappy summary, social \
             groups and squad happiness. Read-only.",
            json!({}),
        ),
        tool_requiring(
            "game_player_talk",
            "Talk to one of your squad players via PlayerReport -> Dados Pessoais -> Interacção -> \
             QuickChatDynamicCard. Omit `topic` to list all available interaction categories and \
             topics; pass `topic` without `choices` to start the chat and read the available \
             statements; pass `choices` (1-based indices or substrings) or `auto: true` to speak \
             and close the conversation (Terminar conversa). A topic listed with `folder: true` \
             (Discutir Preocupações >) holds sub-topics: pass its `category` to list them, then \
             `topic` and `subtopic` to start one. A sub-topic that opens a player meeting \
             instead of a quick chat is handed to game_meeting.",
            json!({
                "player": {
                    "type": "string",
                    "description": "Squad player name as shown on SquadScreen."
                },
                "category": {
                    "type": "string",
                    "description": "Optional category filter (e.g. Elogiar, Conselho, Avisar)."
                },
                "topic": {
                    "type": "string",
                    "description": "Optional interaction topic to start (e.g. Elogiar conduta, Elogiar treinos/evolução). \"Topic > Sub-topic\" names a folder topic's sub-topic."
                },
                "subtopic": {
                    "type": "string",
                    "description": "Sub-topic of a folder topic (one listed with folder: true, e.g. under Discutir Preocupações) to start."
                },
                "choices": {
                    "type": "array",
                    "description": "Optional ordered list of choices (1-based integer index or substring) to speak once QuickChatDynamicCard is open."
                },
                "auto": {
                    "type": "boolean",
                    "default": false,
                    "description": "When true, automatically pick option 1 at each turn until Terminar conversa."
                }
            }),
            json!(["player"]),
        ),
        tool_requiring(
            "game_agent_interact",
            "List or run agent pre-negotiation interactions on a player's report (availability & wage/fee demands for external players, market interest or new contract discussions for own players, or salvaging failed contract talks) in English or Portuguese. Defaults to action: \"list\" (read-only). For interactive actions, apply defaults to false (dry-run verifying the menu entry without opening the chat); pass apply: true to open QuickChatDynamicCard and optionally step through choices (0-based index or label substring) while returning structured agent metadata, prompts, options, and demand lines.",
            json!({
                "player": {
                    "type": "string",
                    "description": "Player name (external or own squad)."
                },
                "action": {
                    "type": "string",
                    "enum": ["list", "availability", "market_interest", "discuss_contract", "salvage_talks"],
                    "description": "Agent interaction to list or run (default: \"list\")."
                },
                "choices": {
                    "type": "array",
                    "items": { "type": ["integer", "string"] },
                    "description": "Optional ordered list of dialogue choices (0-based option index or option label substring) to speak once QuickChatDynamicCard opens. Omit to inspect options and agent info."
                },
                "close": {
                    "type": "boolean",
                    "description": "When apply is true, close QuickChatDynamicCard cleanly after reading or speaking choices (default: false)."
                }
            }),
            json!(["player"]),
        ),
        tool_requiring(
            "game_player_action",
            "Open a player's report and its \"Acções\" menu: every action the game offers on \
             that player (squad moves, transfer status, loans, offering him to clubs, trades, \
             contract extension or release at the end of his contract, training, interaction). \
             Without path, read the menu: each first-level entry and, for folders, the entries \
             they list (read by hover, nothing is pressed). With path, walk those labels to one \
             action: apply: false (default) only checks it is offered and enabled; apply: true \
             runs it and accepts the confirmation dialog when one opens. Works for any player \
             the report can open, the club's own or another club's.",
            json!({
                "player": {
                    "type": "string",
                    "description": "The player's name, as save_squad_list or the player database shows it."
                },
                "path": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Whole menu labels, exactly as a read of the menu returned them (case aside), from the first level to the action; a partial label is refused with the labels it could mean. E.g. [\"Contrato\", \"Dispensar no final do contracto\"] or [\"Transferência\", \"Oferecer a Cubes Fora da MLS\"]. Omit to read the menu."
                }
            }),
            json!(["player"]),
        ),
        tool(
            "game_scout_team",
            "Scout a whole team or a batch of players through each player's report actions menu.              Pass either `players` (1-50 names) or `club` (with optional `save`) to read the squad              names from the save. mode short runs Scout Player (Any Scout - For 1 Week), full runs              Fully Scout (Any Scout - Until Extensive Knowledge), and assign uses Report -> Assign              Scout -> the named `scout`. Dry-run (apply: false, default) returns planned_count;              apply: true requires expect: planned_count, reports each player's dialog and stops              with completed/remaining details on the first failure. `path` overrides mode with an              explicit menu path.",
            json!({
                "players": {
                    "type": "array", "minItems": 1, "maxItems": 50,
                    "items": {"type": "string", "minLength": 1, "maxLength": 200},
                    "description": "1-50 distinct player names as the game shows them. Pass either players or club, not both."
                },
                "club": {
                    "type": "string", "minLength": 1,
                    "description": "Club name or uid to read squad names from the save. Pass either players or club, not both."
                },
                "save": {
                    "type": "string",
                    "description": "Optional save path used with club; the newest save when omitted."
                },
                "mode": {
                    "type": "string", "enum": ["short", "full", "assign"], "default": "short",
                    "description": "short: Scout Player (Any Scout - For 1 Week); full: Fully Scout (Any Scout - Until Extensive Knowledge); assign: Report -> Assign Scout -> scout."
                },
                "scout": {
                    "type": "string", "minLength": 1,
                    "description": "Exact scout menu label for mode assign, for example \"Pat Onstad (Director of Football)\"."
                },
                "path": {
                    "type": "array", "items": {"type": "string", "minLength": 1}, "minItems": 1,
                    "description": "Optional explicit action menu path overriding mode and scout."
                }
            }),
        ),
        tool(
            "game_scout_fixture",
            "Preview or dispatch the game's EventFmxHumanScoutFixture for the manager's bound \
             next fixture. Preview verifies the unique Human PersonReference and Human.Team.\
             NextFixture FixtureReference bindings without dispatching. apply: true dispatches \
             the event and compares MainTeam.ScoutedTeamReports before and after when readable, \
             reporting verified: true only when the list changed. Only the next fixture is \
             supported; fixture: \"next\" is the only accepted value.",
            json!({
                "fixture": {
                    "type": "string", "enum": ["next"], "default": "next",
                    "description": "Fixture to scout; only \"next\" is supported."
                }
            }),
        ),
        tool(
            "game_newgen_flags",
            "Read the NewGen flags the game binds on FM.UI.PersonReference records: UniqueId, \
             Regenerated (is_newgen) and IsPersonFemale (is_person_female). Read-only; nothing is \
             clicked, sent or written. screen current reads the open screen, player_database opens \
             the Player database first, squad opens the squad screen first.",
            json!({"screen":{"type":"string","enum":["current","player_database","squad"],"default":"current","description":"Which screen to read the bound person references from."},"limit":{"type":"integer","minimum":1,"maximum":64,"default":24,"description":"How many distinct bound person references to read in one call."}}),
        ),
        tool_requiring(
            "game_work_permit_read",
            "Return work permit/GBE eligibility, points, status, chance, costs, ESC and application data for the named player from the open PlayerReport (visible UI or bound native PersonReference). Missing evidence is not a refusal or approval.",
            json!({"player": {"type": "string", "description": "Name expected on the open PlayerReport. If the heading abbreviates it, the result reports the visible name, not a verified full identity.", "minLength": 1, "maxLength": 200}}),
            json!(["player"]),
        ),
        tool_requiring(
            "game_trial_read",
            "Read the named player’s rendered trial state, dates, club, offer and terms. Does not offer, terminate or withdraw a trial.",
            json!({"player": {"type": "string", "description": "Name expected on the open PlayerReport. If the heading abbreviates it, the result reports the visible name, not a verified full identity.", "minLength": 1, "maxLength": 200}}),
            json!(["player"]),
        ),
        tool_requiring(
            "game_trial_manage",
            "Offer a trial of one to four weeks, end an active trial, or withdraw a trial offer already sent, from the player's actions menu (Transferência → Período de Experiência → <N> Semana, Contrato → Terminar Teste, Transferência → Retirar Oferta de Teste). Writes are previewed unless apply is true; a write presses the entry, answers the game's dialog and reads the menu back until the entry is gone.",
            json!({"player": {"type": "string", "description": "Name expected on the open PlayerReport, as game_player_action takes it.", "minLength": 1, "maxLength": 200}, "action": {"type": "string", "description": "One operation only.", "enum": ["offer", "end", "withdraw"]}, "weeks": {"type": "integer", "description": "Trial length for action offer: the game offers 1 to 4 weeks only.", "minimum": 1, "maximum": 4}, "apply": {"type": "boolean", "description": "false (default) only checks the entry is offered and enabled; true runs it.", "default": false}}),
            json!(["player", "action"]),
        ),
        tool_requiring(
            "game_expiring_contracts_read",
            "Screen rendered Player Search rows for other clubs within an inclusive calendar-month window (optionally filtered by exact displayed league when a Division column is rendered). Automatically switches ViewDropdown to the Contract/Contrato view when the active view lacks contract expiry dates. When a virtualised results scroll view is visible, scrolls it to collect rows beyond the first viewport up to max_pages and reports pages_scanned/truncated. Does not change search filters or query hidden contracts.",
            json!({"league": {"type": "string", "description": "Optional exact displayed competition name (requires a Division column in the rendered view; omit to screen all rendered clubs in the Contract view).", "minLength": 1}, "managed_club": {"type": "string", "description": "Exact displayed name of your managed club; its players are excluded.", "minLength": 1}, "as_of": {"type": "string", "description": "Displayed in-game date in YYYY-MM-DD, not the computer clock.", "minLength": 10, "maxLength": 10}, "months": {"type": "integer", "minimum": 1, "maximum": 24, "default": 6, "description": "Inclusive calendar-month horizon, clipped to month end."}, "date_order": {"type": "string", "description": "Order used in FM for numeric dates with slashes; omit to accept ISO dates only.", "enum": ["dmy", "mdy"]}, "max_pages": {"type": "integer", "minimum": 1, "maximum": 200, "default": 20, "description": "Maximum result viewports to scan when the table has a virtualised scroll view."}}),
            json!(["managed_club", "as_of"]),
        ),
        tool_requiring(
            "game_shortlists_list",
            "Read the active shortlist name and selectable named shortlists from RecruitmentShortlistTool’s shortlist-selection-dropdown picker (or directly rendered EventFmxSetActiveShortlist buttons).",
            json!({}),
            json!([]),
        ),
        tool_requiring(
            "game_shortlist_select",
            "Switch to a uniquely named shortlist via RecruitmentShortlistTool’s shortlist-selection-dropdown picker (or directly rendered EventFmxSetActiveShortlist button) and verify the active title.",
            json!({"name": {"type": "string", "description": "Exact visible name from game_shortlists_list.", "minLength": 1, "maxLength": 200}}),
            json!(["name"]),
        ),
        tool_requiring(
            "game_shortlists_manage",
            "Create, clear, or delete a named shortlist on an open, unobscured RecruitmentShortlistTool. Create presses create-shortlist-button, sets the CreateShortlistDialog TextField with read-back, confirms Ok, and verifies the new active shortlist and selectable list. Clear selects the target shortlist if needed, chooses Clear Shortlist / Limpar Lista Preferencial in shortlist-options-dropdown, confirms GenericModalDialog (requires confirm_clear: true in addition to apply: true), and verifies zero rendered player rows. Delete selects the target custom shortlist if needed, chooses Delete Shortlist / Apagar Lista Preferencial in shortlist-options-dropdown, confirms GenericModalDialog (requires confirm_delete: true in addition to apply: true), and verifies removal. Note: FM27 build 27314995's shortlist-options-dropdown exposes Save/Load/Load into Current/Clear/Delete (no Rename Shortlist UI option).",
            json!({
                "action": {"type": "string", "enum": ["create", "delete", "clear"], "description": "Operation to perform on named shortlists."},
                "name": {"type": "string", "description": "Exact name of the shortlist to create, clear, or delete.", "minLength": 1, "maxLength": 200},
                "confirm_delete": {"type": "boolean", "description": "Separate irreversible deletion acknowledgement required for action=delete in addition to apply:true."},
                "confirm_clear": {"type": "boolean", "description": "Separate irreversible clear acknowledgement required for action=clear in addition to apply:true."}
            }),
            json!(["action", "name"]),
        ),
        tool_requiring(
            "game_opponent_report_read",
            "Read the open opponent report. Return a confirmed and bound next-opponent Overview without changing tabs. If Team Analysis is already selected, read its visible radar metrics without changing tab. If Formation Analysis is already selected, read supported historical usage tables, or the displayed 11-player lineup and literal formation/note for any valid pitch slot layout in Portuguese Dados Tácticos or English Tactical Data, or the named Portuguese Estilo Táctico Esperado or English Expected Tactical Style and its two visible headed instruction lists, when the corresponding subtab is selected. Do not change tabs or infer identities, roles, or style. If Goal Analysis is already selected, keep it open. Read the captured Portuguese Assist. or English Assists pane as literal headed type counts and owned visible prose, not canonical directions or spatial values. In the already-selected English or Portuguese Positions pane, read the two visible diagrams as headed position counts, including zeros. In the already-selected English or Portuguese Goals pane, read the seven visible Goal Times counts in each of the two explicitly headed panels. Never infer totals or directions; refuse unverified charts. If a captured English or Portuguese Set Piece Analysis is already selected, read only its owned preference pairs and prose without changing tab; omit unlabelled tile metrics. Otherwise select a visible analysis tab if needed. Report overview, radar metrics or tab text separately from identified structured sections.",
            json!({}),
            json!([]),
        ),
        tool_requiring(
            "game_finances_projection_read",
            "Read the open finances card, selecting Projections when available. When the overview shows only the season projection, it falls back to the native ClubReference projection references (EndOfSeasonOne/Two/Three for balance, turnover, expenditure, wage costs and transfer budget) plus NetDebt and TransferDebt, reporting a three-season horizon with complete_five_years false. Never infer annual rows from the overview season projection, or zero from missing debt.",
            json!({}),
            json!([]),
        ),
        tool_requiring(
            "game_affiliates_manage",
            "Open Club → Affiliates when needed to list active affiliates, propose a uniquely visible candidate or cancel one exact existing partnership with explicit confirmation.",
            json!({"action": {"type": "string", "enum": ["list", "propose", "cancel"], "default": "list", "description": "Requested operation; list is read-only."}, "club": {"type": "string", "description": "Exact visible club for propose or cancel."}, "confirm_cancel": {"type": "boolean", "description": "Separate irreversible cancellation acknowledgement in addition to apply:true."}}),
            json!([]),
        ),
        tool_requiring(
            "game_playable_leagues_manage",
            "Inspect the open Add/Remove Leagues screen, or stage and confirm exactly one named league addition with no unrelated pending changes.",
            json!({"action": {"type": "string", "enum": ["list", "add"], "default": "list", "description": "List the rendered sections or add one competition."}, "league": {"type": "string", "description": "Exact rendered competition name for add."}}),
            json!([]),
        ),
        tool_requiring(
            "game_player_follow",
            "Follow or unfollow one exact player from the open profile. Verify the opposite action on the same player.",
            json!({"action": {"type": "string", "enum": ["follow", "unfollow"], "description": "Desired follow state."}, "player": {"type": "string", "description": "Exact name on the open profile."}}),
            json!(["action", "player"]),
        ),
        tool_requiring(
            "game_national_pool_read",
            "Read only rendered player links on the managed national pool or squad screen. The club Internationals page is not a national pool.",
            json!({"view":{"type":"string","description":"Currently visible national manager table: pool or squad.","enum":["pool","squad"],"default":"pool"}}),
            json!([]),
        ),
        tool_requiring(
            "game_national_squad_manage",
            "Call up or remove an exact visible player on the national manager screen; require positive read-back.",
            json!({"action":{"type":"string","description":"One operation only; writes are previewed unless apply is true.","enum":["call_up","remove"]},"player":{"type":"string","description":"Exact name in the visible pool or squad."}}),
            json!(["action", "player"]),
        ),
        tool_requiring(
            "game_inbox_mark",
            "Set read, unread or important using an inline action on one bound inbox row without opening that message.",
            json!({"message_id":{"type":"string","description":"Stable id from game_inbox_list (not its position)."},"action":{"type":"string","description":"One operation only; writes are previewed unless apply is true.","enum":["read","unread","important"]}}),
            json!(["action", "message_id"]),
        ),
        tool_requiring(
            "game_tactic_slot_manage",
            "Rename, duplicate or delete the active tactic slot. Select it first. Never delete the last tactic.",
            json!({"slot":{"type":"integer","description":"Currently active tactic slot, 1 through 3.","minimum":1,"maximum":3},"action":{"type":"string","description":"One operation only; writes are previewed unless apply is true.","enum":["rename","duplicate","delete"]},"new_name":{"type":"string","description":"Required only for rename."}}),
            json!(["action", "slot"]),
        ),
        tool_requiring(
            "game_team_selection_preset",
            "Save, load or rename a named team selection on its visible presets panel. Never overwrite an existing name.",
            json!({"name":{"type":"string","description":"Exact existing preset, or a new name for save."},"action":{"type":"string","description":"One operation only; writes are previewed unless apply is true.","enum":["save","load","rename"]},"new_name":{"type":"string","description":"Required only for rename."}}),
            json!(["action", "name"]),
        ),
        tool_requiring(
            "game_staff_adverts_manage",
            "List the managed club's visible active adverts, or remove one exact advert after checking the complete list. \
             On the open Staff Search Job Board in the observed Portuguese or English layout, list can instead show its two visible counters, without implying club ownership.",
            json!({"action":{"type":"string","description":"One operation only; writes are previewed unless apply is true.","enum":["list","remove"],"default":"list"},"advert":{"type":"string","description":"Exact title required only for remove."}}),
            json!([]),
        ),
        tool_requiring(
            "game_staff_advert_applicants",
            "Review the managed club's advert applicants from the native DebugJobCandidatesInfo property, \
             or dispatch one interview, selection or contract-decision event against a verified applicant \
             index. Fail-closed: nothing is sent while the game delivers no countable applicant list. \
             Dispatch confirms delivery only: the game's payload grammar for these events is unverified.",
            json!({"action":{"type":"string","description":"review is read-only; the other actions preview unless apply is true.","enum":["review","offer_interview","contract_decision","select"],"default":"review"},"candidate_index":{"type":"integer","minimum":0,"description":"0-based applicant index from action review; required for the write actions."},"expect_candidates":{"type":"integer","minimum":0,"description":"Optional count guard against the listed applicants."}}),
            json!([]),
        ),
        tool_requiring(
            "game_cup_draw",
            "Open the available cup draw, start it, draw the next team, or draw all. Each dispatch is sent only once and confirmed separately.",
            json!({"action":{"type":"string","description":"One operation only; writes are previewed unless apply is true.","enum":["open","start","next_team","draw_all"]}}),
            json!(["action"]),
        ),
        tool(
            "game_staff_read",
            "Browse the managed club's All Staff directory. Only rendered names and visible row cells, never hidden attributes. Scroll offsets are in the game's scroll units, not row numbers.",
            json!({
                "query":{"type":"string","description":"Optional text filter on the rendered name and visible row cells."},
                "scroll_offset":{"type":"integer","minimum":0,"description":"Optional scroll position in the UI list (0 = top)."}
            }),
        ),
        tool(
            "game_staff_search",
            "Open Recruitment > Staff Search. Optionally enter a name in FM's search filter; the game keeps that UI filter. Return only rendered rows, not save or unscouted records.",
            json!({
                "name":{"type":"string","minLength":1,"description":"Optional name filter to apply in the game's search dialog."},
                "query":{"type":"string","description":"Optional filter on the rendered name and row cells, e.g. a job label."},
                "scroll_offset":{"type":"integer","minimum":0,"description":"Optional scroll position in the rendered search results (0 = top)."}
            }),
        ),
        tool(
            "game_preferences_read",
            "Read the client's current Preferences -> Detailed -> Formats settings (language, currency, wage period, temperature, height, distances, date format/separator, numeric/finance formats) without mutating anything. Read-only.",
            json!({}),
        ),
        tool(
            "game_preferences_set",
            "Change client display preferences (language, currency, wages, temperature, height, short_distance, long_distance, date_format, date_separator, decimal_symbol, digit_grouping_symbol, positive_finance, negative_finance). Pass at least one field. Default (apply: false) previews without opening any panel. Apply uses a fresh Preferences card and verifies every updated value in a newly reopened card; refuses pre-existing unsaved edits.",
            json!({
                "language":{"type":"string","minLength":1,"description":"Exact language option as displayed in the game (e.g. English, Português)."},
                "currency":{"type":"string","minLength":1,"description":"Exact currency option as displayed in Formats -> Currency."},
                "wages":{"type":"string","minLength":1,"description":"Exact wage display period option as displayed in Formats -> Wages (e.g. Per Week, Per Year, Semanal, Anual)."},
                "temperature":{"type":"string","minLength":1,"description":"Exact temperature unit option as displayed in Formats -> Temperature."},
                "height":{"type":"string","minLength":1,"description":"Exact height unit option as displayed in Formats -> Height."},
                "short_distance":{"type":"string","minLength":1,"description":"Exact short distance unit option as displayed in Formats -> Short Distance."},
                "long_distance":{"type":"string","minLength":1,"description":"Exact long distance unit option as displayed in Formats -> Long Distance."},
                "date_format":{"type":"string","minLength":1,"description":"Exact date format option as displayed in Formats -> Dates -> Format."},
                "date_separator":{"type":"string","minLength":1,"description":"Exact date separator option as displayed in Formats -> Dates -> Separator."},
                "decimal_symbol":{"type":"string","minLength":1,"description":"Exact decimal symbol option as displayed in Formats -> Numerics -> Decimal Symbol."},
                "digit_grouping_symbol":{"type":"string","minLength":1,"description":"Exact digit grouping symbol option as displayed in Formats -> Numerics -> Digit Grouping Symbol."},
                "positive_finance":{"type":"string","minLength":1,"description":"Exact positive financial format option as displayed in Formats -> Finances -> Positive."},
                "negative_finance":{"type":"string","minLength":1,"description":"Exact negative financial format option as displayed in Formats -> Finances -> Negative."}
            }),
        ),
        tool(
            "game_reserve_teams_list",
            "List all non-first-team squads (Reserve, B-Team, U23, U21, U19, U18) for the managed club with their live team_id and subtabs. Fog-of-war safe and read-only.",
            json!({}),
        ),
        tool(
            "game_reserve_team_read",
            "Open and read a reserve, B-team, U21, or U18 section (squad, dynamics, training, individual_training, mentoring, training_intensity, coach_assignments, staff, fixtures, competitions) with strict team-ownership verification. Leaves the team's panel open for follow-up actions. Fog-of-war safe and read-only.",
            json!({
                "team": {
                    "type": "string",
                    "description": "Reserve/youth team name or alias (e.g. \"U21\", \"Sub-21\", \"U18\", \"B Team\", or exact name from game_reserve_teams_list)."
                },
                "team_id": {
                    "type": "integer",
                    "description": "Exact team_id from game_reserve_teams_list (overrides team name)."
                },
                "section": {
                    "type": "string",
                    "enum": ["squad", "dynamics", "training", "individual_training", "mentoring", "training_intensity", "coach_assignments", "staff", "fixtures", "competitions"],
                    "default": "squad",
                    "description": "Team sub-section to open and read (default squad)."
                }
            }),
        ),
        tool(
            "game_youth_candidates_read",
            "Open the squad screen's Camadas Jovens -> Candidatos da formação page and read the \
             youth intake. Before the intake day: the preview (verdict, and per position a \
             comment, the number of prospects and a grade). From the intake day: the candidates' \
             names, which game_player_action can act on. Also the club's facilities, its youth \
             teams' development levels and the staff's recommendations. Read-only.",
            json!({}),
        ),
        tool(
            "game_opposition_report_read",
            "Open Tácticas -> Adversário -> Relatório sobre os Oponentes, the analysts' report \
             on the next opponent. The overview (default) is parsed: next match, the opposing \
             manager (preferred formation, mentality, pressing, marking), notable players, \
             news, a summary and the performance radars with their verdicts. Any other tab \
             (Análise da Formação, Análise dos Golos, Análise das Bolas Paradas, Análise de \
             Equipa, Profund. do Plantel) is returned as its texts in order. Read-only.",
            json!({
                "tab": {"type": "string", "description": "Report tab title (substring); default the overview. The reply lists them under tabs."}
            }),
        ),
        tool(
            "game_data_hub_read",
            "Open Tácticas -> Central de Dados, the analysts' Data Hub on the club. Its first \
             tab (Conclusões Importantes) is parsed: the summary, the performance radars and \
             the highlight cards (title, verdict, comment, e.g. a player performing well above \
             average for his role). Any other tab (Último Jogo, Análises de Equipa, Análises de \
             Jogadores, Análise da Formação, Análise dos Golos, Análise das Bolas Paradas) is \
             returned as its texts in order. Read-only.",
            json!({
                "tab": {"type": "string", "description": "Tab title (substring); default the key conclusions. The reply lists them under tabs."}
            }),
        ),
        tool(
            "game_set_piece_routine",
            "On the Bolas Paradas screen (FullScreenTeamSelection), read the routines (Jogada N) \
             and the instruction each slot of the current routine has: A slots in the box \
             (Ameaças aéreas, Ameaças na grande área), C creators and D defensive recoverers \
             outside it, the D slots with a fallback instruction. Optionally choose the set \
             piece and scenario first (as game_set_pieces_manage does), switch the left/right side \
             (read from SetPieceSide via ui_bindings), create a routine from a template, \
             duplicate or remove the current one, or set one of its slots' instruction (or, with \
             secondary, its fallback) and confirm it by reading the row back. A wrong instruction \
             or template returns the options; an instruction the menu greys out, because another \
             slot holds one (as primary or secondary) that only a single slot may hold, is refused \
             with the slots holding it and the menu closed. Edits apply to the current routine. With routine, the numbered toggle of \
             another routine is clicked first by synthetic pointer events (game_ui_pointer's op: \
             the toggles are bare VisualElements with no bound events) and the routine's label \
             is read back; with action drag, slot's draggable row is dragged onto to_slot's the \
             same way, the slots are read back, and no change is refused; a drop moves one slot into \
             the target's category, which gives it an instruction of that category. An older \
             plugin without ui_pointer steps refuses both. With preview, \
             also read the starting-eleven preview across attacking/defending corners and free \
             kicks: which player takes each instruction (with number and position), the active \
             side (left/right), and the taker (for attacking routines); the preview is turned off \
             again. Which player fills a slot follows from the slot's category and the squad's \
             ranking for it (game_set_piece_priorities); the game moves instructions between \
             categories only by dragging (action drag).",
            json!({
                "set_piece_type": {"type": "string", "description": "Optional, chosen first: a type of the set-piece type menu: Cantos / Corners, or a type inside the Livres / Free Kicks or Lançamentos / Throw-Ins folder (Largo / Wide, Terço central / Middle Third), alone or as \"Folder / Type\". A folder alone or an unknown type returns every option."},
                "scenario": {"type": "string", "description": "Optional: attacking or defending, chosen first."},
                "side": {"type": "string", "enum": ["left", "right"], "description": "Optional: switch the pitch/preview side (left / right, Esquerdo / Direito) and confirm via SetPieceSide."},
                "action": {"type": "string", "enum": ["create", "duplicate", "remove", "drag"], "description": "Optional: create a new routine from template, duplicate the current one, remove the current one (its confirmation is accepted; the game allows it only with more than one), or drag slot's row onto to_slot's by synthetic pointer events (unproven live)."},
                "routine": {"type": ["string", "integer"], "description": "Optional: the number on a routine's toggle (1, 2...) to make current by a synthetic pointer click, read back from the routine label (unproven live)."},
                "to_slot": {"type": "string", "description": "For action drag: the slot code whose row slot's row is dropped on."},
                "steps": {"type": "integer", "minimum": 1, "maximum": 40, "default": 6, "description": "For action drag: how many pointer moves between the press and the release."},
                "template": {"type": "string", "description": "For create: the starting routine, e.g. Primeiro Poste (Efeito Para Fora); a wrong one returns the options."},
                "slot": {"type": "string", "description": "Slot code to change, e.g. A1, C2, D3."},
                "instruction": {"type": "string", "description": "The instruction label for slot, e.g. Atacar 2º Poste."},
                "secondary": {"type": "boolean", "default": false, "description": "true to set a D slot's fallback instruction instead."},
                "preview": {"type": "boolean", "default": false, "description": "true to also read the starting-eleven preview (player, number, position, instruction, side, taker)."}
            }),
        ),
        tool(
            "game_set_piece_priorities",
            "On the Bolas Paradas screen, open the Reordenar a sua equipa popup \
             (SetPieceInstructionPopupCard) from a category header and read how the squad is \
             ranked for one set-piece category (Ameaças Aéreas, Ameaças na Grande Área, \
             Criadores, Recuperadores Defensivos; defending has categories of its own): rank, \
             player, shirt number, status in the team selection and the ratings the game shows \
             for that category; and the order of the categories, which decides where a player \
             ranked in several goes (its first entry is the set piece's taker, fixed). The \
             attacking ranking was seen shared by corners and wide free kicks; throw-ins have no \
             category header and are refused. The game's tooltip says a category's \
             instructions go to its best-ranked available players, the first to the best; a \
             move swapped two players' instructions in the starting-eleven preview. With player and \
             action move_up or move_down, move that player one place; with category (and no \
             player) and action move_up or move_down, reorder that category in category_order \
             (the fixed taker entry is refused); with action coach_assign, ask the set-piece coach \
             to assign all categories (omit category) or one category (pass category) via \
             SIDropdown_AskSetPieceCoachToAssign; with action drag, drag a row onto another by \
             synthetic pointer events (player onto to_player in the ranking, or category onto \
             to_category in category_order), read the lists back, and refuse when they did not \
             change (an older plugin without ui_pointer steps refuses). Without apply: true only the planned change and \
             options are reported. The lists are read back, and the popup is closed again. The \
             ranking is virtualised; the whole squad is read by scrolling it, and a player \
             anywhere in it can be moved.",
            json!({
                "set_piece_type": {"type": "string", "description": "Optional: chosen first, as in game_set_pieces_manage."},
                "scenario": {"type": "string", "description": "Optional: attacking or defending, chosen first."},
                "category": {"type": "string", "description": "Optional: the category tab to show (or assign with coach_assign), e.g. Criadores; default the one the popup opens on (or all categories for coach_assign). A wrong one returns the categories."},
                "player": {"type": "string", "description": "With action move_up/move_down: the player to move, as the ranking lists them."},
                "action": {"type": "string", "enum": ["move_up", "move_down", "drag", "coach_assign"], "description": "Optional: move player/category one place up or down, drag it onto another row (to_player / to_category, synthetic pointer events, unproven live), or coach_assign to ask the set-piece coach to assign one or all categories."},
                "to_player": {"type": "string", "description": "With action drag and player: the ranking row to drop it on; both rows must be on screen at once, so pick a close one."},
                "to_category": {"type": "string", "description": "With action drag and category (no player): the category_order row to drop it on."},
                "steps": {"type": "integer", "minimum": 1, "maximum": 40, "default": 6, "description": "With action drag: how many pointer moves between the press and the release."}
            }),
        ),
        tool_requiring(
            "game_squad_move_player",
            "Open a first-team or youth/reserve player's PlayerReport -> Desenvolvimento menu, \
             expand squad/affiliate ChildDropdown submenus (Enviar Para Satélite, Disponível Para \
             ...), and list available move/availability actions (when `action` is omitted) or \
             execute `action`.",
            json!({
                "player": {"type": "string", "description": "Player name."},
                "team": {"type": "string", "description": "Optional youth/reserve squad tab name (e.g. Houston 2, Dynamo Academy); omit for first team."},
                "action": {"type": "string", "description": "Optional move/availability action label to execute; omit to list available actions."}
            }),
            json!(["player"]),
        ),
        tool(
            "game_match_report_read",
            "Read the open PastMatchTeamReport, or open a played fixture from PortalScreen -> \
             Calendário -> Agenda (by `opponent` substring, or the latest played fixture) and \
             return home/away teams, score, stadium and player ratings. Read-only.",
            json!({
                "opponent": {"type": "string", "description": "Optional opponent name substring to open from Agenda; omit to read the open report or latest played match."}
            }),
        ),
        tool(
            "game_match_stats_read",
            "Read live in-match stats (clock, score, teams, mentality, shots, shots on target, \
             xG, possession, passes completed, corners, tackles, fouls, cards and dugout advice) \
             from OverviewPrototype during a live match. Read-only.",
            json!({}),
        ),
        tool(
            "game_match_shout",
            "Open touchline shouts (Ordens) during a live match, list available team shouts \
             (when `shout` is omitted), or deliver a shout by 1-based index or label substring.",
            json!({
                "shout": {"type": ["integer", "string"], "description": "Optional 1-based shout index or label substring (e.g. 'Dêem o litro', 'Acalmem-se'); omit to list available shouts."}
            }),
        ),
        tool(
            "game_captains_manage",
            "Open SquadCaptainsCard (SquadScreen -> Equipa Principal -> Capitães), read the \
             current club captain, vice-captain and top leadership candidates, and optionally \
             change `captain`, `vice_captain`, or quick-pick stand-ins.",
            json!({
                "captain": {"type": "string", "description": "Optional player name to appoint as club captain."},
                "vice_captain": {"type": "string", "description": "Optional player name to appoint as vice-captain."},
                "quick_pick_standins": {"type": "boolean", "description": "When true, click Quick Pick to populate stand-in captains."}
            }),
        ),
        tool(
            "game_medical_read",
            "Open MedicalCentreCurrentInjuriesReport (SquadScreen -> Equipa Principal -> \
             Departamento Médico) and read current injuries, injury risk list, monitored players, \
             and season injury summary. Read-only.",
            json!({}),
        ),
        tool_requiring(
            "game_medical_manage",
            "Open a squad player's PlayerReport and inspect or run medical and rest actions \
             (injury_risk_update via PersonRequestInjuryRiskUpdate, talk_injury via \
             TalkToPlayerAboutInjury, rest_conversation via RestPlayerConversation, rest_training \
             via PersonRestTrainingSchedule, cancel_rest via PersonCancelRestTrainingSchedule, or \
             mls_injury_list via PersonPlaceMlsPlayerOnInjuryList). Fresh-injury specialist and \
             injection decisions arrive as inbox decisions handled by game_inbox_respond. Omit \
             action / pass action: read or apply: false to preview available actions and submenu \
             options without mutating; pass apply: true to execute and confirm.",
            json!({
                "player": {"type": "string", "description": "Squad player name as listed by save_squad_list or game_medical_read."},
                "action": {"type": "string", "enum": ["read", "injury_risk_update", "talk_injury", "rest_conversation", "rest_training", "cancel_rest", "mls_injury_list"], "default": "read", "description": "Medical or rest action to inspect or execute."},
                "choice": {"type": ["string", "integer"], "description": "Optional submenu option label/substring or 0-based index (e.g. rest duration such as \"1 Week\" / \"1 Semana\")."}
            }),
            json!(["player"]),
        ),
        tool(
            "game_competitions_list",
            "List all active competitions visible for the managed club/nation from FM27's live subtab catalog (returns clean name and competition_id). Fog-of-war safe and read-only.",
            json!({}),
        ),
        tool(
            "game_competition_read",
            "Open and read a live fog-of-war-safe competition section (overview, stages, fixtures, rules, team_stats, player_stats, suspensions, season_preview, award_winners, past_winners) for any active competition in EN or PT.",
            json!({
                "competition": {
                    "type": "string",
                    "description": "Competition name or unique substring (e.g. \"Premier League\", \"Champions League\"). Defaults to the first active competition."
                },
                "competition_id": {
                    "type": "integer",
                    "description": "Exact competition_id from game_competitions_list (overrides competition name)."
                },
                "section": {
                    "type": "string",
                    "enum": ["overview", "stages", "fixtures", "rules", "team_stats", "player_stats", "suspensions", "season_preview", "award_winners", "past_winners"],
                    "default": "overview",
                    "description": "Competition sub-section to read (default overview)."
                }
            }),
        ),
        tool(
            "game_standings_read",
            "Open CompetitionSite (PortalScreen -> Competições) for the requested competition \
             (or the club's primary league) and read all league tables (position, team, played, \
             goal difference, points). Read-only.",
            json!({
                "competition": {"type": "string", "description": "Optional competition name substring (e.g. MLS); omit for the first competition listed."}
            }),
        ),
        tool(
            "game_supporters_read",
            "Open ClubSupportersCard (ClubScreen -> Adeptos) and read supporter profile \
             breakdown, board influence, season tickets, social media followers, average \
             attendance and supporter expectations. Read-only.",
            json!({}),
        ),
        tool(
            "game_promises_read",
            "Open SquadPromisesCard (SquadScreen -> Dinâmica -> Promessas) and read all active \
             manager promises. Read-only.",
            json!({}),
        ),
        tool(
            "game_internationals_read",
            "Open SquadInternationalsTool (SquadScreen -> Equipa Principal -> Internacionais), \
             scroll its virtualised list and read every competition table (one per international \
             fixture): each called-up player with competition, nation, squad, caps, goals, youth \
             caps and goals, average rating, expectations, happiness and international \
             instructions (\"N/D\" when the call-up cannot be restricted). `complete` is false \
             when the walk could not reach the end of the list. Read-only.",
            json!({}),
        ),
        tool_requiring(
            "game_internationals_manage",
            "Read or set a called-up player's international instructions on the Internationals \
             screen (SquadInternationalsTool): selects the player's row, opens the actions \
             dropdown and its instructions submenu (e.g. Nenhum, 45 mins por jogo, Retirar dos \
             plantel). Omit instruction or leave apply: false to list the options and the one in \
             force without changing anything; pass instruction and apply: true to choose it and \
             confirm it by read-back (row cell and ticked option). Refuses with \
             precondition_failed when the player is not called up or the call-up cannot be \
             restricted (instructions \"N/D\", e.g. competitive fixtures).",
            json!({
                "player": {"type": "string", "description": "Squad player name as listed by save_squad_list or game_internationals_read."},
                "instruction": {"type": ["string", "integer"], "description": "Optional international instruction option label/substring or 0-based index from the preview."}
            }),
            json!(["player"]),
        ),
        tool(
            "game_discipline_read",
            "Open DisciplineTool (SquadScreen -> Equipa Principal -> Disciplina), optionally \
             select `tab` (bans, code_of_conduct, history), and read active/potential bans or \
             code of conduct lines. Read-only.",
            json!({
                "tab": {"type": "string", "description": "Optional tab: bans (default), code_of_conduct, or history."}
            }),
        ),
        tool(
            "game_discipline_manage",
            "Manage club discipline in two modes: mode \"code_of_conduct\" opens DisciplineTool -> \
             CodeOfConductTab to inspect or adjust offence fines (action: increment | decrement | \
             set via EventFmxCodeOfConduct* controls); mode \"sanction\" opens a squad player's \
             PlayerReport to inspect or apply player discipline/warning actions \
             (PersonDisciplinePlayer, WarnPlayerConduct, WarnPlayerPerformance, \
             WarnPlayerTrainingDevelopment). Default apply: false previews available controls \
             or actions without mutating; apply: true applies and confirms.",
            json!({
                "mode": {"type": "string", "enum": ["code_of_conduct", "sanction"], "description": "Optional: inferred as sanction when player/sanction is passed, otherwise code_of_conduct."},
                "offence": {"type": "string", "description": "For code_of_conduct: substring matching the offence row."},
                "row_index": {"type": "integer", "minimum": 0, "description": "For code_of_conduct: 0-based offence row index."},
                "action": {"type": "string", "enum": ["increment", "decrement", "set"], "description": "For code_of_conduct: fine adjustment action."},
                "value": {"type": ["string", "integer"], "description": "For code_of_conduct with action set: target fine dropdown label or 0-based index."},
                "player": {"type": "string", "description": "For sanction: squad player name."},
                "sanction": {"type": "string", "description": "For sanction: discipline, warn_conduct, warn_performance, warn_training, ActionID, or menu option label."}
            }),
        ),
        tool(
            "game_holiday_go",
            "Open GoOnHolidayCard (PortalScreen -> Calendário -> Ir de Férias), configure \
             holiday duration (`days`), tactics/selection checkboxes, and transfer offer handling, \
             and start the holiday with `apply: true`. A preview returns the planned arguments.",
            json!({
                "days": {"type": "integer", "minimum": 1, "maximum": 365, "description": "Number of days to go on holiday (default 1)."},
                "use_current_tactics": {"type": "boolean", "description": "Optional toggle for using current match tactics while on holiday."},
                "use_current_selection": {"type": "boolean", "description": "Optional toggle for using current team selection when possible."},
                "transfers": {"type": "string", "description": "Optional transfer offer handling: reject, accept_asking, or accept_all."}
            }),
        ),
        tool(
            "game_job_market_read",
            "Open JobMarketReport (PortalScreen -> Carreira -> Vagas para Treinador) and read \
             manager job security and vacancies for clubs and national teams. The whole table is \
             read (it is scrolled), so a vacancy below the rows on show is not missed. \
             Read-only: a job_type filter is put back as it was after the read.",
            json!({
                "available_only": {"type": "boolean", "default": false, "description": "When true, return only currently vacant/available manager positions."},
                "job_type": {"type": "string", "enum": ["all", "club", "international", "international_youth"], "description": "Which jobs to read, through the table's own filter (Tipo de Cargo): club jobs, senior national teams, youth national teams, or all three. Omit to read the table as its filter stands."}
            }),
        ),
        tool_requiring(
            "game_job_apply",
            "Apply for one vacancy on the job market (JobMarketReport), or declare interest in \
             it. Selects the club's row by its name and checks the advert names the club. \
             apply: false (default) presses nothing and reports which of the advert's two \
             buttons is enabled; apply: true presses the button and reads back until it is \
             disabled and, for an application, the header's job count has dropped. The game asks \
             nothing and offers no withdraw, so an application or a declaration cannot be undone. \
             The table builds only the rows it shows (about fifteen); a club further down is \
             refused. A disabled button is refused.",
            json!({
                "club": {"type": "string", "description": "The club as game_job_market_read names it."},
                "action": {"type": "string", "enum": ["apply", "declare_interest"], "default": "apply", "description": "apply: Apply For Job; declare_interest: Declare Interest In Job."}
            }),
            json!(["club"]),
        ),
        tool(
            "game_career_manage",
            "Open MyCareerMyContractCard (PortalScreen -> Carreira -> Contrato) to read the \
             manager's contract and board/supporter status, or perform `apply_all` (on \
             JobMarketReport), `resign`, or `retire`. Use `apply: true` to commit the chosen action.",
            json!({
                "action": {"type": "string", "description": "Optional action: apply_all, resign, or retire; omit to read contract details."}
            }),
        ),
        tool(
            "game_transfer_activity_read",
            "Open RecruitmentTransferActivityTool (RecruitmentScreen -> Transferências -> \
             Actividade de Transferências) and read active transfer offers, DoF offers, \
             transfer/wage budgets and potential budget impact, and the selected player's \
             offers with the fees and clauses each carries. Read-only.",
            json!({}),
        ),
        tool(
            "game_transfer_clauses_read",
            "Open RecruitmentClausesCard (RecruitmentScreen -> Transferências -> Cláusulas), \
             optionally filter by `tab` (all, in, out, international_slots) and select `player` \
             to read detailed sell-on/loan/appearance clause terms. Read-only.",
            json!({
                "tab": {"type": "string", "description": "Optional tab: all (default), in, out, or international_slots."},
                "player": {"type": "string", "description": "Optional player name substring to click and inspect full clause details."}
            }),
        ),
        tool(
            "game_transfer_history_read",
            "Open RecruitmentTransferHistoryReport (RecruitmentScreen -> Transferências -> \
             Histórico de transferências) and read completed incoming and outgoing transfers for \
             the current season. Read-only.",
            json!({}),
        ),
        tool(
            "game_friendly_arrange",
            "Open ArrangeFriendlyCard (PortalScreen -> Calendário -> Agenda -> Marcar Amigável), \
             optionally set `venue` (home/away), list available opponent categories/clubs (when \
             `opponent` is omitted), or pick `opponent` and confirm the friendly.",
            json!({
                "date": {"type": "string", "description": "Optional available match date in YYYY-MM-DD format."},
                "venue": {"type": "string", "description": "Optional venue: home or away."},
                "category": {"type": "string", "description": "Optional opponent category substring (e.g. Clubes Parceiros, Equipas Próximas)."},
                "opponent": {"type": "string", "description": "Optional opponent club name substring to select; omit to list categories/opponents."}
            }),
        ),
        tool_requiring(
            "game_friendly_cancel",
            "Open CalendarToolFixturesTab, locate a scheduled friendly matching `opponent` (and \
             optional `date`), and cancel it via EventFmxCancelFriendly. Refuses competitive \
             fixtures cleanly (to change a friendly's date, venue or opponent in FM 27, cancel it \
             here and call game_friendly_arrange). Default apply: false previews without \
             cancelling; apply: true cancels, confirms the modal dialog, and verifies removal.",
            json!({
                "opponent": {"type": "string", "description": "Opponent club name (case-insensitive substring) of the scheduled friendly."},
                "date": {"type": "string", "description": "Optional date (YYYY-MM-DD or displayed text substring) to disambiguate multiple friendlies against the same club."}
            }),
            json!(["opponent"]),
        ),
        tool(
            "game_training_intensity_read",
            "Open TrainingIntensityCard (TrainingScreen -> Intensidade de Treino) and read the \
             automatic training intensity configured for each physical condition band. Read-only.",
            json!({}),
        ),
        tool_requiring(
            "game_training_intensity_set",
            "Change the automatic training intensity for one physical condition band on \
             TrainingIntensityCard (identified by 0-based index or condition label), and confirm \
             by reading the dropdown back.",
            json!({
                "index": {
                    "type": "integer", "minimum": 0, "maximum": 4,
                    "description": "0-based condition band index from game_training_intensity_read (0 = lowest condition, 4 = highest)."
                },
                "condition": {
                    "type": "string",
                    "description": "Condition band label (or substring) from game_training_intensity_read; alternative to index."
                },
                "intensity": {
                    "type": "string",
                    "description": "Target intensity option label (for example \"Sem trabalho de campo ou ginásio\", \"Meia Intensidade\", \"Intensidade Normal\", \"Intensidade Dupla\")."
                }
            }),
            json!(["intensity"]),
        ),
        tool(
            "game_training_schedule_set",
            "Open an editable future week in TrainingSessionSelectCard (TrainingScreen -> \
             TrainingOverviewCalendar), read editable slots and visible sessions (when `session` \
             is omitted), or assign `session` (and optional `category` and 0-based `slot_index`) \
             and confirm by reading the slot back. With `date` (YYYY-MM-DD) the tool moves the \
             calendar to that month instead, and reads (no `session`) or sets session `slot` (1 \
             to 3, default 1) of that day, reading it back from the calendar. The month shown is \
             told apart by its days, not by its name. A slot a match or event takes, or a day \
             already past, is refused. When the assistant runs general training the game asks to \
             take control first; `take_control` answers it, and without it the question is \
             cancelled and the change refused.",
            json!({
                "date": {"type": "string", "pattern": "^\\d{4}-\\d{2}-\\d{2}$", "description": "Optional day to read or set, YYYY-MM-DD. Not with slot_index."},
                "slot": {"type": "integer", "minimum": 1, "maximum": 3, "default": 1, "description": "The day's session slot with date: 1, 2 or 3."},
                "take_control": {"type": "string", "enum": ["once", "all"], "description": "When the assistant runs general training the game asks, at the card's Confirm, to take control: once takes it for this change only, all takes control of all general training. Without it the question is cancelled and the change refused."},
                "session": {"type": "string", "description": "Optional session name (e.g. Recuperação, Descanso, Condição física, Estilo de passe)."},
                "category": {"type": "string", "description": "Optional category filter in TrainingCategoryDropdown."},
                "slot_index": {"type": "integer", "minimum": 0, "default": 0, "description": "0-based index among editable slots in the opened future week."}
            }),
        ),
        tool(
            "game_training_schedule_manage",
            "Manage full weekly training schedules on TrainingScreen / TrainingOverviewCalendar \
             (beyond single-slot game_training_schedule_set): read available week actions and \
             schedule presets (action: read), select a weekly schedule preset/custom schedule \
             (select_schedule), copy/paste/reset/clear a week (copy_week, paste_week, reset_week, \
             clear_week), or create/delete custom schedules (create_custom, delete_custom). \
             Default apply: false previews available controls and schedules without mutating; \
             apply: true executes, handles modals/take_control, and reads back the week summary.",
            json!({
                "action": {"type": "string", "enum": ["read", "select_schedule", "copy_week", "paste_week", "reset_week", "clear_week", "create_custom", "delete_custom"], "default": "read", "description": "Full-week schedule action to inspect or perform."},
                "date": {"type": "string", "pattern": "^\\d{4}-\\d{2}-\\d{2}$", "description": "Optional target date (YYYY-MM-DD) to navigate the training calendar to that month/week."},
                "schedule": {"type": "string", "description": "Optional schedule preset or custom schedule name (for select_schedule, create_custom, delete_custom)."},
                "take_control": {"type": "string", "enum": ["once", "all"], "description": "Optional answer if general training is delegated and the game asks to take control."}
            }),
        ),
        tool(
            "game_mentoring_manage",
            "Open MentoringCard (TrainingScreen -> Orientar) to read the club's mentoring groups \
             and available actions, or pass ask_assistant true to have the assistant assign \
             mentoring groups. Pass create_empty_group to create one empty group, or delete_group with the exact group name.",
            json!({
                "delete_group": {
                    "type": "string", "minLength": 1,
                    "description": "Delete the mentoring group with this exact name."
                },
                "create_empty_group": {
                    "type": "boolean", "default": false,
                    "description": "Create one empty mentoring group. The game opens its member editor."
                },
                "ask_assistant": {
                    "type": "boolean", "default": false,
                    "description": "Ask the assistant manager to assign mentoring groups automatically (default false)."
                }
            }),
        ),
        tool_requiring(
            "game_mentoring_group_set",
            "Make one mentoring group's players exactly the named ones, through the group's editor \
             on MentoringCard (select the group, Edit). An editor left open is closed with Cancel \
             first, which keeps its group as it was. apply false (default) reads the group's \
             current players across the editor's virtualised table and closes the editor with \
             Cancel; apply true scrolls to and unticks the players not named, scrolls to and \
             ticks the named ones, checks the editor selects exactly them, presses Confirm and \
             reads the group back from a reopened editor. The game caps a group (3 players in the \
             live check). Undo by setting the players the reply reports under before.",
            json!({
                "group": {"type": "string", "description": "The group's name as game_mentoring_manage lists it."},
                "players": {"type": "array", "items": {"type": "string"}, "minItems": 1, "description": "The players the group should hold, by name."}
            }),
            json!(["group", "players"]),
        ),
        tool(
            "game_individual_training_read",
            "Open TeamIndividualTrainingTool (TrainingScreen -> Treino Individual -> Resumo) and \
             read every player's in-possession role, out-of-possession role, additional focus and \
             individual training intensity. Read-only.",
            json!({}),
        ),
        tool_requiring(
            "game_individual_training_set",
            "Change one player's individual training setting (in_possession_role, \
             out_of_possession_role, additional_focus or intensity) on TeamIndividualTrainingTool \
             (Resumo tab) and confirm by reading the row back.",
            json!({
                "player": {
                    "type": "string",
                    "description": "Player name as returned by game_individual_training_read."
                },
                "field": {
                    "type": "string",
                    "enum": ["in_possession_role", "out_of_possession_role", "additional_focus", "intensity"],
                    "default": "additional_focus",
                    "description": "Which individual training dropdown to change (default additional_focus)."
                },
                "value": {
                    "type": "string",
                    "description": "Target dropdown option label (for example \"Resistência\", \"Finalização\", \"Intensidade Normal\", \"Dupla Intensidade\")."
                }
            }),
            json!(["player", "value"]),
        ),
        tool(
            "game_training_coaches_manage",
            "Open TrainingScreen's Coaches view to read coach assignments, category ratings and \
             workloads (action: read), ask the assistant to assign coaches (assistant_assign via \
             EventFmxAssistantAssignCoaches), clear all assignments (clear via \
             EventFmxClearCoaches), or assign/unassign a specific coach to a training category \
             (assign / unassign via EventFmxAssignCoach / EventFmxUnassignCoach). Default apply: \
             false previews without mutating; apply: true executes and reads back.",
            json!({
                "action": {"type": "string", "enum": ["read", "assistant_assign", "clear", "assign", "unassign"], "default": "read", "description": "Coach assignment action to read or execute."},
                "coach": {"type": "string", "description": "Coach name (required for assign / unassign, case-insensitive)."},
                "category": {"type": ["string", "integer"], "description": "Training category label/substring or 0-based index (required for assign / unassign)."}
            }),
        ),
        tool_requiring(
            "game_player_training_manage",
            "Open a squad player's PlayerReport and inspect or run development/training actions \
             beyond basic role/focus dropdowns: new_position (PersonTrainingNewPosition), \
             new_trait (PersonTrainingNewPreferredMove), ask_staff_trait \
             (PlayerAskStaffToSuggestPlayerTraitTraining), footedness \
             (PlayerFootednessTraitTraining), rest (PersonRestTrainingSchedule / \
             PersonTrainingIntensityRest), cancel_rest (PersonCancelRestTrainingSchedule), or \
             coaching_course (PersonCoachingCourse). Default action: read or apply: false lists \
             available actions and submenu options without mutating; apply: true executes and \
             handles confirmation dialogs or quick chats.",
            json!({
                "player": {"type": "string", "description": "Squad player name as listed by save_squad_list."},
                "action": {"type": "string", "enum": ["read", "new_position", "new_trait", "ask_staff_trait", "footedness", "rest", "cancel_rest", "coaching_course"], "default": "read", "description": "Player training/development action to inspect or run."},
                "choice": {"type": ["string", "integer"], "description": "Optional submenu option label, \"Category / Label\", or 0-based index (e.g. target position, trait, or rest duration)."}
            }),
            json!(["player"]),
        ),
        tool(
            "save_finances_read",
            "Read a club's finances as the save stores them: one row per month with balances, \
             budgets and totals, projected by section. The managed club in the newest save when \
             club and save are omitted.",
            json!({
                "section": {
                    "type": "string", "default": "summary",
                    "enum": ["summary", "income", "expenses", "wages", "transfers"],
                    "description": "Which part of the finances to report."
                },
                "season": {
                    "type": "string",
                    "description": "Season to report as YYYY/YY, for example 2026/27; omit for the season the save's in-game date is in."
                },
                "save": {
                    "type": "string",
                    "description": "Path to the save to read; the newest save on this machine when omitted."
                },
                "club": {
                    "type": "string",
                    "description": "Club name or FM club UID; the managed club when omitted."
                }
            }),
        ),
        tool_requiring(
            "save_tables_list",
            "Discover the table names accepted by save_table_read.",
            json!({}),
            json!([]),
        ),
        tool_requiring(
            "save_table_read",
            "Read a bounded page of decoded rows. Omit save to use the newest save. Season applies to player-season-history only; active_only applies to injuries only (returning active typed injuries with expected return date >= in-game date).",
            json!({
                "save": {"description": "Path of the source save.", "type": "string", "minLength": 1},
                "table": {"description": "Native table name.", "type": "string", "minLength": 1},
                "season": {"description": "In-game season year.", "type": "integer", "minimum": 1, "maximum": 65535},
                "active_only": {"description": "For table \"injuries\" only: skip historical and expired typed rows and return only active typed injuries (date >= in-game date).", "type": "boolean", "default": false},
                "limit": {"description": "Maximum number of rows to return.", "type": "integer", "minimum": 1, "maximum": 100},
                "offset": {"description": "Number of rows to skip.", "type": "integer", "minimum": 0, "maximum": 1000000}
            }),
            json!(["table"]),
        ),
        tool_requiring(
            "save_catalog_list",
            "List committed snapshots from an existing catalog.",
            json!({"catalog": {"description": "Path of the SQLite catalog.", "type": "string", "minLength": 1}}),
            json!(["catalog"]),
        ),
        tool_requiring(
            "save_catalog_import",
            "Append one committed snapshot with the native tables. Omit save to use the newest save.",
            json!({
                "catalog": {"description": "Path of the SQLite catalog.", "type": "string", "minLength": 1},
                "save": {"description": "Path of the source save.", "type": "string", "minLength": 1}
            }),
            json!(["catalog"]),
        ),
        tool_requiring(
            "save_catalog_tables",
            "List the tables and counts imported into one snapshot.",
            json!({
                "catalog": {"description": "Path of the SQLite catalog.", "type": "string", "minLength": 1},
                "snapshot": {"description": "ID of the committed snapshot.", "type": "integer", "minimum": 1, "maximum": i64::MAX}
            }),
            json!(["catalog", "snapshot"]),
        ),
        tool(
            "game_tactic_effectiveness_read",
            "Read the live game's tactical effectiveness scores (overall, tactical understanding \
             sub-areas, player ability, buy-in, next-match prep, warnings) and per-slot role fit \
             star ratings across every available in-possession and out-of-possession role from \
             TacticalPlannerTool bindings without clicking dropdowns. Fog-of-war safe.",
            json!({
                "slot": {"type": "integer", "minimum": 0, "maximum": 10, "description": "Optional starting slot index (0-10) to filter the returned role-fit list."},
                "player": {"type": "string", "description": "Optional player name substring to filter the returned role-fit list."},
                "include_candidates": {"type": "boolean", "default": false, "description": "Include candidate players and their fit ratings from each slot's PlayerColumnDropdownOptions."},
                "all_slots": {"type": "boolean", "default": false, "description": "When true and multiple tactic slots exist in tactics-picker, read effectiveness for each tactic slot and restore the active one."}
            }),
        ),
        tool(
            "save_competition_rankings",
            "Rank a competition's (league's) players by any decoded season statistic (goals, \
             assists, expected_goals / xg, expected_assists / xa, tackles_completed, key_passes, \
             progressive_passes, interceptions, average_rating, and their _per_90 or _percent \
             rates), filtered by position, age and minutes. Fog-of-war safe: reads only public \
             season statistics and bio fields, never ability.",
            json!({
                "save": {"type": "string", "description": "Path to a .fm save file (defaults to the newest local save)."},
                "competition_id": {"type": "integer", "minimum": 0, "description": "Optional competition ID from league-tables (defaults to the managed club's league)."},
                "club": {"type": "string", "description": "Optional club name, short name or UID to resolve the league (or restrict to that club when club_only is true). A name that matches no club is invalid_argument."},
                "club_only": {"type": "boolean", "default": false, "description": "When true, rank only players of the resolved club instead of the entire league."},
                "kind": {"type": "string", "enum": ["league", "overall", "cup", "continental", "international"], "default": "league", "description": "Season statistics split (default \"league\")."},
                "stat": {"type": "string", "default": "average_rating", "description": "Season stat to rank by (e.g. expected_goals, xg, xg_per_90, expected_assists, tackles_completed, key_passes, progressive_passes, interceptions, average_rating)."},
                "per_90": {"type": "boolean", "default": false, "description": "Rank by per-90 rate (uses the table's _per_90 column or computes stat * 90 / minutes)."},
                "position": {"type": "string", "description": "Optional position or line filter (e.g. GK, DC, MC, ST, DEF, MID, ATT)."},
                "min_age": {"type": "integer", "minimum": 14, "maximum": 55, "description": "Minimum player age."},
                "max_age": {"type": "integer", "minimum": 14, "maximum": 55, "description": "Maximum player age."},
                "min_minutes": {"type": "integer", "minimum": 0, "default": 0, "description": "Minimum minutes played in the split."},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100, "default": 20, "description": "Maximum number of ranked players to return."}
            }),
        ),
        tool(
            "save_match_depth_read",
            "Read per-player match depth (position, role_code, starter vs sub, minutes, \
             entered_at_minute, left_at_minute, goals, assists, rating, passes) and substitutions \
             with their minute from the save's player-match-stats joined with fixtures. \
             Fog-of-war safe: reads only public match records, never ability.",
            json!({
                "save": {"type": "string", "description": "Path to a .fm save file (defaults to the newest local save)."},
                "club": {"type": "string", "description": "Club name or UID (defaults to the managed club)."},
                "date": {"type": "string", "description": "Optional exact match date (YYYY-MM-DD)."},
                "opponent": {"type": "string", "description": "Optional opponent club name substring."},
                "competition_id": {"type": "integer", "minimum": 0, "description": "Optional competition ID filter."},
                "limit": {"type": "integer", "minimum": 1, "maximum": 25, "default": 5, "description": "Maximum number of recent matches to return (newest first)."}
            }),
        ),
        tool_requiring(
            "save_catalog_table_read",
            "Read a bounded page of archived rows from a committed snapshot.",
            json!({
                "catalog": {"description": "Path of the SQLite catalog.", "type": "string", "minLength": 1},
                "snapshot": {"description": "ID of the committed snapshot.", "type": "integer", "minimum": 1, "maximum": i64::MAX},
                "table": {"description": "Native table name.", "type": "string", "minLength": 1},
                "limit": {"description": "Maximum number of rows to return.", "type": "integer", "minimum": 1, "maximum": 100},
                "offset": {"description": "Number of rows to skip.", "type": "integer", "minimum": 0, "maximum": 1000000}
            }),
            json!(["catalog", "snapshot", "table"]),
        ),
        tool_requiring(
            "save_catalog_compare",
            "Summarize differences across all tables, or return changed keys and fields for a specified table.",
            json!({
                "catalog": {"description": "Path of the SQLite catalog.", "type": "string", "minLength": 1},
                "old": {"description": "ID of the older snapshot.", "type": "integer", "minimum": 1, "maximum": i64::MAX},
                "new": {"description": "ID of the newer snapshot.", "type": "integer", "minimum": 1, "maximum": i64::MAX},
                "table": {"description": "Native table name.", "type": "string", "minLength": 1},
                "limit": {"description": "Maximum number of rows to return.", "type": "integer", "minimum": 1, "maximum": 100}
            }),
            json!(["catalog", "old", "new"]),
        ),
        tool_requiring(
            "save_backup_list",
            "List existing backups, optionally restricted to the named save.",
            json!({"save": {"description": "Path of the source save.", "type": "string", "minLength": 1}}),
            json!([]),
        ),
        tool_requiring(
            "save_backup_create",
            "Create a verified backup and apply retention to older backups of the same career.",
            json!({
                "save": {"description": "Path of the source save.", "type": "string", "minLength": 1},
                "keep": {"description": "Number of backups to retain for this career.", "type": "integer", "minimum": 1, "maximum": 10000}
            }),
            json!(["save"]),
        ),
        tool_requiring(
            "save_backup_restore",
            "Restore a verified backup to a new path or replace a save of the same career. Force permits restoring an older in-game date.",
            json!({
                "save": {"description": "Destination path for the restored save.", "type": "string", "minLength": 1},
                "backup": {"description": "Path of the backup to restore.", "type": "string", "minLength": 1},
                "force": {"description": "Allow restoring an older in-game date.", "type": "boolean", "default": false}
            }),
            json!(["save", "backup"]),
        ),
        tool_requiring(
            "save_presets_list",
            "List fixed-width player fields, staff name references and available bulk presets.",
            json!({}),
            json!([]),
        ),
        tool_requiring(
            "save_patch",
            "Write fixed-width edits to a new save and record the verification journal. Name references require a registered build and game_db schema 4000, even with allow_borrowed_layout. Name tables and inline legal names never change.",
            json!({
                "save": {"description": "Path of the source save.", "type": "string", "minLength": 1},
                "output": {"description": "Path for a new save copy.", "type": "string", "minLength": 1},
                "journal": {"description": "Path of the patch journal.", "type": "string", "minLength": 1},
                "allow_borrowed_layout": {"description": "Allow editing a save on a borrowed layout.", "type": "boolean", "default": false},
                "edits": {"description": "List of fixed-width edits.", "type": "array", "items": {"type": "object", "properties": {"uid": {"description": "Player UID, or a non-human staff UID only for staff.* name fields.", "type": "integer", "minimum": 0, "maximum": u32::MAX},
                "field": {"description": "Writable field (see save_presets_list). Name fields: first_name_id, surname_id, common_name_id; prefix with staff. for staff.", "type": "string", "minLength": 1},
                "value": {"description": "Integer, YYYY-MM-DD for contract.start/contract.end/loan.end, or squad status name/code for contract.squad_status. For name fields: existing ID (including zero) or exact unique case-sensitive text in that save’s matching table. Digit strings mean IDs; missing references cannot be requested.", "type": ["integer", "string"]}}, "required": ["uid", "field", "value"], "additionalProperties": false}, "minItems": 1, "maxItems": 500}
            }),
            json!(["save", "output", "journal", "edits"]),
        ),
        tool_requiring(
            "save_bulk",
            "Apply a built-in preset to player UIDs and write a verified copy and journal.",
            json!({
                "save": {"description": "Path of the source save.", "type": "string", "minLength": 1},
                "output": {"description": "Path for a new save copy.", "type": "string", "minLength": 1},
                "journal": {"description": "Path of the patch journal.", "type": "string", "minLength": 1},
                "allow_borrowed_layout": {"description": "Allow editing a save on a borrowed layout.", "type": "boolean", "default": false},
                "preset": {"description": "Built-in preset name.", "type": "string", "minLength": 1},
                "uids": {"description": "Player UIDs to edit.", "type": "array", "items": {"type": "integer", "minimum": 0, "maximum": u32::MAX}, "minItems": 1, "maxItems": 500}
            }),
            json!(["save", "output", "journal", "preset", "uids"]),
        ),
        tool_requiring(
            "save_undo",
            "Check the journaled digest and restore the old values to a new save.",
            json!({
                "journal": {"description": "Path of the patch journal.", "type": "string", "minLength": 1},
                "output": {"description": "Path for a new save copy.", "type": "string", "minLength": 1}
            }),
            json!(["journal", "output"]),
        ),
        tool_requiring(
            "save_newgen_scan",
            "Check the operator-provided evidence roster against exactly one catalog snapshot. Never infer origin or sex from ID, age, club or absent photos.",
            json!({
                "snapshot": {"type":"integer","minimum":1,"maximum":9_007_199_254_740_991_i64,"description":"Catalog snapshot ID that exactly matches the local evidence manifest."}
            }),
            json!(["snapshot"]),
        ),
        tool_requiring(
            "save_newgen_roster",
            "Build the trusted NewGen roster from live flags (game_newgen_flags rows) and the catalog's names and birth dates. Only people the game flagged as regenerated enter the roster; rows without a boolean flag are not classifications. Preview by default; apply writes the host's FM_SCOUTR_NEWGEN_ROSTER file, requiring replace to overwrite a different existing roster.",
            json!({
                "snapshot": {"type":"integer","minimum":1,"maximum":9_007_199_254_740_991_i64,"description":"Catalog snapshot ID the flags belong to."},
                "profile": {"type":"string","minLength":1,"maxLength":128,"description":"Stable profile name for this playthrough."},
                "pack_sex": {"type":"string","enum":["male","female"],"description":"Sex of the pack the roster will be used with."},
                "flags": {"type":"array","items":{"type":"object","properties":{"unique_id":{"type":["integer","null"]},"is_newgen":{"type":["boolean","null"]},"is_person_female":{"type":["boolean","null"]}}},"description":"Rows from game_newgen_flags: {unique_id, is_newgen, is_person_female}."},
                "truncated": {"type":"boolean","description":"True when the flag read reported truncated."},
                "allow_truncated": {"type":"boolean","description":"Accept a truncated flag read; the roster may then miss people."},
                "replace": {"type":"boolean","description":"Allow overwriting a different existing roster."}
            }),
            json!(["snapshot", "profile", "pack_sex", "flags"]),
        ),
        tool_requiring(
            "save_newgen_list",
            "List the verified cohort with graphic person UIDs, pool and assigned image. No hidden game attributes.",
            json!({
                "snapshot": {"type":"integer","minimum":1,"maximum":9_007_199_254_740_991_i64,"description":"Catalog snapshot ID that exactly matches the local evidence manifest."},
                "offset": {"type":"integer","minimum":0,"maximum":u32::MAX,"description":"Rows to skip."},
                "limit": {"type":"integer","minimum":1,"maximum":500,"description":"Rows to return (default 50)."}
            }),
            json!(["snapshot"]),
        ),
        tool_requiring(
            "save_newgen_facepack_import",
            "Validate local PNGs by decoding them. Index only the host-configured dedicated pack, never write XML.",
            json!({
                "snapshot": {"type":"integer","minimum":1,"maximum":9_007_199_254_740_991_i64,"description":"Catalog snapshot ID that exactly matches the local evidence manifest."}
            }),
            json!(["snapshot"]),
        ),
        tool_requiring(
            "save_newgen_facepack_status",
            "Count the last imported pack and current assignments, including per-club coverage. Use preview for on-disk verification.",
            json!({
                "snapshot": {"type":"integer","minimum":1,"maximum":9_007_199_254_740_991_i64,"description":"Catalog snapshot ID that exactly matches the local evidence manifest."}
            }),
            json!(["snapshot"]),
        ),
        tool_requiring(
            "save_newgen_assign",
            "Assign a specific relative PNG from the indexed pool to one verified person. Saves a manual override; does not publish XML.",
            json!({
                "snapshot": {"type":"integer","minimum":1,"maximum":9_007_199_254_740_991_i64,"description":"Catalog snapshot ID that exactly matches the local evidence manifest."},
                "unique_id": {"type":"integer","minimum":1,"maximum":4_294_967_294_u32,"description":"FM person UID, not player row uid."},
                "face": {"type":"string","minLength":1,"description":"Exact indexed PNG path relative to the pack."},
                "replace": {"type":"boolean","default":false,"description":"Allow replacing a prior assignment."}
            }),
            json!(["snapshot", "unique_id", "face"]),
        ),
        tool_requiring(
            "save_newgen_assign_all",
            "Fill only unassigned verified people from unused matching PNGs. Keep manual choices. Report shortage without reusing images.",
            json!({
                "snapshot": {"type":"integer","minimum":1,"maximum":9_007_199_254_740_991_i64,"description":"Catalog snapshot ID that exactly matches the local evidence manifest."}
            }),
            json!(["snapshot"]),
        ),
        tool_requiring(
            "save_newgen_sync",
            "Fill gaps and atomically publish the current verified roster into the configured pack. Back up managed XML before replacing it. Never write saves.",
            json!({
                "snapshot": {"type":"integer","minimum":1,"maximum":9_007_199_254_740_991_i64,"description":"Catalog snapshot ID that exactly matches the local evidence manifest."},
                "activate": {"type":"boolean","default":false,"description":"Explicitly replace another active career configuration in this pack."}
            }),
            json!(["snapshot"]),
        ),
        tool_requiring(
            "save_newgen_preview",
            "Plan the sync without changes. Revalidate assigned PNGs, show exhaustion, expected XML digest and any career switch.",
            json!({
                "snapshot": {"type":"integer","minimum":1,"maximum":9_007_199_254_740_991_i64,"description":"Catalog snapshot ID that exactly matches the local evidence manifest."}
            }),
            json!(["snapshot"]),
        ),
        tool_requiring(
            "save_newgen_restore",
            "Restore the last same-career XML after digest, identity and PNG checks. SQLite assignments remain staged for next sync.",
            json!({
                "snapshot": {"type":"integer","minimum":1,"maximum":9_007_199_254_740_991_i64,"description":"Catalog snapshot ID that exactly matches the local evidence manifest."}
            }),
            json!(["snapshot"]),
        ),
    ]
}

/// The top-level fields a tool's successful reply carries, for its `outputSchema`.
///
/// Loose on purpose: each names what a caller can rely on, and extra fields stay allowed because
/// the game bridge's replies come from the plugin and grow without a change here. A tool not
/// listed returns an object whose fields its description names.
pub fn output(name: &str) -> Value {
    let save = json!({
        "save": {"type": "string", "description": "The save the answer was read from."},
        "club": {"type": "string"},
        "club_uid": {"type": ["integer", "null"]},
        "game_date": {"description": "The save's in-game date."}
    });
    let with = |extra: Value| {
        let mut fields = save.clone();
        if let (Some(fields), Value::Object(extra)) = (fields.as_object_mut(), extra) {
            fields.extend(extra);
        }
        fields
    };
    match name {
        "save_tables_list" => json!({
            "tables": {"type": "array", "items": {"type": "string"}}
        }),
        "save_table_read" | "save_catalog_table_read" => json!({
            "table": {"type": "string"},
            "offset": {"type": "integer"},
            "next_offset": {"type": ["integer", "null"]},
            "rows": {"type": "array", "items": {"type": "object"}}
        }),
        "save_catalog_list" => json!({"snapshots": {"type": "array"}}),
        "save_catalog_import" => json!({"snapshot": {"type": "object"}}),
        "save_catalog_tables" => json!({
            "snapshot": {"type": "integer"}, "tables": {"type": "array"}
        }),
        "save_catalog_compare" => json!({
            "old": {"type": ["integer", "object"]}, "new": {"type": ["integer", "object"]},
            "table": {"type": "string"}, "tables": {"type": "array"}, "changes": {"type": "array"}
        }),
        "save_backup_list" => json!({"backups": {"type": "array"}}),
        "save_backup_create" => json!({
            "backup": {"type": "object"}, "evicted": {"type": "array"}
        }),
        "save_backup_restore" => json!({
            "save": {"type": "string"}, "previous": {"type": ["object", "null"]},
            "evicted": {"type": "array"}
        }),
        "save_presets_list" => json!({
            "fields": {"type": "string"}, "presets": {"type": "array"}
        }),
        "save_patch" | "save_bulk" => json!({
            "output": {"type": "string"}, "journal": {"type": "string"},
            "bytes": {"type": "integer"}, "edits": {"type": "array"}
        }),
        "save_undo" => json!({
            "output": {"type": "string"}, "bytes": {"type": "integer"}, "restored": {"type": "array"}
        }),
        "save_newgen_roster" => json!({
            "applied": {"type": "boolean"}, "would_change": {"type": "boolean"},
            "requires_replace": {"type": "boolean"},
            "classified": {"type": "integer"}, "newgen": {"type": "integer"},
            "female_newgen": {"type": "integer"}, "snapshot": {"type": "integer"},
            "skipped_staff": {"type": "array", "items": {"type": "integer"}},
            "sha256": {"type": "string"}
        }),
        name if name.starts_with("save_newgen_") => json!({
            "snapshot":{"type":"integer"},"total_players":{"type":"integer"},"verified":{"type":"integer"},
            "unknown":{"type":"integer"},"images":{"type":"integer"},"assigned":{"type":"integer"},
            "manual":{"type":"integer"},"changed":{"type":"integer"},"unassigned":{"type":"integer"},
            "exhausted":{"type":"boolean"},"applied":{"type":"boolean"},"rows":{"type":"array"},
            "disk":{"type":["object","null"]},"clubs_assigned_total":{"type":"object"}
        }),
        "server_status" => json!({
            "version": {"type": "string"},
            "fog_of_war": {"type": "string", "enum": ["unset", "on", "off"]},
            "backends": {"type": "object"},
            "game_bridge_addr": {"type": "string"},
            "save_roots": {"type": "array", "items": {"type": "string"}},
            "saves": {"type": "integer"},
            "newest_save": {"type": ["string", "null"]}
        }),
        "server_fog_of_war_set" => json!({
            "fog_of_war": {"type": "string", "enum": ["on", "off"]},
            "full_truth_tools": {"type": "array", "items": {"type": "string"}},
            "managed_club_only_with_fog": {"type": "array", "items": {"type": "string"}}
        }),
        "game_launch" => json!({
            "launched": {"type": "boolean"},
            "already_running": {"type": "boolean"},
            "bridge": {"description": "The bridge's ping reply."},
            "next_step": {"type": "string"}
        }),
        "game_state" => json!({
            "phase": {"type": "string", "description": "in_game, in_match, main_menu or not_ready."},
            "open_panels": {"type": "array"}
        }),
        "game_advance" => json!({
            "stopped": {"type": "string", "description": "max_continues, match_day, blocked, unknown_state, not_in_game, busy or stalled."},
            "continues": {"type": "integer", "description": "Continue presses made."},
            "inbox_error": {"type": "string", "description": "Only on a busy stop where the game did not hand its inbox over in time, after the reads were repeated: the plugin's message."},
            "log": {"type": "array", "items": {"type": "object"}, "description": "Every step taken, in order: continue, answer, mark_all_read."},
            "flow_state": {"type": ["string", "null"]},
            "is_processing": {"type": "boolean"},
            "phase": {"type": "string"},
            "open_panels": {"type": "array"},
            "blocker": {"type": ["object", "null"], "description": "The message that holds the game back or the new decision the run stopped on: id (the inbox message id game_trade_offer takes as message_id; stable as messages arrive), index, title, reason, options, tool, next_step, others (how many more blockers), decisions (id, index, title and options of every decision found)."},
            "next_step": {"type": "string"}
        }),
        "game_inbox_open_action" => json!({
            "pressed": {"type": ["string", "null"], "description": "The action pressed; null when only the actions were listed."},
            "choice_selected": {"type": ["string", "null"], "description": "Dropdown option selected when the inbox action opened a GenericDropdown."},
            "dropdown_choices": {"type": "array", "items": {"type": "string"}, "description": "Available dropdown options when an inbox GenericDropdown action is opened."},
            "message": {"type": "object"},
            "actions": {"type": "array", "items": {"type": "string"}},
            "open_panels": {"type": "array"},
            "opened": {"type": "array", "description": "Panels the press opened."},
            "dialog": {"type": ["object", "null"], "description": "The confirmation the press asked for, when it asked: {title, question, answer, confirmed}."},
            "next_step": {"type": "string"}
        }),
        "game_inbox_view" => json!({
            "message": {"type": "object"},
            "sender": {"type": ["string", "null"]},
            "body": {"type": ["string", "null"]},
            "actions": {"type": "array", "items": {"type": "string"}},
            "texts": {"type": "array", "items": {"type": "object"}, "description": "{name, text} in screen order; name is the game's element name and tells a title from a value."},
            "complete": {"type": "boolean"},
            "advice": {"type": "array", "items": {"type": "object"}, "description": "One card per advice list: topic, provider, role, items [{index, group, subject, detail, advice, action, applies_at_once, done}], complete."},
            "next_step": {"type": "string"}
        }),
        "game_advice_apply" => json!({
            "message": {"type": "object"},
            "results": {"type": "array", "items": {"type": "object"}, "description": "{index, subject, action, result, done, panel}; result is applied, already_done, skipped, opened or not_found."},
            "pending": {"type": "integer", "description": "Items still to be acted on after the run; absent when a screen opened."},
            "opened": {"type": "string", "description": "The panel an action opened, which ended the run."},
            "next_step": {"type": "string"}
        }),
        "game_recruitment_read" => json!({
            "tiles": {"type": "array", "items": {"type": "object"}, "description": "{label, value, extra} as the side tiles show them."},
            "transfer_window": {"type": "array", "items": {"type": "string"}},
            "scout_reports": {"type": "array", "items": {"type": "object"}, "description": "{name, age, nation, club, division, positions, role, value, value_low, value_high, grade, recommendation, flags}."},
            "next_step": {"type": "string"}
        }),
        "game_player_read" => json!({
            "name": {"type": "string"},
            "positions": {"type": "array", "items": {"type": "string"}},
            "roles": {"type": "array", "items": {"type": "string"}},
            "attributes": {"type": "array", "items": {"type": "object"}, "description": "{section, attributes: [{name, value}]}."},
            "left_foot": {"type": ["string", "null"]},
            "right_foot": {"type": ["string", "null"]},
            "height": {"type": ["string", "null"]},
            "reputation": {"type": ["string", "null"]},
            "personality": {"type": ["string", "null"]},
            "traits": {"type": "array", "items": {"type": "string"}},
            "next_step": {"type": "string"}
        }),
        "game_transfer_offer" => json!({
            "player": {"type": ["string", "null"]},
            "club": {"type": ["string", "null"]},
            "menu_entry": {"type": "string"},
            "kind": {"type": "string"},
            "director_advice": {"type": "array", "items": {"type": "string"}},
            "used_suggestion": {"type": ["string", "null"]},
            "fee": {"type": ["object", "null"], "description": "{euros, shows}."},
            "terms": {"type": "array", "items": {"type": "object"}, "description": "{label, values}."},
            "transfer_cost": {"type": ["object", "null"], "description": "{text, euros}."},
            "total_cost": {"type": ["object", "null"], "description": "{text, euros}."},
            "budgets": {"type": "array", "items": {"type": "object"}, "description": "{label, available, euros}."},
            "transfer_status": {"type": ["string", "null"]},
            "player_info": {"type": "array", "items": {"type": "object"}},
            "considerations": {"type": "array", "items": {"type": "string"}},
            "fees": {"type": "array", "items": {"type": "object"}, "description": "Additional fee rows as the card shows them: {type, chosen, options, amount {euros, text}}."},
            "clauses": {"type": "array", "items": {"type": "object"}, "description": "Clause rows, as fees: a transfer's additional clauses, or a loan's clauses with enabled."},
            "fee_types": {"type": "array", "items": {"type": "string"}, "description": "Fee types the add menu offers."},
            "clause_types": {"type": "array", "items": {"type": "string"}, "description": "Clause types the add menu offers; on a loan, only those it can still add."},
            "loan_terms": {"type": "array", "items": {"type": "object"}, "description": "Loan only: the loan's own rows (monthly fees, wage shares, duration), as fees, with enabled."},
            "loan_options": {"type": "array", "items": {"type": "object"}, "description": "Loan only: the loan option rows, as fees, with enabled."},
            "option_types": {"type": "array", "items": {"type": "string"}, "description": "Loan only: options the add menu can still add."},
            "terms_set": {"type": "array", "items": {"type": "object"}, "description": "Each requested term as read back after it was set, with section and added, or {type, removed}."},
            "undone": {"type": "integer", "description": "In a preview: edits undone before leaving the card."},
            "submitted": {"type": "boolean"},
            "pressed": {"type": "string"},
            "dialog": {"type": ["object", "null"]},
            "response": {"type": "array", "items": {"type": "string"}, "description": "What the director of football said after the offer was sent."},
            "next_step": {"type": "string"}
        }),
        "game_player_offer_to_clubs" => json!({
            "player": {"type": "string"},
            "entry": {"type": "string", "description": "The menu entry as the game labels it."},
            "kind": {"type": "string", "description": "transfer or loan, as the card shows it."},
            "targets": {"type": "array", "items": {"type": "string"}, "description": "The clubs the target picker showed chosen."},
            "sent_to": {"type": ["string", "null"], "description": "The director's note naming the clubs the offer goes to."},
            "card": {"type": "object", "description": "kind, the targets count and the list and explore checkboxes, as the card showed them before sending or undoing."},
            "opened_as": {"type": "object", "description": "The same, as the card opened."},
            "earlier_edits_undone": {"type": "integer", "description": "Undo presses that took back edits an earlier visit left on the card."},
            "says": {"type": "array", "items": {"type": "string"}},
            "actions": {"type": "array", "items": {"type": "string"}},
            "considerations": {"type": "array", "items": {"type": "string"}},
            "player_info": {"type": "object"},
            "categories": {"type": "array", "items": {"type": "object"}, "description": "In a preview: each target category and the clubs it lists."},
            "submitted": {"type": "boolean"},
            "undone": {"type": "integer"},
            "pressed": {"type": "string"},
            "entry_listed": {"type": "boolean", "description": "Whether the menu still lists the entry after sending."},
            "note": {"type": "string", "description": "Set when the card's list checkbox is ticked: sending also lists him."},
            "next_step": {"type": "string"}
        }),
        "game_clause_activate" => json!({
            "player": {"type": "string"},
            "clause": {"type": "string", "description": "contract_extension or buy_back."},
            "entry": {"type": "string", "description": "The menu entry as the game labels it."},
            "question": {"type": "object", "description": "The game's question: title, message (the years or the price), answered (yes or no), closed."},
            "activated": {"type": "boolean"},
            "entry_listed": {"type": "boolean", "description": "Whether the menu still lists the entry after the call."},
            "offer_out": {"type": ["boolean", "null"], "description": "For a buy-back, whether the transfer menu lists an offer to withdraw."},
            "next_step": {"type": "string"}
        }),
        "game_player_release" => json!({
            "player": {"type": "string"},
            "how": {"type": "string"},
            "entry": {"type": "string", "description": "The menu entry as the game labels it."},
            "question": {"type": "object", "description": "The game's question, {title, message, answered, closed}."},
            "notice": {"type": ["object", "null"], "description": "A notice the game showed after the answer, {title, message, closed}."},
            "released": {"type": "boolean"},
            "entry_listed": {"type": ["boolean", "null"], "description": "Whether his contract folder still lists the entry after the call; null when his menu has no contract folder."},
            "next_step": {"type": "string"}
        }),
        "game_loan_recall" => json!({
            "player": {"type": "string"},
            "direction": {"type": "string", "enum": ["loan_out", "loan_in"], "description": "Whether the ended loan was a player loaned out (recall) or loaned in (terminate)."},
            "entry": {"type": "string", "description": "The menu entry as the game labels it."},
            "recallable": {"type": "boolean", "description": "Whether the entry is still enabled after the call."},
            "recalled": {"type": "boolean"},
            "question": {"type": ["object", "null"], "description": "The game's question, {title, message, closed}."},
            "notice": {"type": ["object", "null"], "description": "The notice the game showed after the question, {title, message, closed}."},
            "note": {"type": "string"},
            "next_step": {"type": "string"}
        }),
        "game_transfer_offer_withdraw" => json!({
            "player": {"type": "string"},
            "entry": {"type": "string", "description": "The menu entry as the game labels it."},
            "offer_out": {"type": "boolean", "description": "Whether an offer is still out after the call."},
            "withdrawn": {"type": "boolean"},
            "dialog_title": {"type": ["string", "null"]},
            "dialog_message": {"type": ["string", "null"]},
            "dialog_confirmed": {"type": "boolean"},
            "note": {"type": "string"},
            "next_step": {"type": "string"}
        }),
        "game_contract_negotiate" => json!({
            "person": {"type": ["string", "null"]},
            "job": {"type": ["string", "null"]},
            "says": {"type": "array", "items": {"type": "string"}},
            "actions": {"type": "array", "items": {"type": "string"}},
            "action_states": {"type": "array", "items": {"type": "object"}, "description": "Label and enabled state per action."},
            "can_propose": {"type": "boolean", "description": "Whether the first action is enabled."},
            "capped_terms": {"type": "array", "items": {"type": "object"}, "description": "Rendered rows with a possible cap warning."},
            "opened_entry": {"type": ["string", "null"]},
            "open_dialog": {"type": ["object", "null"]},
            "terms": {"type": "array", "items": {"type": "object"}, "description": "{label, values}."},
            "staff": {"type": "object", "description": "count/max per department."},
            "wage": {"type": ["object", "null"], "description": "{euros, shows}."},
            "term_rows": {"type": ["array", "null"], "items": {"type": "object"}, "description": "One per rendered contract term row, after any edits: {index, occurrence, term, section (main or add_on), value as shown, euros, choice, removable, notes}; on a plain read also options for a choice row. null when the rows could not be read (term_rows_error says why)."},
            "term_rows_error": {"type": ["string", "null"]},
            "terms_set": {"type": ["array", "null"], "items": {"type": "object", "properties": {"term": {"type": "string"}, "euros": {"type": ["integer", "null"]}, "added": {"type": "boolean"}, "removed": {"type": "boolean"}, "asked": {"type": "integer"}, "clamped": {"type": "boolean"}}}, "description": "Each edit's row as read back (as term_rows; an add also carries added: true), or {term, removed}. When the game kept another amount than the one asked, the row also carries asked (the amount passed) and clamped: true; euros is what it kept."},
            "bonus_types": {"type": "array", "items": {"type": "object", "properties": {"type": {"type": "string"}, "available": {"type": "boolean"}, "choices": {"type": "array", "items": {"type": "string"}}, "further_choices": {"type": "array", "items": {"type": "object", "properties": {"choice": {"type": "string"}, "choices": {"type": "array", "items": {"type": "string"}}}}}}}, "description": "On a read of a player's contract at the contract stage: {type, available} per bonus its add menu lists; a type already on the card is not available. A type that asks a further choice in a submenu also lists choices, and further_choices [{choice, choices}] for each choice that opens one more level."},
            "clause_types": {"type": "array", "items": {"type": "object"}, "description": "As bonus_types, for contract clauses, with the same choices and further_choices."},
            "promise_types": {"type": "array", "items": {"type": "object"}, "description": "On a read at the promises stage, in place of bonus_types and clause_types: {type, available} per promise its add menu lists."},
            "pressed": {"type": "string"},
            "dialog": {"type": ["object", "null"]},
            "outcome": {"type": "object", "properties": {
                "closed": {"type": "boolean", "description": "Only whether the negotiation card closed."},
                "verification_scope": {"type": "string", "enum": ["negotiation_card_only"]},
                "contract_verified": {"type": "boolean", "description": "False on sign: the resulting contract has not been independently read back."}
            }, "description": "Sign reports negotiation_card_only, contract_verified false. {closed, response} on closure (response may be empty); {closed: false, stage_agreed, response, opened} when sign agreed a stage and opened the next; {closed: false, stage_agreed: false, proposed: true, response, actions} when changed terms made sign a proposal (Sugerir Termos) the person answered, leaving the card on the same stage; {closed, cancelled} after cancel."},
            "next_terms": {"type": "object", "description": "After a stage is agreed: the next stage's {says, actions, terms}."},
            "next_step": {"type": "string"}
        }),
        "game_transfer_status" => json!({
            "player": {"type": "string"},
            "status": {"type": "object", "description": "{transfer_value, transfer_status, loan_status, asking_price {shows, euros}, interest {offers, active, rumoured}}; after a change, as the page then shows it."},
            "before": {"type": "object", "description": "After a change: the status before it."},
            "options": {"type": "object", "description": "When reading: the transfer_status and loan_status options the page offers."},
            "asking_price": {"type": ["object", "null"], "description": "{euros, shows} when set."},
            "dialog": {"type": ["object", "null"]},
            "confirmed": {"type": "boolean"},
            "next_step": {"type": "string"}
        }),
        "game_save_as" => json!({
            "name": {"type": "string"},
            "paths": {"type": "array", "items": {"type": "string"}, "description": "Where the new save was written."},
            "next_step": {"type": "string"}
        }),
        "game_load_save" => json!({
            "name": {"type": "string", "description": "The save the details pane named before the load."},
            "dialog": {"type": ["object", "null"], "description": "The game's save-first question and the answer given, when it asked."},
            "next_step": {"type": "string"}
        }),
        "game_trade_offer" => {
            let mut props = serde_json::Map::new();
            for part in [
                json!({
                    "kind": {"type": "string", "enum": ["trade", "transfer", "loan", "trade_reply"], "description": "trade (TradeOfferTool), a cash or loan offer (transfer, TransferOfferTool), or a dynamic-card MLS trade reply (trade_reply) with its inbox options; counter edits a cash or loan offer's terms or a trade reply's TradeOfferTool builder items, while a trade reply accepts or rejects through its inbox option."},
                    "title": {"type": ["string", "null"]},
                    "speaker": {"type": ["string", "null"]},
                    "role": {"type": ["string", "null"]},
                    "advice": {"type": "array", "items": {"type": "string"}},
                    "actions": {"type": "array", "items": {"type": "string"}},
                    "read_only": {"type": "boolean", "description": "trade_reply: true when the message offers no dispatchable accept or reject inbox option."},
                    "can_respond": {"type": "boolean", "description": "trade_reply: whether the inbox message is still respondable."},
                    "responded": {"type": "boolean", "description": "trade_reply: whether the inbox message was already answered."},
                    "options": {"type": "array", "items": {"type": "object"}, "description": "trade_reply: the inbox options, each with index, label, dispatchable and needs_navigation."},
                    "from_club": {"type": ["string", "null"], "description": "trade_reply: the club offering items."},
                    "to_club": {"type": ["string", "null"], "description": "trade_reply: the club receiving the offer."},
                    "traded_out": {"type": "array", "items": {"type": "object"}, "description": "trade_reply: items the offering club wants, {value, kind}."},
                    "body": {"type": ["string", "null"], "description": "trade_reply: the message body."},
                    "complete": {"type": "boolean", "description": "trade_reply: whether the attachment scan was complete."},
                    "receive": {"type": "object", "description": "What the club would receive: {club, items [{kind, value}]}."},
                    "give": {"type": "object", "description": "What the club would give: {club, items [{kind, value}]}."},
                    "club": {"type": ["string", "null"], "description": "A cash offer: the club offering."},
                    "player": {"type": ["string", "null"], "description": "A cash offer: the club's player it is for."},
                    "terms": {"type": "array", "description": "A cash offer: each term's label and the values shown under it (fee, instalments, add-ons)."},
                    "transfer_cost": {"type": ["object", "null"], "description": "A cash offer: the fee, {text, euros}."},
                    "total_cost": {"type": ["object", "null"], "description": "A cash offer: the fee with every add-on, {text, euros}."},
                    "notes": {"type": "array", "items": {"type": "string"}, "description": "A cash offer: the Director of Football's notes (deadline, sell-on, solidarity)."}
                }),
                json!({
                    "applied": {"type": "boolean", "description": "accept/reject: false on dry-run preview, true once applied."},
                    "dry_run": {"type": "boolean", "description": "accept/reject preview: true when apply is false."},
                    "action": {"type": "string", "description": "accept/reject: the answer requested."},
                    "reply": {"type": "object", "description": "trade_reply: the reply as it was read before answering."},
                    "via": {"type": "string", "enum": ["card", "inbox_option", "trade_builder"], "description": "accept: whether the offer was accepted via the card button or via the inbox message's Accept option fallback; counter on a trade reply: trade_builder."},
                    "action_label": {"type": ["string", "null"], "description": "accept preview on card: the matched card action label."},
                    "option_index": {"type": "integer", "description": "accept via inbox_option: the matched inbox option index."},
                    "option_label": {"type": "string", "description": "accept via inbox_option: the matched inbox option label."},
                    "index": {"type": "integer", "description": "accept via inbox_option: the verified inbox message index."},
                    "message_id": {"type": ["string", "null"], "description": "accept via inbox_option or trade_reply: the verified stable inbox message id."},
                    "response": {"type": "object", "description": "accept via inbox_option: the raw inbox_respond bridge receipt."}
                }),
                json!({
                    "pressed": {"type": ["string", "null"]},
                    "dialog": {"type": ["object", "null"]},
                    "says": {"type": "array", "items": {"type": "string"}, "description": "counter on a trade reply: the card's bubbles after Make Offer."},
                    "stage_actions": {"type": ["array", "null"], "items": {"type": "string"}, "description": "counter on a trade reply: actions shown when the card moved to another stage instead of closing."},
                    "offer": {"type": "object", "description": "After an answer or trade counter: the offer or trade builder card as it was read before it."},
                    "items_set": {"type": "array", "items": {"type": "object"}, "description": "counter on a trade reply: each requested give/receive item as read back (or removed), with side, kind, removed and item {kind, value, euros}."},
                    "request": {"type": "object", "description": "shop: your trade request as it was read before it was sent."},
                    "closed": {"type": "boolean", "description": "After an answer: whether the card closed."},
                    "offered": {"type": "array", "description": "counter: the offer's terms as the card opened; trade_reply: items offered by the other club, {value, kind}."},
                    "used_suggestion": {"type": ["string", "null"], "description": "counter: the suggestion action pressed."},
                    "fee": {"type": ["object", "null"], "description": "counter: the fee set and the amount the card shows."},
                    "terms_set": {"type": "array", "items": {"type": "object"}, "description": "counter: each requested term as read back."},
                    "loan_terms": {"type": "array", "items": {"type": "object"}, "description": "counter on a loan: the loan's rows after the edits."},
                    "clauses": {"type": "array", "items": {"type": "object"}, "description": "counter: the clauses after the edits."},
                    "loan_options": {"type": "array", "items": {"type": "object"}, "description": "counter on a loan: the options after the edits."},
                    "fees": {"type": "array", "items": {"type": "object"}, "description": "counter on a transfer: the additional fees after the edits."},
                    "submitted": {"type": "boolean", "description": "counter: whether the counteroffer was sent."},
                    "undone": {"type": "integer", "description": "counter preview: the Undo presses that restored the offer's terms."},
                    "actions_restored": {"type": "array", "items": {"type": "string"}, "description": "counter preview: the card's actions after the undo, the ones it opened with."},
                    "message": {"type": ["object", "null"], "description": "counter sent: the offer's message read again, {index, title, body, responded}."},
                    "next_step": {"type": "string"}
                }),
            ] {
                if let Value::Object(map) = part {
                    props.extend(map);
                }
            }
            Value::Object(props)
        }
        "game_meeting" => json!({
            "closed": {"type": "boolean"},
            "concluded": {"type": "boolean", "description": "False when the meeting was left by its exit: its message still waits, and reopening it resumes the conversation."},
            "rounds": {"type": "integer"},
            "ended_with": {"type": ["string", "null"], "description": "The end option's label, or exit; null when the last choice closed the card."},
            "transcript": {"type": "array", "items": {"type": "object"}},
            "groups": {"type": "array", "description": "With list_only: the groups and options on screen."},
            "next_step": {"type": "string"}
        }),
        "game_tactic_choose" => json!({
            "slot": {"type": "integer"},
            "tactic": {"type": "string", "description": "The active tactic's label as the picker shows it."},
            "changed": {"type": "boolean"},
            "previous": {"type": "object", "description": "{slot, tactic} active before."},
            "slots": {"type": "array", "items": {"type": "integer"}, "description": "The slots the club has a tactic in."},
            "next_step": {"type": "string"}
        }),
        "game_team_instructions_read" => json!({
            "in_possession": {"type": "array", "items": {"type": "object"}},
            "out_of_possession": {"type": "array", "items": {"type": "object"}}
        }),
        "game_team_instructions_set" => json!({
            "confirmed": {"type": "boolean"},
            "changed": {"type": "boolean"},
            "phase": {"type": "string"},
            "index": {"type": "integer"},
            "before": {"type": "string"},
            "after": {"type": "string"}
        }),
        "game_opposition_instructions_read" => json!({
            "advisor": {},
            "advice": {},
            "advice_counter": {},
            "count": {"type": "integer"},
            "players": {"type": "array", "items": {"type": "object"}}
        }),
        "game_opposition_instructions_set" => json!({
            "confirmed": {"type": "boolean"},
            "player": {"type": "string"},
            "instruction": {"type": "string"},
            "value": {"type": "string"},
            "options": {"type": "array", "items": {"type": "string"}}
        }),
        "game_tactic_create" => json!({
            "created": {"type": "boolean", "description": "Always true: a wizard still open afterwards is an error."},
            "style": {"type": "string"},
            "in_possession": {"type": "string"},
            "out_of_possession": {"type": "string"},
            "options": {"type": "object", "description": "Every option each page offered."},
            "random": {"type": "boolean"},
            "seed": {"type": "integer"},
            "open_panels": {"type": "array"},
            "next_step": {"type": "string"}
        }),
        "game_set_pieces_setup" => json!({
            "confirmed": {"type": "boolean", "description": "True once the wizard was confirmed (a wizard still on a step afterwards is an error); false when nothing was pressed."},
            "changed": {"type": "boolean", "description": "Set to false when nothing was pressed: set pieces still delegated without apply: true, or already in control with the wizard finished."},
            "delegated_to": {"type": ["string", "null"], "description": "Without apply: true on the delegated view: the staff member responsible."},
            "take_control_enabled": {"type": "boolean", "description": "Without apply: true on the delegated view: whether Take Control can be pressed."},
            "took_control_from": {"type": ["string", "null"], "description": "Set when this call took control from a staff member."},
            "state": {"type": "object", "description": "The editor read back after the wizard, or as found: set piece type, scenario, delivery, taker, aim."},
            "steps": {"type": "array", "items": {"type": "object"}},
            "open_panels": {"type": "array"},
            "next_step": {"type": "string"}
        }),
        "game_lineup_set" => json!({
            "confirmed": {"type": "boolean", "description": "Always true: an unconfirmed pick is an error."},
            "changed": {"type": "boolean"},
            "player": {"type": "string"},
            "player_index": {"type": "integer"},
            "slot": {"type": "integer"},
            "from": {"type": ["integer", "null"], "description": "The player's selection index before the pick."},
            "displaced": {"description": "The slot's previous occupant and where the game moved him, or null."}
        }),
        "game_lineup_clear" => json!({
            "confirmed": {"type": "boolean", "description": "Always true: an unconfirmed clear is an error."},
            "changed": {"type": "boolean"},
            "slot": {"type": "integer"},
            "cleared": {"description": "The person taken out (person, player_index, and now: the selection index the game left him at — -1 for a bench player still bound but out of the selection, null for a pitch player the screen no longer binds, who game_lineup_set therefore cannot put back; use the slot's dropdown or game_quick_pick), or null when the slot was empty."}
        }),
        "game_roles_read" => json!({
            "slots": {"type": "array", "items": {"type": "object"}, "description": "Pitch slots in selection order: slot, person, player_index, in_possession {role, value}, out_of_possession {role, value}."},
            "complete": {"type": "boolean", "description": "Whether all eleven pitch slots were read."}
        }),
        "game_role_set" => json!({
            "confirmed": {"type": "boolean", "description": "Always true: an unconfirmed change is an error."},
            "changed": {"type": "boolean"},
            "slot": {"type": "integer"},
            "person": {"type": "string"},
            "phase": {"type": "string"},
            "scope": {"type": "string"},
            "scope_before": {"type": ["string", "null"], "description": "The scope the card showed when it opened."},
            "label": {"type": "string", "description": "The card's label for the role chosen."},
            "before": {"type": "object", "description": "{role, value} before the call."},
            "after": {"type": "object", "description": "{role, value} read back."},
            "options": {"type": "array", "items": {"type": "object"}, "description": "The card's roles as {label, role}; role is null for a label not in the Portuguese table."},
            "also_changed": {"type": "array", "items": {"type": "object"}, "description": "Other slots and phases whose role changed: {slot, phase, before, after}."},
            "header": {"type": ["string", "null"], "description": "The card's phase header."}
        }),
        "game_player_instructions_read" => json!({
            "slot": {"type": "integer"},
            "person": {"type": "string"},
            "phase": {"type": "string"},
            "scope": {"type": "string"},
            "count": {"type": "integer"},
            "instructions": {"type": "array", "items": {"type": "object"}}
        }),
        "game_player_instructions_set" => json!({
            "confirmed": {"type": "boolean"},
            "changed": {"type": "boolean"},
            "slot": {"type": "integer"},
            "person": {"type": "string"},
            "phase": {"type": "string"},
            "scope": {"type": "string"},
            "applied": {"type": "array", "items": {"type": "object"}},
            "instructions": {"type": "array", "items": {"type": "object"}}
        }),
        "game_team_sheet" => json!({
            "pitch": {"type": "array", "items": {"type": "object"}, "description": "Selection indexes 0-10, in order."},
            "bench": {"type": "array", "items": {"type": "object"}},
            "left_out": {"type": "array", "items": {"type": "object"}},
            "complete": {"type": "boolean", "description": "Whether the table showed all eleven."}
        }),
        "game_squad_register" => json!({
            "asked_assistant": {"description": "The assistant-pick button label pressed, or null."},
            "players": {"type": "array", "items": {"type": "object"}},
            "quotas": {"type": "array", "items": {"type": "string"}},
            "window_closed": {"type": "boolean"},
            "sent": {"description": "The confirmation dialog's answer, or null when nothing was sent."},
            "next_step": {"type": "string"}
        }),
        "game_squad_numbers_set" => json!({
            "asked_assistant": {"description": "The assistant-assign button label pressed, or null."},
            "players": {"type": "array", "items": {"type": "object"}},
            "sent": {"description": "The confirmation dialog's answer, or null when nothing was sent."},
            "next_step": {"type": "string"}
        }),
        "game_quick_pick" => json!({
            "confirmed": {"type": "boolean", "description": "True when the pick or mode completed."},
            "listed": {"type": "boolean"},
            "mode": {"type": "string"},
            "label": {"type": "string"},
            "options": {"type": "array", "items": {"type": "string"}},
            "aliases": {"type": "array", "items": {"type": "string"}},
            "changed": {"type": "boolean"},
            "pitch": {"type": "array", "items": {"type": "object"}, "description": "Selection indexes 0-10, in order."},
            "bench": {"type": "array", "items": {"type": "object"}}
        }),
        "game_ui_find" => json!({
            "matches": {"type": "array", "items": {"type": "object"}},
            "visited": {"type": "integer"},
            "complete": {"type": "boolean"}
        }),
        "game_ui_press" => json!({
            "path": {"type": "string"},
            "via": {"type": "string", "description": "How the game control was pressed."},
            "control": {"type": "string", "description": "self, ancestor, descendant, event, or link when a text's link was followed."}
        }),
        "game_ui_pointer" => json!({
            "sent": {"type": "array", "items": {"type": "string"}, "description": "The events sent, with a count when repeated (PointerMoveEvent x6)."},
            "failed": {"type": "array", "items": {"type": "string"}, "description": "The events that threw, with the error."},
            "world_bound": {"type": "object", "description": "The source's {x, y, width, height} in panel coordinates."},
            "point": {"type": "object", "description": "{x, y} the press went to."},
            "to_world_bound": {"type": "object"},
            "to_point": {"type": "object"},
            "via": {"type": "string"}
        }),
        "game_ui_hover" => json!({
            "path": {"type": "string"},
            "via": {"type": "string", "description": "Which hover events were dispatched."}
        }),
        "game_ui_set_value" => json!({
            "path": {"type": "string"},
            "field": {"type": "string"},
            "value": {},
            "max": {"type": "number", "description": "A scroll view's largest offset."}
        }),
        "game_manager_profile_create" => json!({
            "created": {"type": "boolean", "description": "Always true: a profile not listed afterwards is an error."},
            "first_name": {"type": "string"},
            "last_name": {"type": "string"},
            "choices": {"type": "object"},
            "attributes": {"type": "object", "description": "The summary screen's coaching and mental attributes, {coaching: {label: level}, mental: {label: level}}, in the game's language."},
            "seed": {"type": "integer"},
            "screen": {"type": "string"}
        }),
        "game_new_career" => json!({
            "screen": {"type": "string", "description": "Always GameCreationQuickStart."},
            "profile": {"type": ["string", "null"]},
            "open_panels": {"type": "array"}
        }),
        "game_new_career_club" => json!({
            "team_type": {"type":"string","description":"nation for national-team selection."},
            "verified": {"type":"boolean","description":"For national teams, the selected row and national team header both match."},
            "nation": {"type": ["object", "null"], "description": "{continent, nation} when a nation was chosen; null when the screen's was kept."},
            "league": {"type": "string"},
            "club": {"type": "string"},
            "game_setup": {"type": ["string", "null"], "description": "The quick start's game setup screen line naming the club; null after Advanced Setup, which has no such screen."},
            "profile": {"type": ["string", "null"]},
            "seed": {"type": "integer"},
            "gender": {"type": ["string", "null"], "description": "After Advanced Setup: the gender row chosen, as the game labels it."},
            "screen": {"type": "string", "description": "GameCreationLoadingScreen after world creation starts, or GameCreationAdvancedSetupChooseTeamScreen after selecting a national team without starting the world."}
        }),
        "game_match_play" => json!({
            "stages": {"type": "array", "items": {"type": "object"}, "description": "One entry per step done: {stage, did}."},
            "stopped_at": {"type": "string", "description": "The stage the run ended in: finished, match, team_talk or team_selection."},
            "flow_state": {"type": "string"},
            "score": {"type": ["string", "null"], "description": "As the game prints it, home side first, for example 0 - 5."},
            "goals": {"type": ["array", "null"], "description": "The printed score as [home, away]."},
            "opponent": {"type": ["string", "null"]},
            "venue": {"type": ["string", "null"], "enum": ["home", "away", "neutral", null], "description": "Where the managed club played, from the fixtures list."},
            "goals_for": {"type": ["integer", "null"], "description": "The managed club's goals; null at a neutral venue or with no venue read."},
            "goals_against": {"type": ["integer", "null"]},
            "outcome": {"type": ["string", "null"], "enum": ["win", "draw", "loss", null]},
            "penalties": {"type": ["array", "null"], "description": "The shoot-out as [home, away], when the fixtures cell prints one."},
            "shootout": {"type": ["string", "null"], "enum": ["win", "loss", null], "description": "The managed club's shoot-out, when penalties and the venue are known."},
            "source": {"type": "string", "description": "post_match_news, fixtures, inbox or none."},
            "headline": {"type": ["string", "null"], "description": "With source inbox: the title of the message that arrived with the match, preferring one that prints a score."},
            "message_index": {"type": ["integer", "null"], "description": "With source inbox: the message to read with game_inbox_view."},
            "scoreline": {"type": ["string", "null"], "description": "With source inbox: the first score the message prints, as written (not oriented)."},
            "match_screen": {"type": "object", "description": "With mode watch: the clock and score on screen. The match runs on live; call again without watch for the instant result."},
            "team_talk": {"type": "object", "description": "With until team_talk: groups [{label, enabled}], statements [{index, text, assistant_recommended}], players [{name, reaction}], talk_supported true."}
        }),
        "game_team_talk" => json!({
            "delivered": {"type": "boolean"},
            "team_talk": {"type": "object"}
        }),
        "game_match_sub" => json!({
            "substituted": {"type": "boolean"}
        }),
        "game_match_tactics" => json!({
            "changed": {"type": "boolean"}
        }),
        "game_press_conference" => json!({
            "finished": {"type": "boolean"},
            "transcript": {"type": "array", "items": {"type": "object"}}
        }),
        "game_set_pieces_manage" => json!({
            "changed": {"type": "boolean"}
        }),
        "game_penalties_manage" => json!({
            "changed": {"type": "boolean"},
            "takers": {"type": "array", "items": {"type": "object", "properties": {"rank": {"type": "string"}, "player": {"type": "string"}}}, "description": "The takers in order once the list settled on the whole list, each {rank, player}. A list that never settles is not_confirmed, with before, takers and expected (or player_listed for an add) in its details."},
            "before": {"type": "array", "items": {"type": "object"}, "description": "After an action: the takers before it."},
            "player": {"type": "string"},
            "action": {"type": "string"},
            "add_enabled": {"type": "boolean", "description": "An add preview: whether the add button is enabled for the selected player."},
            "note": {"type": "string"}
        }),
        "game_set_piece_takers_manage" => json!({
            "changed": {"type": "boolean"},
            "left_foot": {"type": "array", "items": {"type": "object"}},
            "right_foot": {"type": "array", "items": {"type": "object"}}
        }),
        "game_staff_hire" => json!({
            "staff": {"type": "string"}
        }),
        "game_training_schedule_set" => json!({
            "confirmed": {"type": "boolean"}
        }),
        "game_club_facilities_read" => json!({
            "facilities_count": {"type": "integer"},
            "affiliates_count": {"type": "integer"}
        }),
        "game_squad_planner_read" => json!({
            "season": {"type": "string"},
            "positions_count": {"type": "integer"}
        }),
        "game_squad_planner_edit" => json!({
            "changed": {"type": "boolean"},
            "ranked_players": {"type": "array", "items": {"type": "string"}}
        }),
        "game_squad_move_player" => json!({
            "executed": {"type": "boolean"},
            "player": {"type": "string"}
        }),
        "game_match_report_read" => json!({
            "home_team": {"type": "string"},
            "away_team": {"type": "string"},
            "score": {"type": ["string", "null"]},
            "ratings_count": {"type": "integer"},
            "ratings": {"type": "array", "items": {"type": "object"}}
        }),
        "game_match_stats_read" => json!({
            "clock": {"type": ["string", "null"]},
            "home_team": {"type": ["string", "null"]},
            "away_team": {"type": ["string", "null"]},
            "score": {"type": ["string", "null"]},
            "home_stats": {"type": "object"},
            "away_stats": {"type": "object"}
        }),
        "game_match_shout" => json!({
            "delivered": {"type": "boolean"},
            "available": {"type": "array", "items": {"type": "string"}}
        }),
        "game_captains_manage" => json!({
            "captain": {"type": ["string", "null"]},
            "vice_captain": {"type": ["string", "null"]},
            "changed": {"type": "boolean"},
            "candidates": {"type": "array", "items": {"type": "object"}}
        }),
        "game_medical_read" => json!({
            "injuries_count": {"type": "integer"},
            "injuries": {"type": "array", "items": {"type": "object"}},
            "risk": {"type": "object"},
            "monitoring": {"type": "object"},
            "season_summary": {"type": "object"}
        }),
        "game_medical_manage" => json!({
            "player": {"type": "string"},
            "action": {"type": "string"},
            "confirmed": {"type": "boolean"},
            "changed": {"type": "boolean"}
        }),
        "game_competitions_list" => json!({
            "fog_of_war_safe": {"type": "boolean"},
            "count": {"type": "integer"},
            "competitions": {"type": "array", "items": {"type": "object"}}
        }),
        "game_competition_read" => json!({
            "fog_of_war_safe": {"type": "boolean"},
            "competition": {"type": "string"},
            "competition_id": {"type": "integer"},
            "section": {"type": "string"},
            "panel": {"type": "string"},
            "dropdowns": {"type": "array", "items": {"type": "string"}},
            "text_count": {"type": "integer"},
            "leaders_count": {"type": "integer"},
            "leaders": {"type": "array", "items": {"type": "object"}},
            "suspensions_count": {"type": "integer"},
            "suspensions": {"type": "array", "items": {"type": "object"}},
            "award_title": {"type": ["string", "null"]},
            "history_count": {"type": "integer"},
            "history": {"type": "array", "items": {"type": "object"}},
            "texts": {"type": "array", "items": {"type": "string"}}
        }),
        "game_standings_read" => json!({
            "competition": {"type": "string"},
            "tables_count": {"type": "integer"},
            "tables": {"type": "array", "items": {"type": "object"}}
        }),
        "game_supporters_read" => json!({
            "summary": {"type": ["string", "null"]},
            "profile": {"type": "array", "items": {"type": "object"}},
            "metrics": {"type": "array", "items": {"type": "object"}},
            "expectations": {"type": "array", "items": {"type": "object"}}
        }),
        "game_promises_read" => json!({
            "empty": {"type": "boolean"},
            "lines_count": {"type": "integer"},
            "lines": {"type": "array", "items": {"type": "string"}}
        }),
        "game_internationals_read" => json!({
            "count": {"type": "integer"},
            "competitions": {"type": "array", "items": {"type": "object"}},
            "players": {"type": "array", "items": {"type": "object"}},
            "complete": {"type": "boolean"}
        }),
        "game_internationals_manage" => json!({
            "changed": {"type": "boolean"},
            "confirmed": {"type": "boolean"},
            "player": {"type": "string"},
            "competition": {"type": ["string", "null"]},
            "action_entry": {"type": "string"},
            "instruction": {"type": "string"},
            "current": {"type": ["string", "null"]},
            "instructions": {"type": ["string", "null"]},
            "instructions_before": {"type": ["string", "null"]},
            "options": {"type": "array", "items": {"type": "object"}},
            "selected_preview": {"type": ["string", "null"]},
            "row_present": {"type": "boolean"}
        }),
        "game_discipline_read" => json!({
            "tab": {"type": "string"},
            "lines_count": {"type": "integer"},
            "lines": {"type": "array", "items": {"type": "string"}}
        }),
        "game_discipline_manage" => json!({
            "mode": {"type": "string"},
            "changed": {"type": "boolean"},
            "confirmed": {"type": "boolean"}
        }),
        "game_holiday_go" => json!({
            "started": {"type": "boolean"},
            "days": {"type": "integer"}
        }),
        "game_job_market_read" => json!({
            "summary": {"type": ["string", "null"]},
            "available_only": {"type": "boolean"},
            "job_type": {"type": ["string", "null"], "description": "The job_type the read filtered on, or null when the filter was left as it stood."},
            "rows_read": {"type": "integer", "description": "Distinct table rows read across every scrolled view, before available_only."},
            "complete": {"type": "boolean", "description": "Whether the read scrolled to the bottom of the table."},
            "count": {"type": "integer"},
            "jobs": {"type": "array", "items": {"type": "object"}}
        }),
        "game_job_apply" => json!({
            "action": {"type": "string"},
            "confirmed": {"type": "boolean"},
            "changed": {"type": "boolean"},
            "summary": {"type": ["string", "null"], "description": "The header's count of available jobs, after the call."},
            "before": {"type": "object", "description": "{club, status, advert, apply_enabled, declare_interest_enabled} before the press."},
            "after": {"type": ["object", "null"], "description": "The same, read back after the press."}
        }),
        "game_career_manage" => json!({
            "action": {"type": ["string", "null"]},
            "confirmed": {"type": "boolean"}
        }),
        "game_transfer_activity_read" => json!({
            "transfer_budget": {"type": ["string", "null"]},
            "wage_budget": {"type": ["string", "null"]},
            "empty": {"type": "boolean"},
            "selected_player": {"type": ["string", "null"], "description": "The player whose offers the tool shows."},
            "offers": {"type": "array", "items": {"type": "object"}, "description": "The selected player's offers: {club, kind, terms, status, amount}, where terms are the fees and clauses as the game words them and amount is \"fee (total)\"."}
        }),
        "game_transfer_clauses_read" => json!({
            "tab": {"type": "string"},
            "count": {"type": "integer"},
            "clauses": {"type": "array", "items": {"type": "object"}},
            "selected": {"type": "object"}
        }),
        "game_transfer_history_read" => json!({
            "season": {"type": ["string", "null"]},
            "in_count": {"type": "integer"},
            "in": {"type": "array", "items": {"type": "object"}},
            "out_count": {"type": "integer"},
            "out": {"type": "array", "items": {"type": "object"}}
        }),
        "game_friendly_arrange" => json!({
            "arranged": {"type": "boolean"},
            "date": {"type": ["string", "null"]}
        }),
        "game_friendly_cancel" => json!({
            "cancelled": {"type": "boolean"},
            "confirmed": {"type": "boolean"},
            "opponent": {"type": "string"}
        }),
        "game_new_career_advanced" => json!({
            "confirmed": {"type": "boolean"},
            "panel": {"type": ["string", "null"]}
        }),
        "game_training_schedule_manage" => json!({
            "action": {"type": "string"},
            "confirmed": {"type": "boolean"}
        }),
        "game_new_career_begin" => json!({
            "phase": {"type": "string", "description": "Always in_game."},
            "pressed": {"type": "boolean", "description": "False when the career was open already."},
            "open_panels": {"type": "array"}
        }),
        "game_scouting_read" => json!({
            "section": {"type": "string"}
        }),
        "game_scouting_focus_manage" => json!({
            "action": {"type": "string"},
            "confirmed": {"type": "boolean"},
            "dialog_confirmed": {"type": "boolean"}
        }),
        "game_shortlist_read" => json!({
            "title": {},
            "shortlist": {},
            "count_label": {},
            "count": {"type": "integer"},
            "players": {"type": "array", "items": {"type": "object"}}
        }),
        "game_scouting_manage" => json!({
            "section": {"type": "string"},
            "changed": {"type": "boolean"},
            "confirmed": {"type": "boolean"}
        }),
        "game_shortlist_manage" => json!({
            "changed": {"type": "boolean"},
            "action": {"type": "string"},
            "player": {"type": "string"},
            "shortlist": {"type": "string"},
            "duration": {"type": ["string", "null"]},
            "already_shortlisted": {"type": "boolean"},
            "entry": {"type": "string"},
            "dialog_confirmed": {"type": "boolean"},
            "batch": {"type": "boolean"},
            "applied": {"type": "boolean"},
            "dry_run": {"type": "boolean"},
            "tool": {"type": "string"},
            "players": {"type": "array", "items": {"type": "string"}},
            "planned_count": {"type": "integer"},
            "requested_count": {"type": "integer"},
            "changed_count": {"type": "integer"},
            "unchanged_count": {"type": "integer"},
            "results": {"type": "array", "items": {"type": "object"}},
            "next_step": {"type": "string"}
        }),
        "game_agent_offers_read" => json!({
            "count": {"type": "integer"},
            "discard_all_enabled": {"type": "boolean"},
            "offers": {"type": "array", "items": {"type": "object"}}
        }),
        "game_agent_offers_manage" => json!({
            "action": {"type": "string"},
            "confirmed": {"type": "boolean"},
            "dismissed": {"type": "boolean"}
        }),
        "game_player_search" => json!({
            "fog_of_war_safe": {"type": "boolean"},
            "quick_filter": {},
            "quick_filter_label": {},
            "count": {"type": "integer"},
            "players": {"type": "array", "items": {"type": "object"}}
        }),
        "game_player_search_filter" => json!({
            "applied": {"type": "boolean"},
            "dry_run": {"type": "boolean"},
            "tool": {"type": "string"},
            "action": {"type": "string"},
            "scope": {"type": "string"},
            "name": {"type": ["string", "null"]},
            "events": {"type": "array", "items": {"type": "object"}},
            "dispatched": {"type": "boolean"},
            "verified": {"type": "boolean"},
            "note": {"type": "string"},
            "readback": {"type": "object"},
            "next_step": {"type": "string"}
        }),
        "game_club_vision_read" => json!({
            "board_grade": {},
            "board_mood": {},
            "supporters_mood": {},
            "culture": {"type": "array", "items": {"type": "string"}},
            "objectives": {"type": "array", "items": {"type": "object"}},
            "highlights": {"type": "array", "items": {"type": "string"}}
        }),
        "game_club_vision_negotiate" => json!({
            "panel": {"type": "string"},
            "action": {"type": "string"},
            "applied": {"type": "boolean"},
            "closed": {"type": "boolean"},
            "board_messages": {"type": "array", "items": {"type": "string"}},
            "objectives": {"type": "array", "items": {"type": "object"}},
            "seasons": {"type": "array", "items": {"type": "string"}},
            "expectations": {"type": "array", "items": {"type": "object"}},
            "budgets": {"type": "object"},
            "buttons": {"type": "object"}
        }),
        "game_season_expectations_set" => json!({
            "message": {"type": "object"},
            "applied": {"type": "boolean"},
            "expectations": {"type": "array", "items": {"type": "object"}},
            "budgets": {"type": "object"}
        }),
        "game_squad_bonuses_set" => json!({
            "message": {"type": "object"},
            "applied": {"type": "boolean"},
            "sections": {"type": "array", "items": {"type": "object"}}
        }),
        "game_finances_read" => json!({
            "overall_balance": {},
            "season_projection": {},
            "transfer_budget": {},
            "wage_budget": {},
            "scouting_budget": {},
            "monthly_income_total": {},
            "monthly_expenditure_total": {},
            "income_breakdown": {"type": "array", "items": {"type": "object"}},
            "expenditure_breakdown": {"type": "array", "items": {"type": "object"}}
        }),
        "game_board_request_make" => json!({
            "submitted": {"type": "boolean"}
        }),
        "game_budget_adjust" => json!({
            "confirmed": {"type": "boolean"},
            "closed_with": {"type": "string"},
            "before": {"type": "object"},
            "after": {"type": "object"}
        }),
        "game_mls_read" => json!({
            "view": {"type": "string"},
            "tabs": {"type": "array"},
            "salary_cap": {"type": ["object", "null"]},
            "transfer_budget": {"type": ["object", "null"]},
            "player_slots": {"type": ["object", "null"]},
            "allocations": {"type": "array"},
            "values": {"type": "array"},
            "players_found": {"type": ["integer", "null"]},
            "pick_order": {"type": "array"},
            "players": {"type": "array"}
        }),
        "game_mls_salary_cap_adjust" => json!({
            "player": {"type": "string"},
            "applied": {"type": "boolean"},
            "changed": {"type": "boolean"},
            "verified": {"type": "boolean"},
            "restored": {"type": "boolean"},
            "dialog_closed": {"type": "boolean"},
            "before": {"type": "object"},
            "preview": {"type": "object"},
            "after": {"type": "object"},
            "steps": {"type": "array"},
            "note": {"type": "string"}
        }),
        "game_mls_draft" => json!({
            "panel": {"type": "string"},
            "round": {"type": ["string", "null"]},
            "next_club": {"type": ["string", "null"]},
            "actions": {"type": "array", "items": {"type": "object"}},
            "draft_enabled": {"type": ["boolean", "null"], "description": "Whether the Draft action (slot 2) is enabled now; true after selecting a draftable prospect."},
            "prospects": {"type": "array", "items": {"type": "object"}, "description": "Visible prospect rows: {name, status, position, age, nation, contract_status, grade, drafted_club, selectable}."},
            "action": {"type": "string"},
            "label": {"type": "string"},
            "player": {"type": "string"},
            "prospect": {"type": "object"},
            "pick_label": {"type": "string", "description": "auto_draft: the Assistant's Pick menu entry chosen."},
            "recommended": {"type": "string", "description": "auto_draft: the prospect the assistant recommended."},
            "bubble": {"type": "string", "description": "auto_draft: the assistant's recommendation text."},
            "offered": {"type": "boolean"},
            "enabled": {"type": "boolean"},
            "dry_run": {"type": "boolean"},
            "applied": {"type": "boolean"},
            "verified": {"type": "boolean"},
            "panel_closed": {"type": "boolean"},
            "before": {"type": ["object", "null"]},
            "after": {"type": ["object", "null"]},
            "note": {"type": "string"}
        }),
        "game_mls_contract_budget" => json!({
            "allocation": {"type": "string"},
            "euros": {"type": ["integer", "null"]},
            "dry_run": {"type": "boolean"},
            "warning": {"type": "boolean"},
            "needs_adjustment": {"type": "boolean"},
            "applied": {"type": "boolean"},
            "verified": {"type": "boolean"},
            "planned_events": {"type": "array", "items": {"type": "integer"}},
            "events": {"type": "array", "items": {"type": "integer"}},
            "target": {"type": "string"},
            "note": {"type": "string"}
        }),
        "game_mls_waiver_claim" => json!({
            "player": {"type": "string"},
            "path": {"type": "array", "items": {"type": "string"}},
            "offered": {"type": "boolean"},
            "ran": {"type": "boolean"},
            "dry_run": {"type": "boolean"},
            "verified": {"type": "boolean"},
            "dialog_title": {"type": ["string", "null"]},
            "dialog_message": {"type": ["string", "null"]},
            "dialog_confirmed": {"type": ["boolean", "null"]},
            "waiver_after": {"type": ["object", "null"]},
            "waiver_error": {"type": ["string", "null"]},
            "preview": {"type": "object"},
            "note": {"type": "string"}
        }),
        "game_staff_responsibilities_read" => json!({
            "count": {"type": "integer"},
            "responsibilities": {"type": "array", "items": {"type": "object"}}
        }),
        "game_staff_responsibilities_set" => json!({
            "confirmed": {"type": "boolean"},
            "responsibility": {"type": "string"},
            "pressed": {"type": "string"},
            "before_person": {},
            "after": {}
        }),
        "game_staff_responsibility_assign" => json!({
            "responsibility": {"type": "string"},
            "confirmed": {"type": "boolean"},
            "changed": {"type": "boolean"},
            "before": {"type": "object", "description": "{person, job} holding it before the call."},
            "after": {"type": "object", "description": "{person, job} read back from a reopened popup."},
            "offered": {"type": "array", "items": {"type": "object"}, "description": "Without apply: true, the {name, job} the dropdown offers."},
            "list_closed": {"type": "boolean"}
        }),
        "game_staff_advert_place" => json!({
            "placed": {"type": "boolean"},
            "count": {"type": "integer", "description": "A listing: how many roles the menu offers."},
            "departments": {"type": "array", "items": {"type": "object"}, "description": "A listing: {department, roles} per department submenu, or {department: null, role} for a role at the top level."},
            "roles": {"type": "array", "items": {"type": "object"}, "description": "A listing: {department, role} per role."},
            "department": {"type": ["string", "null"]},
            "role": {"type": "string"},
            "dialog_title": {"type": ["string", "null"]},
            "dialog_message": {"type": ["string", "null"]},
            "dialog_confirmed": {"type": "boolean"},
            "note": {"type": "string"}
        }),
        "game_agent_interact" => json!({
            "fog_of_war_safe": {"type": "boolean"},
            "player": {"type": "string"},
            "action": {"type": "string"},
            "dry_run": {"type": "boolean"},
            "applied": {"type": "boolean"},
            "count": {"type": "integer"},
            "agent_actions": {"type": "array", "items": {"type": "object"}},
            "offered_agent_actions": {"type": "array", "items": {"type": "object"}},
            "matched_path": {"type": "array", "items": {"type": "string"}},
            "enabled": {"type": "boolean"},
            "opened_chat": {"type": "boolean"},
            "continued_open_chat": {"type": "boolean"},
            "open": {"type": "boolean"},
            "closed": {"type": "boolean"},
            "concluded": {"type": "boolean"},
            "panel": {"type": ["string", "null"]},
            "rounds": {"type": "integer"},
            "ended_with": {"type": ["string", "null"]},
            "agent_summary": {"type": "object"},
            "prompts": {"type": "array", "items": {"type": "string"}},
            "groups": {"type": "array", "items": {"type": "object"}},
            "transcript": {"type": "array", "items": {"type": "object"}},
            "action_result": {"type": "object"},
            "next_step": {"type": "string"}
        }),
        "game_player_action" => json!({
            "player": {"type": "string"},
            "actions": {"type": "array", "items": {"type": "object"}, "description": "Without path: the menu, each entry with action, enabled and, for folders, children."},
            "path": {"type": "array", "items": {"type": "string"}},
            "note": {"type": "string"},
            "offered": {"type": "boolean"},
            "ran": {"type": "boolean"},
            "dialog_title": {"type": ["string", "null"]},
            "dialog_message": {"type": ["string", "null"]},
            "dialog_confirmed": {"type": "boolean", "description": "Whether every dialog the action showed closed, including an informational follow-up."},
            "followup_dialog": {"type": ["object", "null"], "description": "The dialog that replaced the first once answered ({title, message, closed}); an informational one is acknowledged with its only button, a question is left open."},
            "opened_panels": {"type": "array", "items": {"type": "string"}}
        }),
        "game_scout_fixture" => json!({
            "applied": {"type": "boolean"},
            "dry_run": {"type": "boolean"},
            "tool": {"type": "string"},
            "fixture": {"type": "string"},
            "event_id": {"type": "integer"},
            "event_name": {"type": "string"},
            "target": {"type": "object"},
            "fixture_binding": {"type": "object"},
            "dispatched": {"type": "boolean"},
            "dispatch": {"type": "object"},
            "readback_available": {"type": "boolean"},
            "verified": {"type": "boolean"},
            "scouted_team_reports_before": {},
            "scouted_team_reports_after": {},
            "note": {"type": "string"},
            "next_step": {"type": "string"}
        }),
        "game_scout_team" => json!({
            "applied": {"type": "boolean"},
            "dry_run": {"type": "boolean"},
            "tool": {"type": "string"},
            "batch": {"type": "boolean"},
            "mode": {"type": "string"},
            "players": {"type": "array", "items": {"type": "string"}},
            "club": {"type": "string"},
            "scout": {"type": "string"},
            "path": {"type": "array", "items": {"type": "string"}},
            "planned_count": {"type": "integer"},
            "requested_count": {"type": "integer"},
            "scouted_count": {"type": "integer"},
            "scouting_budget_remaining": {},
            "results": {"type": "array", "items": {"type": "object"}},
            "next_step": {"type": "string"}
        }),

        "game_newgen_flags" => json!({
            "tool": {"type": "string"},
            "screen": {"type": "string"},
            "scope": {"type": "string"},
            "persons": {"type": "integer"},
            "limit": {"type": "integer"},
            "truncated": {"type": "boolean"},
            "rows": {"type": "array", "items": {"type": "object"}},
            "rows_count": {"type": "integer"},
            "classified": {"type": "integer"},
            "note": {"type": "string"}
        }),
        "game_work_permit_read" => {
            json!({"player":{"type":"string","description":"Name as displayed in the open report heading."},"requested_player":{"type":"string"},"name_match":{"type":"string","enum":["exact_title","compatible_abbreviation"]},"fields":{"type":"object"},"not_rendered":{"type":"array","items":{"type":"string"}},"scope":{"type":"string"},"verified":{"type":"boolean"}})
        }
        "game_trial_read" => {
            json!({"player":{"type":"string","description":"Name as displayed in the open report heading."},"requested_player":{"type":"string"},"name_match":{"type":"string","enum":["exact_title","compatible_abbreviation"]},"fields":{"type":"object"},"not_rendered":{"type":"array","items":{"type":"string"}},"scope":{"type":"string"}})
        }
        "game_trial_manage" => {
            json!({"player":{"type":"string"},"action":{"type":"string","enum":["offer","end","withdraw"]},"path":{"type":"array","items":{"type":"string"}},"entry":{"type":"string"},"dialog":{"type":["object","null"],"properties":{"title":{"type":["string","null"]},"message":{"type":["string","null"]},"closed":{"type":"boolean"},"followup":{"type":["object","null"]}}},"applied":{"type":"boolean"},"entry_listed":{"type":["boolean","null"]},"verified":{"type":"boolean"},"next_step":{"type":"string"}})
        }
        "game_expiring_contracts_read" => {
            json!({"league":{"type":["string","null"]},"excluded_club":{"type":"string"},"observed":{"type":"integer"},"unclassified":{"type":"integer"},"players":{"type":"array","items":{"type":"object"}},"from":{"type":"string"},"through":{"type":"string"},"scope":{"type":"string"},"view_switched":{"type":"boolean"},"pages_scanned":{"type":"integer"},"truncated":{"type":"boolean"},"scroll_max":{"type":"number"}})
        }
        "game_shortlists_list" | "game_shortlist_select" => {
            json!({"active":{"type":"string"},"previous":{"type":"string"},"selectable":{"type":"array","items":{"type":"string"}},"changed":{"type":"boolean"},"verified":{"type":"boolean"},"scope":{"type":"string"}})
        }
        "game_shortlists_manage" => {
            json!({"action":{"type":"string"},"name":{"type":"string"},"active":{"type":"string"},"previous":{"type":"string"},"selectable":{"type":"array","items":{"type":"string"}},"changed":{"type":"boolean"},"cleared":{"type":"boolean"},"verified":{"type":"boolean"},"scope":{"type":"string"}})
        }
        "game_opponent_report_read" => {
            json!({"sections":{"type":"object"},"overview":{"type":"object"},"analysis_tab":{"type":"string"},"analysis_status":{"type":"string"},"analysis_texts":{"type":"array","items":{"type":"string"}},"analysis_formation_tables":{"type":"array","items":{"type":"object","properties":{"phase":{"type":"string","enum":["in_possession","out_of_possession"]},"headers":{"type":"array","items":{"type":"string"}},"rows":{"type":"array","items":{"type":"object","properties":{"formation":{"type":"string"},"frequency":{"type":"string"},"starts":{"type":"string"},"opportunities":{"type":"string"}}}}}}},"analysis_radars":{"type":"array","items":{"type":"object","properties":{"metrics":{"type":"array","items":{"type":"object","properties":{"label":{"type":"string"},"value":{"type":"string"}}}}}}},"analysis_position_panels":{"type":"array","items":{"type":"object","properties":{"heading":{"type":"string"},"positions":{"type":"array","items":{"type":"object","properties":{"label":{"type":"string"},"count":{"type":"integer","minimum":0}}}}}}},"analysis_goal_timing_panels":{"type":"array","items":{"type":"object","properties":{"heading":{"type":"string"},"times":{"type":"array","items":{"type":"object","properties":{"range":{"type":"string"},"count":{"type":"integer","minimum":0}}}}}}},"analysis_assist_panels":{"type":"array","items":{"type":"object","properties":{"heading":{"type":"string"},"types":{"type":"array","items":{"type":"object","properties":{"label":{"type":"string"},"count":{"type":"integer"}}}},"summary":{"type":"array","items":{"type":"string"}}}}},"analysis_subtab":{"type":"string"},"analysis_expected_tactic":{"type":"object","properties":{"formation":{"type":"string"},"tactical_note":{"type":"string"},"lineup":{"type":"array","items":{"type":"object","properties":{"slot":{"type":"string"},"displayed_player":{"type":"string"},"displayed_position":{"type":"string"}}}}}},"analysis_expected_tactical_style":{"type":"object","properties":{"style":{"type":"string"},"description":{"type":"string"},"instruction_groups":{"type":"array","items":{"type":"object","properties":{"heading":{"type":"string"},"instructions":{"type":"array","items":{"type":"string"}}}}}}},"not_rendered":{"type":"array","items":{"type":"string"},"description":"Canonical sections not read in this response. Focused tab data may be returned separately."},"set_piece_preferences":{"type":"array","items":{"type":"object","properties":{"label":{"type":"string"},"value":{"type":"string"}}}},"set_piece_insights":{"type":"object","properties":{"attacking":{"type":"array","items":{"type":"string"}},"defensive":{"type":"array","items":{"type":"string"}}}},"scope":{"type":"string"}})
        }
        "game_finances_projection_read" => {
            json!({"annual":{"type":"array","items":{"type":"object"}},"season_projection":{"type":"string"},"projection_status":{"type":"string"},"complete_five_years":{"type":"boolean"},"net_debt":{"type":["string","null"]},"transfer_debt":{"type":["string","null"]},"scope":{"type":"string"},"amount_format":{"type":"string","description":"native_club_reference_projection or native_club_reference_debt: game_raw, the game's own numeric string form from DynamicNumber, never reformatted."}})
        }
        "game_affiliates_manage" | "game_player_follow" | "game_playable_leagues_manage" => {
            json!({"affiliates":{"type":"array","items":{"type":"string"}},"available":{"type":"array","items":{"type":"string"}},"playable":{"type":"array","items":{"type":"string"}},"scheduled":{"type":"array","items":{"type":"string"}},"verified":{"type":"boolean"},"changed":{"type":"boolean"},"following":{"type":"boolean"},"state":{"type":"string"},"club":{"type":"string"},"player":{"type":"string"},"league":{"type":"string"},"scope":{"type":"string"}})
        }
        "game_national_pool_read" => json!({
            "view":{"type":"string"},"scope":{"type":"string"},"panel":{"type":"string"},
            "count":{"type":"integer"},"players":{"type":"array","items":{"type":"object","properties":{"name":{"type":"string"}}}}
        }),
        "game_national_squad_manage"
        | "game_inbox_mark"
        | "game_team_selection_preset"
        | "game_tactic_slot_manage"
        | "game_cup_draw" => json!({
            "verified":{"type":"boolean"},"action":{"type":"string"},"changed":{"type":"boolean"},
            "before":{"type":"object"},"after":{"type":"object"},"player":{"type":"string"},
            "message_id":{"type":"string"},"name":{"type":"string"},"removed":{"type":"string"},
            "adverts":{"type":"array","items":{"type":"string"}},"total":{"type":["integer","null"]},
            "teams":{"type":"array","items":{"type":"string"}},"remaining":{"type":["integer","null"]},
            "scope":{"type":"string"},"slot":{"type":"integer"},"panel":{"type":"string"}
        }),
        "game_staff_adverts_manage" => json!({
            "adverts":{"type":"array","items":{"type":"string"}},"total":{"type":["integer","null"]},
            "verified":{"type":"boolean"},"scope":{"type":"string"},"panel":{"type":"string"},
            "removed":{"type":"string"},"summary":{"type":"object","properties":{
                "created":{"type":"integer"},"total_listings":{"type":"integer"},"owner_verified":{"type":"boolean"}
            }}
        }),
        "game_staff_advert_applicants" => json!({
            "tool":{"type":"string"},"action":{"type":"string"},"dry_run":{"type":"boolean"},
            "applied":{"type":"boolean"},"dispatched":{"type":"boolean"},"verified":{"type":"boolean"},
            "candidate_index":{"type":"integer"},"candidates":{"type":"object"},
            "candidates_before":{"type":"object"},"candidates_after":{"type":"object"},
            "event_id":{"type":"integer"},"event_name":{"type":"string"},
            "target":{"type":"array","items":{"type":"string"}},"dispatch":{"type":"object"},
            "next_step":{"type":"string"},"note":{"type":"string"}
        }),
        "game_staff_read" | "game_staff_search" => json!({
            "panel":{"type":"string"},"staff":{"type":"array","items":{"type":"object"}},
            "scope":{"type":"string"},"observed_name_cells":{"type":"integer"},
            "scroll_offset":{"type":["number","null"]},"scroll_max":{"type":["number","null"]},"note":{"type":"string"}
        }),
        "game_preferences_read" => json!({
            "language":{"type":["string","null"]},
            "formats":{"type":"object"},
            "preferences_left_open":{"type":"boolean"}
        }),
        "game_preferences_set" => json!({
            "applied":{"type":"boolean"},"changed":{"type":"boolean"},"verified":{"type":"boolean"},
            "dry_run":{"type":"boolean"},"planned":{"type":"object"},
            "previous":{"type":"string"},"language":{"type":"string"},
            "updated":{"type":"object"},
            "preferences_left_open":{"type":"boolean"}
        }),
        "game_reserve_teams_list" => json!({
            "fog_of_war_safe": {"type": "boolean"},
            "count": {"type": "integer"},
            "teams": {"type": "array", "items": {"type": "object"}}
        }),
        "game_reserve_team_read" => json!({
            "fog_of_war_safe": {"type": "boolean"},
            "team": {"type": "string"},
            "team_id": {"type": "integer"},
            "section": {"type": "string"},
            "panel": {"type": "string"},
            "team_verified": {"type": "boolean"},
            "text_count": {"type": "integer"},
            "player_count": {"type": ["integer", "null"]},
            "visible_players_count": {"type": "integer"},
            "visible_players": {"type": "array", "items": {"type": "string"}},
            "texts": {"type": "array", "items": {"type": "string"}}
        }),
        "game_youth_candidates_read" => json!({
            "stage": {"type": "string", "description": "preview before the intake day, candidates from it, unknown otherwise."},
            "verdict": {"type": ["string", "null"]},
            "verdict_text": {"type": ["string", "null"]},
            "preview_title": {"type": ["string", "null"]},
            "preview": {"type": "array", "items": {"type": "object"}, "description": "{position, comment, prospects, grade} per position."},
            "candidates": {"type": "array", "items": {"type": "string"}},
            "facilities": {"type": "array", "items": {"type": "object"}},
            "youth_teams": {"type": "array", "items": {"type": "object"}},
            "staff_recommendations": {"type": ["string", "null"]}
        }),
        "game_opposition_report_read" => json!({
            "tab": {"type": "string"},
            "tabs": {"type": "array", "items": {"type": "string"}},
            "next_match": {"type": "object"},
            "manager": {"type": "object"},
            "notable_players": {"type": "array", "items": {"type": "object"}},
            "news": {"type": "array", "items": {"type": "string"}},
            "summary": {"type": ["string", "null"]},
            "radars": {"type": "array", "items": {"type": "object"}},
            "texts": {"type": "array", "items": {"type": "string"}, "description": "For a tab other than the overview."}
        }),
        "game_set_piece_routine" => json!({
            "routines": {"type": "array", "items": {"type": "string"}, "description": "The routines' numbers."},
            "current_routine": {"type": ["string", "null"]},
            "slots": {"type": "array", "items": {"type": "object"}, "description": "{slot, area, category, instruction, secondary} per slot."},
            "changed": {"type": ["object", "null"], "description": "{slot, before, after} when a slot was set."},
            "action": {"type": ["object", "null"], "description": "{action, routines_before, routines_after} when an action ran."},
            "routine_switch": {"type": ["object", "null"], "description": "With routine: {switched, routine_before, current_routine, pointer}; pointer lists the gesture's steps and the element under each."},
            "dragged": {"type": ["object", "null"], "description": "With action drag: {slot, to_slot, instruction_moved_to_target, slots_per_category {before, after}, before, after, pointer}. The moved slot takes an instruction of its new category, so slots_per_category shows the move."},
            "preview": {"type": ["object", "null"], "description": "With preview: {set_piece_type, scenario, players: [{player, number, position, instruction}], taker}; the side shown (left or right) is not read."},
            "note": {"type": ["string", "null"], "description": "Set when no instruction rows were read, as with throw-ins."}
        }),
        "game_set_piece_priorities" => json!({
            "changed": {"type": "boolean"},
            "lists": {"type": "object", "description": "Without action: {category, categories, ranking: [{rank, player, number, status, ratings}], category_order: [{rank, category, fixed}]}."},
            "action": {"type": "string"},
            "player": {"type": "string"},
            "category": {"type": "string"},
            "rank_before": {"type": "integer"},
            "rank_after": {"type": "integer"},
            "onto": {"type": "string", "description": "With drag: the row it was dropped on."},
            "onto_rank": {"type": "integer"},
            "landed_on_target": {"type": "boolean", "description": "With a confirmed drag: whether the dragged row now sits where the target was."},
            "pointer": {"type": "object", "description": "With a confirmed drag: the ui_pointer reply (events sent, world bounds)."},
            "after": {"type": "object", "description": "With a confirmed move: the lists read back."},
            "note": {"type": "string"},
            "popup_closed": {"type": "boolean"},
            "set_piece_type": {"type": ["string", "null"], "description": "The set piece shown when the popup opened. The attacking ranking was seen shared by corners and wide free kicks."},
            "scenario": {"type": ["string", "null"], "description": "Attacking or defending, as shown; each has its own categories."}
        }),
        "game_data_hub_read" => json!({
            "tab": {"type": "string"},
            "tabs": {"type": "array", "items": {"type": "string"}},
            "summary": {"type": ["string", "null"]},
            "radars": {"type": "array", "items": {"type": "object"}},
            "highlights": {"type": "array", "items": {"type": "object"}},
            "texts": {"type": "array", "items": {"type": "string"}, "description": "For a tab other than the key conclusions."}
        }),
        "game_staff_dismiss" => json!({
            "staff": {"type": "string"},
            "mode": {"type": "string"},
            "confirmed": {"type": "boolean"},
            "dialog_closed": {"type": "boolean"}
        }),
        "game_squad_dynamics_read" => json!({
            "unhappy_summary": {},
            "squad_size": {},
            "issues_count": {"type": "integer"},
            "issues": {"type": "array", "items": {"type": "object"}},
            "social_groups": {"type": "array", "items": {"type": "object"}},
            "players": {"type": "array", "items": {"type": "object"}}
        }),
        "game_player_talk" => json!({
            "started": {"type": "boolean"},
            "player": {"type": "string"},
            "subtopic": {},
            "subtopics": {"type": "array", "items": {"type": "string"}},
            "card": {"type": "string"}
        }),
        "game_training_intensity_read" => json!({
            "count": {"type": "integer"},
            "bands": {"type": "array", "items": {"type": "object"}}
        }),
        "game_training_intensity_set" => json!({
            "confirmed": {"type": "boolean"},
            "changed": {"type": "boolean"},
            "index": {"type": "integer"},
            "condition": {"type": "string"},
            "before": {"type": "string"},
            "after": {"type": "string"}
        }),
        "game_mentoring_manage" => json!({
            "created": {"type": "boolean"},
            "deleted": {"type": "boolean"},
            "group": {"type": "string"},
            "asked_assistant": {},
            "has_groups": {"type": "boolean"},
            "actions": {"type": "array", "items": {"type": "string"}},
            "texts": {"type": "array", "items": {"type": "string"}}
        }),
        "game_mentoring_group_set" => json!({
            "group": {"type": "string"},
            "confirmed": {"type": "boolean"},
            "changed": {"type": "boolean"},
            "before": {"type": "array", "items": {"type": "string"}},
            "after": {"type": "array", "items": {"type": "string"}},
            "players": {"type": "array", "items": {"type": "string"}},
            "editor_closed": {"type": "boolean"}
        }),
        "game_individual_training_read" => json!({
            "count": {"type": "integer"},
            "players": {"type": "array", "items": {"type": "object"}}
        }),
        "game_individual_training_set" => json!({
            "confirmed": {"type": "boolean"},
            "changed": {"type": "boolean"},
            "player": {"type": "string"},
            "field": {"type": "string"},
            "before": {"type": "string"},
            "after": {"type": "string"}
        }),
        "game_training_coaches_manage" => json!({
            "action": {"type": "string"},
            "confirmed": {"type": "boolean"},
            "changed": {"type": "boolean"}
        }),
        "game_player_training_manage" => json!({
            "player": {"type": "string"},
            "action": {"type": "string"},
            "confirmed": {"type": "boolean"},
            "changed": {"type": "boolean"}
        }),
        "game_inbox_list" => json!({
            "messages": {"type": "array", "items": {"type": "object"}},
            "unread": {"type": "integer"},
            "returned": {"type": "integer"}
        }),
        "save_list" => json!({
            "total": {"type": "integer"},
            "returned": {"type": "integer"},
            "roots": {"type": "array", "items": {"type": "string"}},
            "saves": {"type": "array", "items": {"type": "object"}}
        }),
        "save_squad_list" => with(json!({
            "total": {"type": "integer"},
            "returned": {"type": "integer"},
            "players": {"type": "array", "items": {"type": "object"}}
        })),
        "save_squad_analyze" => save,
        "save_tactics_read" => with(json!({
            "count": {"type": "integer"},
            "tactics": {"type": "array", "items": {"type": "object"}}
        })),
        "save_next_match" => with(json!({
            "team_slot": {"type": "integer"},
            "next_match": {},
            "following": {},
            "upcoming_count": {"type": "integer"}
        })),
        "save_finances_read" => with(json!({
            "section": {"type": "string"},
            "season": {},
            "columns": {"type": "array"},
            "months": {"type": "array"}
        })),
        "save_transfers_search" => json!({
            "save": {"type": "string"},
            "filters": {"type": "object", "properties": {
                "league": {"type": "string"},
                "contract_expiry_months": {"type": "integer", "minimum": 1, "maximum": 24}
            }},
            "league_database_id": {"type": "integer", "description": "Editor database ID, only when league was supplied."},
            "matched": {"type": "integer"},
            "returned": {"type": "integer"},
            "players": {"type": "array", "items": {"type": "object"}}
        }),
        "save_squad_planner_read" => json!({
            "save": {"type": "string"},
            "build": {"type": "string"},
            "slot_count": {"type": "integer"},
            "non_empty_slots": {"type": "integer"},
            "slots": {"type": "array", "items": {"type": "object"}}
        }),
        "save_training_read" => json!({
            "save": {"type": "string"},
            "teams_count": {"type": "integer"},
            "teams": {"type": "array", "items": {"type": "object"}},
            "mentoring_count": {"type": "integer"},
            "mentoring_groups": {"type": "array", "items": {"type": "object"}}
        }),
        "save_facilities_read" => with(json!({
            "corporate_facilities": {},
            "corporate_facilities_code": {},
            "affiliate_groups_count": {"type": "integer"},
            "affiliate_groups": {"type": "array", "items": {"type": "object"}}
        })),
        "save_staff_list" => with(json!({
            "by_department": {"type": "object"},
            "total": {"type": "integer"},
            "returned": {"type": "integer"},
            "staff": {"type": "array", "items": {"type": "object"}}
        })),
        "save_youth_and_loans_list" => with(json!({
            "youth_and_reserves_total": {"type": "integer"},
            "youth_and_reserves": {"type": "array", "items": {"type": "object"}},
            "loaned_out_total": {"type": "integer"},
            "loaned_out": {"type": "array", "items": {"type": "object"}},
            "loaned_in_total": {"type": "integer"},
            "loaned_in": {"type": "array", "items": {"type": "object"}}
        })),
        "save_staff_search" => json!({
            "save": {"type": "string"},
            "scanned": {"type": "integer"},
            "total_matches": {"type": "integer"},
            "returned": {"type": "integer"},
            "staff": {"type": "array", "items": {"type": "object"}}
        }),
        "save_competition_rankings" => json!({
            "save": {"type": "string"},
            "fog_of_war_safe": {"type": "boolean"},
            "stat": {"type": "string"},
            "total_matching": {"type": "integer"},
            "returned": {"type": "integer"},
            "rankings": {"type": "array", "items": {"type": "object"}}
        }),
        "save_match_depth_read" => with(json!({
            "fog_of_war_safe": {"type": "boolean"},
            "returned": {"type": "integer"},
            "matches": {"type": "array", "items": {"type": "object"}}
        })),
        "game_tactic_effectiveness_read" => json!({
            "fog_of_war_safe": {"type": "boolean"},
            "tactic_slots": {"type": "array", "items": {"type": "object"}},
            "effectiveness": {"type": "object"},
            "slots_count": {"type": "integer"},
            "slots": {"type": "array", "items": {"type": "object"}}
        }),
        "game_transferroom_read" => json!({
            "fog_of_war_safe": {"type": "boolean"},
            "section": {"type": "string"},
            "tab": {"type": "string"},
            "kind": {"type": "string"},
            "opportunities_count": {"type": ["integer", "null"]},
            "activity_count": {"type": ["integer", "null"]},
            "requirements_count": {"type": ["integer", "null"]},
            "responses_count": {"type": ["integer", "null"]},
            "transfers_count": {"type": ["integer", "null"]},
            "loans_count": {"type": ["integer", "null"]},
            "can_create_requirement": {"type": "boolean"},
            "empty_message": {"type": ["string", "null"]},
            "scanned": {"type": "integer"},
            "count": {"type": "integer"},
            "opportunities": {"type": "array", "items": {"type": "object"}},
            "items": {"type": "array", "items": {"type": "object"}}
        }),
        "game_dof_target_manage" => json!({
            "fog_of_war_safe": {"type": "boolean"},
            "action": {"type": "string"},
            "dry_run": {"type": "boolean"},
            "applied": {"type": "boolean"},
            "verified": {"type": "boolean"},
            "dialog_confirmed": {"type": "boolean"},
            "card_closed": {"type": "boolean"},
            "player": {"type": "string"},
            "matched_path": {"type": "array", "items": {"type": "string"}},
            "enabled": {"type": "boolean"},
            "configured": {"type": "object"},
            "card": {"type": "object"},
            "transfer_activity": {"type": "object"},
            "player_dof": {"type": ["object", "null"]},
            "offered_dof_actions": {"type": "array", "items": {"type": "object"}},
            "dof_actions_after": {"type": "array", "items": {"type": "object"}},
            "action_result": {"type": "object"}
        }),
        "game_intermediary_manage" => json!({
            "fog_of_war_safe": {"type": "boolean"},
            "action": {"type": "string"},
            "dry_run": {"type": "boolean"},
            "applied": {"type": "boolean"},
            "verified": {"type": "boolean"},
            "dialog_confirmed": {"type": "boolean"},
            "card_closed": {"type": "boolean"},
            "can_confirm": {"type": "boolean"},
            "player": {"type": "string"},
            "matched_path": {"type": "array", "items": {"type": "string"}},
            "dialog_title": {"type": ["string", "null"]},
            "has_valid_offers": {"type": "boolean"},
            "recruiter_name": {"type": ["string", "null"]},
            "recruiter_role": {"type": ["string", "null"]},
            "dof_message": {"type": ["string", "null"]},
            "no_offers_title": {"type": ["string", "null"]},
            "count": {"type": "integer"},
            "offers": {"type": "array", "items": {"type": "object"}},
            "selected_offer": {"type": "object"},
            "intermediary_action_still_offered": {"type": "boolean"}
        }),
        "game_transferroom_manage" => json!({
            "action": {"type": "string"},
            "dry_run": {"type": "boolean"},
            "applied": {"type": "boolean"},
            "verified": {"type": "boolean"},
            "card_closed": {"type": "boolean"},
            "dialog_confirmed": {"type": "boolean"},
            "kind": {"type": "string"},
            "index": {"type": "integer"},
            "requirements_before": {"type": "integer"},
            "requirements_after": {"type": ["integer", "null"]},
            "kind_count_before": {"type": "integer"},
            "kind_count_after": {"type": "integer"},
            "can_delete": {"type": "boolean"},
            "configured": {"type": "object"},
            "target": {"type": "object"},
            "target_before": {"type": "object"},
            "deleted": {"type": "object"},
            "items": {"type": "array", "items": {"type": "object"}}
        }),
        "game_scout_reports_read" => json!({
            "fog_of_war_safe": {"type": "boolean"},
            "scouting_range": {"type": ["string", "null"]},
            "scouted_count": {"type": ["integer", "null"]},
            "recommended_total": {"type": ["integer", "null"]},
            "scanned": {"type": "integer"},
            "count": {"type": "integer"},
            "players": {"type": "array", "items": {"type": "object"}}
        }),
        "game_loans_read" => json!({
            "fog_of_war_safe": {"type": "boolean"},
            "section": {"type": "string"},
            "header": {"type": ["string", "null"]},
            "count": {"type": "integer"},
            "players": {"type": "array", "items": {"type": "object"}},
            "texts": {"type": "array", "items": {"type": "string"}}
        }),
        "game_feedback_read" => json!({
            "fog_of_war_safe": {"type": "boolean"},
            "section": {"type": "string"},
            "audience": {"type": "string"},
            "grade": {"type": ["integer", "null"]},
            "summary": {"type": ["string", "null"]},
            "breakdown": {"type": "array", "items": {"type": "object"}},
            "highlights": {"type": "array", "items": {"type": "string"}},
            "criticisms": {"type": "array", "items": {"type": "string"}},
            "signings": {"type": "array", "items": {"type": "object"}},
            "categories": {"type": "array", "items": {"type": "object"}},
            "items": {"type": "array", "items": {"type": "string"}}
        }),
        "game_job_interview" => json!({
            "interview": {"type": "boolean"},
            "action": {"type": "string"},
            "inbox_index": {"type": "integer"},
            "listed": {"type": "boolean"},
            "open": {"type": "boolean"},
            "panel": {"type": "string"},
            "prompts": {"type": "array", "items": {"type": "string"}},
            "groups": {"type": "array", "items": {"type": "object"}},
            "closed": {"type": "boolean"},
            "concluded": {"type": "boolean"},
            "rounds": {"type": "integer"},
            "ended_with": {"type": ["string", "null"]},
            "transcript": {"type": "array", "items": {"type": "object"}}
        }),
        "game_tactics_advice_read" => json!({
            "fog_of_war_safe": {"type": "boolean"},
            "section": {"type": "string"},
            "data": {"type": "object"},
            "evaluation": {"type": "object"},
            "starting_xi": {"type": "object"},
            "staff_meeting": {"type": "object"}
        }),
        "game_tactics_advice_apply" => json!({
            "applied": {"type": "boolean"},
            "section": {"type": "string"},
            "action": {"type": "string"},
            "pressed": {"type": "string"},
            "panel": {"type": "string"}
        }),
        "game_match_rules_read" => json!({
            "fog_of_war_safe": {"type": "boolean"},
            "has_rules": {"type": "boolean"},
            "header": {"type": ["string", "null"]},
            "rules_count": {"type": "integer"},
            "rules": {"type": "array", "items": {"type": "string"}}
        }),
        _ => json!({}),
    }
}
