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
            "fm_continue",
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
            "fm_load_career",
            "Load the career the game's main menu offers as the most recent one, without a click. \
             Refuses while a career is already loaded, and refuses while the menu is not ready \
             (game_state phase is not main_menu) instead of claiming a load it did not start. The \
             load runs over tens of seconds: poll game_state until phase is in_game.",
            json!({}),
        ),
        tool(
            "fm_save",
            "Save the career that is open to its own file — the game's \"Guardar\" action without a \
             click or a keyboard shortcut. It refuses at the main menu, where there is no career to \
             save, and reports what the game's save module was asked to do; the write itself happens \
             in the game over a few seconds. Use saves_list afterwards to see the file it wrote.",
            json!({}),
        ),
        tool(
            "fm_status",
            "Report the server build and which backends (live game bridge, save files, SQLite \
             catalog) are configured. Diagnostic only; changes nothing.",
            json!({}),
        ),
        // bridge
        tool(
            "game_launch",
            "Start Football Manager through Steam and wait until the in-game bridge answers. If the \
             bridge already answers, nothing is launched. The game opens on the desktop of this \
             server's environment when Steam is started by the call. Next: poll game_state until \
             phase is main_menu, then fm_load_career.",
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
             continue flow_state and is_processing), main_menu (ready to load; \
             last_save_loadable says whether fm_load_career has a save to load) or not_ready \
             (booting, loading or between scenes — poll again). open_panels lists the game \
             screens open now. Read-only: unlike fm_continue it never advances the game.",
            json!({}),
        ),
        tool(
            "game_bridge_ping",
            "Ping the in-process bridge inside the running game and return its answer. Read-only: \
             the bridge only reports its own state.",
            json!({}),
        ),
        tool(
            "game_ui_dump",
            "Dump the running game's UI as a JSON tree of windows, panels and controls, as the \
             in-process bridge sees it. Read-only.",
            json!({}),
        ),
        tool_requiring(
            "game_reference_fields",
            "List the property names one FM.UI reference type exposes in the running game — the \
             discovery instrument for everything the named tools do not cover yet. Read-only: \
             names only, no values, no channels opened.",
            json!({
                "type": {
                    "type": "string",
                    "description": "The FM.UI reference type's name, for example BoardRequestReference; the FM.UI. prefix is optional."
                }
            }),
            json!(["type"]),
        ),
        tool_requiring(
            "game_events",
            "Observe the events the game dispatches — the instrument that says which action a \
             screen, a button or the game itself sends, and what it carries. \"start\" installs \
             the passive hooks and empties the ring, \"read\" drains what was recorded since, \
             \"stop\" unhooks and returns what was left. Nothing is altered: every hook returns \
             and the game's own call proceeds.",
            json!({
                "action": {
                    "type": "string",
                    "enum": ["start", "read", "stop"],
                    "default": "read",
                    "description": "start installs the hooks and clears the ring; read drains the ring; stop unhooks and returns what was left."
                }
            }),
            json!(["action"]),
        ),
        tool_requiring(
            "game_club_values",
            "Read named property values of the managed club, live: budgets, projections, wage \
             spending, whatever the club reference accepts. The names come from \
             game_reference_fields; at most eight per call, and a name the club does not \
             accept is reported with the reason rather than answered with a made-up null.",
            json!({
                "properties": {
                    "type": "array", "maxItems": 8,
                    "items": {"type": "string", "minLength": 1},
                    "description": "The club property names to read, for example ProjectionTransferBudget."
                }
            }),
            json!(["properties"]),
        ),
        tool(
            "saves_list",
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
            "window_list",
            "List the windows the desktop compositor knows, with their monitor, workspace, \
             position and size. Read-only: the starting point before capturing or clicking.",
            json!({}),
        ),
        tool(
            "screen_capture",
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
        tool(
            "screen_click",
            "Click one point of the game window, given in window-local pixels. Refuses when the \
             window is not visible on its monitor or the point is outside it.",
            json!({
                "window": window_property(),
                "x": {"type": "integer", "minimum": 0, "description": "Pixels from the window's left edge."},
                "y": {"type": "integer", "minimum": 0, "description": "Pixels from the window's top edge."}
            }),
        ),
        tool(
            "screen_key",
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
        ),
        tool(
            "screen_type",
            "Type text into the game window, as a keyboard would.",
            json!({
                "window": window_property(),
                "text": {"type": "string", "description": "The text to type."}
            }),
        ),
        tool(
            "game_inbox",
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
                }
            }),
        ),
        tool(
            "game_inbox_message",
            "Read one inbox message in full: the whole body, the actions the game offers, its \
             attachments and whether it carries a suggestion. Read-only.",
            json!({
                "index": {
                    "type": "integer", "minimum": 0, "default": 0,
                    "description": "The message's index in game_inbox's list, which is the order the game shows."
                }
            }),
        ),
        tool(
            "game_inbox_options",
            "Read the responses a news message offers: the label the game shows, the action id and \
             whether the agent could dispatch it silently. Read-only: it does not dispatch a reply. \
             chain=true is required because walking the native chain is still experimental; the \
             default false fails closed without touching the game.",
            json!({
                "index": {
                    "type": "integer", "minimum": 0, "default": 0,
                    "description": "The message's index in game_inbox's list."
                },
                "chain": {
                    "type": "boolean", "default": false,
                    "description": "Must be true to walk the native response chain, which is still experimental; the default false fails closed without touching the game."
                }
            }),
        ),
        tool(
            "game_inbox_respond",
            "Reply to one news message by dispatching an offered silent response (native event 27). \
             This is the only inbox tool that writes to the game. It refuses options that need a \
             popup, navigation, a match workflow or a confirmation unless accept_confirmation=true, \
             and it re-reads the message afterwards; verified=false means the game does not yet \
             report responded=true, not that nothing was sent. Requires confirm=true.",
            json!({
                "index": {
                    "type": "integer", "minimum": 0, "default": 0,
                    "description": "The message's index in game_inbox's list."
                },
                "option_index": {
                    "type": "integer", "minimum": 0, "default": 0,
                    "description": "The option's index in game_inbox_options' options list."
                },
                "confirm": {
                    "type": "boolean", "default": false,
                    "description": "Must be true; the plugin rejects false before touching the game."
                },
                "accept_confirmation": {
                    "type": "boolean", "default": false,
                    "description": "Allow an option that carries a confirmation dialog; false refuses it."
                }
            }),
        ),
        tool(
            "game_inbox_fields",
            "List every property the game exposes for the first inbox message, with its value. \
             Use it to discover fields the named tools do not cover. Read-only.",
            json!({}),
        ),
        tool(
            "next_match",
            "Report the club's next match and the one after it: date, kick-off, competition id, \
             opponent, venue and stadium, from the save's fixture list. Read-only.",
            json!({
                "save": {
                    "type": "string",
                    "description": "Path to a save; omit to use the newest save on this machine."
                },
                "club": {
                    "type": "string",
                    "description": "Club name or club uid; omit for the club the save says you manage."
                }
            }),
        ),
        // squad
        tool(
            "squad_list",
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
            "squad_analyze",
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
        // tactics
        tool(
            "tactics_get",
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
        tool_requiring(
            "tactics_set",
            "Change one of the managed club's tactic slots. Fields that are omitted keep their \
             current value.",
            json!({
                "tactic_slot": {
                    "type": "integer", "minimum": 1, "maximum": 3, "default": 1,
                    "description": "Which of the three tactic slots to change, 1 to 3."
                },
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
            json!(["formation"]),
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
            "quick_pick",
            "Send the game's own quick-pick event (EventFmxQuickPick, id 43) with the tactic the \
             tactics screen has bound — the same event and reference the screen's \"Escolha \
             Rápida\" sends — and let the game choose the eleven and the bench. The reply reports \
             dispatch. Call lineup_read separately to inspect the pitch. Requires the team \
             selection screen (game_open_panel FullScreenTeamSelection) to bind the team tactic.",
            json!({}),
        ),
        tool(
            "lineup_read",
            "Read the lineup of the tactic bound to the tactics screen. The pitch result reads \
             the screen's position records and gives each slot's name, player identity and empty \
             state when known. Its filled count covers the pitch records only. The top-level \
             slots and counts come from the tactic's property channels and may cover a different \
             set of slots. A null count means the read could not determine it. This call is \
             read-only and requires a bound tactic.",
            json!({}),
        ),
        tool_requiring(
            "lineup_set",
            "Put a player into one team selection slot — the pick a slot's dropdown sends, built \
             from its parts. The player is a person identity (lineup_read reports one per filled \
             slot); the slot is its TeamSelectionIndex from lineup_read's pitch numbers, 0 being \
             the goalkeeper. A player already on the pitch moves to the slot. The reply is the \
             dispatch; call lineup_read to see the slot. Requires the team selection screen \
             (game_open_panel FullScreenTeamSelection) to bind the team tactic.",
            json!({
                "player": {
                    "type": "string",
                    "description": "A person identity as lineup_read reports it, for example 825307168:28,1198877028:6526219,1685218662:16779581."
                },
                "slot": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "The slot's TeamSelectionIndex (lineup_read pitch.slots[].numbers.TeamSelectionIndex)."
                }
            }),
            json!(["player", "slot"]),
        ),
        tool(
            "game_people",
            "List the persons the open game screens have bound, read from the game's bindings \
             without a click: one row per person, with the identity lineup_set takes, \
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
            "transfers_search",
            "Search for players the club could sign, filtered by name, position, age, fee and \
             current ability. Every filter is optional and combines with the others.",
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
                "limit": {
                    "type": "integer", "minimum": 1, "maximum": 100, "default": 20,
                    "description": "Maximum number of players to return."
                }
            }),
        ),
        tool_requiring(
            "transfer_offer_make",
            "Make a transfer offer for a player, with the fee, wage and contract terms.",
            json!({
                "player_uid": {
                    "type": "integer", "minimum": 1,
                    "description": "The UID of the player to bid for, as returned by transfers_search or squad_list."
                },
                "fee": {
                    "type": "integer", "minimum": 0,
                    "description": "Transfer fee in whole currency units; 0 makes a free-transfer offer."
                },
                "wage": {
                    "type": "integer", "minimum": 0,
                    "description": "Weekly wage offered, in whole currency units."
                },
                "contract_years": {
                    "type": "integer", "minimum": 1, "maximum": 5,
                    "description": "Length of the contract offered, in years."
                },
                "squad_status": {
                    "type": "string",
                    "enum": ["key_player", "first_team", "rotation", "backup", "youngster"],
                    "description": "The role promised to the player in the squad."
                },
                "sell_on_percentage": {
                    "type": "integer", "minimum": 0, "maximum": 50,
                    "description": "Percentage of a future sale to give the selling club, from 0 to 50."
                }
            }),
            json!(["player_uid", "fee"]),
        ),
        tool_requiring(
            "transfer_offer_respond",
            "Accept, reject or counter a transfer offer the club has received for one of its \
             players.",
            json!({
                "offer_id": {
                    "type": "string", "minLength": 1,
                    "description": "Identifier of the offer, as reported by inbox_list."
                },
                "response": {
                    "type": "string",
                    "enum": ["accept", "reject", "counter"],
                    "description": "What to do with the offer."
                },
                "counter_fee": {
                    "type": "integer", "minimum": 0,
                    "description": "Fee to ask for when response is counter, in whole currency units; ignored otherwise."
                }
            }),
            json!(["offer_id", "response"]),
        ),
        // contracts
        tool_requiring(
            "contract_renew",
            "Offer a new contract to a player already at the club, with wage, length, squad role \
             and release clause.",
            json!({
                "player_uid": {
                    "type": "integer", "minimum": 1,
                    "description": "The UID of the player to renew, as returned by squad_list."
                },
                "wage": {
                    "type": "integer", "minimum": 0,
                    "description": "Weekly wage offered, in whole currency units."
                },
                "contract_years": {
                    "type": "integer", "minimum": 1, "maximum": 5,
                    "description": "Length of the new contract, in years."
                },
                "squad_status": {
                    "type": "string",
                    "enum": ["key_player", "first_team", "rotation", "backup", "youngster"],
                    "description": "The role promised to the player in the squad."
                },
                "release_clause": {
                    "type": "integer", "minimum": 0,
                    "description": "Release clause in whole currency units; 0 means no clause."
                }
            }),
            json!(["player_uid"]),
        ),
        // inbox
        tool(
            "inbox_list",
            "List inbox messages newest first, with the message identifiers inbox_reply takes.",
            json!({
                "unread_only": {
                    "type": "boolean", "default": true,
                    "description": "Return only unread messages."
                },
                "category": {
                    "type": "string", "default": "all",
                    "enum": ["all", "transfer", "contract", "board", "match", "news"],
                    "description": "Only return messages in this category, or every category."
                },
                "limit": {
                    "type": "integer", "minimum": 1, "maximum": 100, "default": 20,
                    "description": "Maximum number of messages to return."
                }
            }),
        ),
        tool_requiring(
            "inbox_reply",
            "Answer an inbox message with text or by choosing one of the responses it offers.",
            json!({
                "message_id": {
                    "type": "string", "minLength": 1,
                    "description": "Identifier of the message, as returned by inbox_list."
                },
                "action": {
                    "type": "string", "default": "reply",
                    "enum": ["reply", "accept", "decline", "dismiss"],
                    "description": "Reply with text, accept the offer, decline it, or dismiss the message."
                },
                "body": {
                    "type": "string",
                    "description": "The reply text; required when action is reply, ignored for the other actions."
                }
            }),
            json!(["message_id"]),
        ),
        // match
        tool(
            "match_play",
            "Play the managed club's next match, either instantly or in a chosen highlight mode.",
            json!({
                "mode": {
                    "type": "string", "default": "instant",
                    "enum": ["instant", "key_highlights", "extended_highlights", "comprehensive"],
                    "description": "How much of the match to watch: the result only, key highlights, extended highlights, or the full ninety minutes."
                },
                "approach": {
                    "type": "string", "default": "keep_current",
                    "enum": ["keep_current", "attacking", "balanced", "defensive"],
                    "description": "Touchline instructions for this match, or keep the tactic's own approach."
                }
            }),
        ),
        // club
        tool(
            "board_requests",
            "Read the board requests the managed club currently carries, through the live club \
             chain: each request's name, dates, status and outcome as the game reports them. \
             Read-only: it opens property channels and never sends an event. Asking the board \
             for a change is a write and is not wired yet.",
            json!({}),
        ),
        tool(
            "finances_get",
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
    ]
}
