//! Unified write guard for every non-read-only tool (#52).
//!
//! Every tool with `read_only: false` advertises `apply` (boolean, default `false`) and never
//! exposes the old inconsistent `confirm` / `submit` flags:
//! - Calling a write tool without `apply: true` previews the action (except when a
//!   dual read/write tool is invoked strictly in its read-only mode). A native preview can
//!   stage uncommitted changes in an open game panel.
//! - Calling a `Backend::GameBridge` write tool with `apply: true` checks `game_state.is_live_match`
//!   first and **fails closed** during a live match or whenever live-match state cannot be read
//!   (match-day, lifecycle and low-level UI tools are exempt).
//! - Batch write tools (`game_squad_register`, `game_squad_numbers_set`, `game_career_manage`,
//!   `game_advice_apply`, `game_shortlist_manage`) also accept `expect` so `apply: true` refuses
//!   if the planned item count changed since the dry run.

use serde_json::{Map, Value, json};

use crate::game::bridge;
use crate::reply::{Backend, Code, ToolError};
use crate::tools::Tool;

/// Result of running the write guard on a tool call.
#[derive(Debug, PartialEq)]
pub enum GuardDecision {
    /// Proceed to the tool handler with the prepared arguments.
    Run(Value),
    /// Short-circuit without touching the backend and return this dry-run preview.
    DryRun(Value),
}

/// Batch write tools that accept `expect` for count-agreement verification.
pub const BATCH_COUNT_TOOLS: &[&str] = &[
    "game_squad_register",
    "game_squad_numbers_set",
    "game_career_manage",
    "game_advice_apply",
    "game_shortlist_manage",
    "game_scout_team",
];

/// Stamp the unified write-guard properties onto a tool's input schema.
///
/// Read-only tools are untouched. Every `!tool.read_only` tool has legacy `confirm` / `submit`
/// properties removed and `apply` (boolean, default `false`) added; batch write tools also get
/// `expect` (non-negative integer).
pub fn stamp_schema(tool: &Tool, schema: &mut Value) {
    if tool.read_only {
        return;
    }
    let Some(obj) = schema.as_object_mut() else {
        return;
    };
    let props = obj
        .entry("properties")
        .or_insert_with(|| Value::Object(Map::new()));
    if let Some(props_map) = props.as_object_mut() {
        props_map.remove("confirm");
        props_map.remove("submit");
        props_map.insert(
            "apply".into(),
            json!({
                "type": "boolean",
                "default": false,
                "description": "Set true to apply the change. The default, false, previews the action."
            }),
        );
        if BATCH_COUNT_TOOLS.contains(&tool.name) {
            props_map.insert(
                "expect".into(),
                json!({
                    "type": "integer",
                    "minimum": 0,
                    "description": "Optional count-agreement guard: pass planned_count from the dry run so apply: true refuses if the game's count changed."
                }),
            );
        }
    }
    if let Some(required) = obj.get_mut("required").and_then(Value::as_array_mut) {
        required.retain(|v| v.as_str() != Some("confirm") && v.as_str() != Some("submit"));
    }
}

fn has_non_null(arguments: &Value, key: &str) -> bool {
    arguments.get(key).is_some_and(|v| !v.is_null())
}

fn has_any_non_null(arguments: &Value, keys: &[&str]) -> bool {
    keys.iter().any(|k| has_non_null(arguments, k))
}

fn bool_true(arguments: &Value, key: &str) -> bool {
    arguments.get(key).and_then(Value::as_bool) == Some(true)
}

fn str_arg<'a>(arguments: &'a Value, key: &str) -> Option<&'a str> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// A read may only inspect a card that is already open. An inbox index could open
/// a message, and a rejection would send a response even without a card.
pub(crate) fn interview_listing(arguments: &Value) -> Result<bool, ToolError> {
    if !bool_true(arguments, "list_only") {
        return Ok(false);
    }
    if arguments.get("index").is_some()
        || arguments.get("choices").is_some()
        || arguments.get("action").is_some_and(|action| {
            !action
                .as_str()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("attend"))
        })
    {
        return Err(ToolError::invalid(
            "game_job_interview: list_only cannot open or answer an invitation",
            "Use list_only on an already open card, without index, choices or a rejection.",
        ));
    }
    Ok(true)
}

/// Whether this invocation of a dual read/write tool only reads and performs no mutation.
pub fn is_read_only_call(name: &str, arguments: &Value) -> bool {
    match name {
        "game_set_pieces_manage" => !has_any_non_null(
            arguments,
            &["set_piece_type", "scenario", "delivery", "aim_for"],
        ),
        "game_penalties_manage" | "game_set_piece_takers_manage" | "game_set_piece_priorities" => {
            !has_non_null(arguments, "action")
        }
        "game_set_piece_routine" => {
            matches!(str_arg(arguments, "action"), None | Some("read"))
                && !has_any_non_null(arguments, &["slot", "instruction", "routine"])
        }
        "game_match_sub" => !has_any_non_null(arguments, &["out", "in"]),
        "game_match_tactics" => !has_any_non_null(arguments, &["mentality", "tactic_slot"]),
        "game_team_talk" => {
            !has_non_null(arguments, "statement") && !bool_true(arguments, "hand_over")
        }
        "game_press_conference" => {
            !has_non_null(arguments, "choices")
                && !bool_true(arguments, "auto")
                && !bool_true(arguments, "leave")
        }
        "game_job_interview" => interview_listing(arguments).unwrap_or(false),
        "game_meeting" | "game_quick_pick" => bool_true(arguments, "list_only"),
        "game_transfer_status" => !has_any_non_null(
            arguments,
            &["transfer_status", "loan_status", "asking_price"],
        ),
        "game_trade_offer" => matches!(str_arg(arguments, "action"), None | Some("read")),
        "game_contract_negotiate" => {
            matches!(str_arg(arguments, "action"), None | Some("read"))
                && !has_any_non_null(
                    arguments,
                    &[
                        "wage",
                        "set_terms",
                        "promises",
                        "bonuses",
                        "clauses",
                        "remove_terms",
                    ],
                )
        }
        "game_staff_hire" => matches!(str_arg(arguments, "action"), None | Some("read")),
        "game_staff_advert_applicants" => {
            matches!(str_arg(arguments, "action"), None | Some("review"))
        }
        "game_board_request_make" => !has_non_null(arguments, "request"),
        "game_player_talk" => {
            !has_any_non_null(arguments, &["topic", "subtopic", "choices"])
                && !bool_true(arguments, "auto")
        }
        "game_agent_interact" => matches!(str_arg(arguments, "action"), None | Some("list")),
        "game_dof_target_manage" => matches!(str_arg(arguments, "action"), None | Some("read")),
        "game_trial_manage" => !bool_true(arguments, "apply"),
        "game_mls_draft" => matches!(str_arg(arguments, "action"), None | Some("read")),
        "game_player_action" => !has_non_null(arguments, "path"),
        "game_captains_manage" => {
            !has_any_non_null(arguments, &["captain", "vice_captain"])
                && !bool_true(arguments, "quick_pick_standins")
        }
        "game_career_manage" => !has_non_null(arguments, "action"),
        "game_friendly_arrange" => !has_any_non_null(arguments, &["opponent", "date", "venue"]),
        "game_training_schedule_set" => {
            !has_non_null(arguments, "session") && !bool_true(arguments, "take_control")
        }
        "game_training_schedule_manage"
        | "game_training_coaches_manage"
        | "game_player_training_manage"
        | "game_medical_manage"
        | "game_club_vision_negotiate" => {
            matches!(str_arg(arguments, "action"), None | Some("read"))
        }
        "game_internationals_manage" => !has_non_null(arguments, "instruction"),
        "game_discipline_manage" => !has_any_non_null(arguments, &["action", "sanction", "value"]),
        "game_mentoring_manage" => {
            !has_non_null(arguments, "delete_group")
                && !bool_true(arguments, "create_empty_group")
                && !bool_true(arguments, "ask_assistant")
        }
        "game_open_panel" => !has_non_null(arguments, "panel"),
        "game_event_log" => matches!(str_arg(arguments, "action"), None | Some("read")),
        "game_match_shout" => !has_non_null(arguments, "shout"),
        _ => false,
    }
}

/// Which legacy flag (if any) a handler internally reads when invoked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NativeFlag {
    /// Handler reads `confirm` and safely previews without mutating when `confirm == false`.
    ConfirmDryRun,
    /// Handler reads `confirm`, but `confirm == false` still touches screen controls or fails,
    /// so `apply: false` is dry-run in the guard and only `apply: true` forwards `confirm: true`.
    ConfirmApplyOnly,
    /// Handler reads `submit` and safely previews/undoes when `submit == false`.
    SubmitDryRun,
    /// Handler reads `apply` directly and safely previews without mutating when `apply == false`.
    ApplyDryRun,
    /// No native dry-run; `write_guard` previews when `apply == false`.
    GuardOnly,
}

fn native_flag(name: &str, arguments: &Value) -> NativeFlag {
    match name {
        "game_penalties_manage" | "game_set_piece_takers_manage" => {
            if str_arg(arguments, "action").is_some_and(|a| a.eq_ignore_ascii_case("add")) {
                NativeFlag::ConfirmDryRun
            } else {
                NativeFlag::GuardOnly
            }
        }
        "game_scouting_focus_manage" => {
            if str_arg(arguments, "action").is_some_and(|a| {
                a.eq_ignore_ascii_case("assign_scout")
                    || a.eq_ignore_ascii_case("unassign_scout")
                    || a.eq_ignore_ascii_case("delete")
            }) {
                NativeFlag::ConfirmDryRun
            } else {
                NativeFlag::GuardOnly
            }
        }
        "game_trial_manage" => NativeFlag::ApplyDryRun,
        "game_mls_salary_cap_adjust"
        | "game_mls_contract_budget"
        | "game_mls_draft"
        | "game_mls_waiver_claim" => NativeFlag::ApplyDryRun,
        "game_agent_offers_manage" => NativeFlag::ConfirmDryRun,
        "game_staff_advert_applicants"
        | "game_dof_target_manage"
        | "game_scout_team"
        | "game_scout_fixture"
        | "game_player_search_filter" => NativeFlag::ApplyDryRun,
        "game_intermediary_manage" => NativeFlag::ApplyDryRun,
        "game_transferroom_manage" => NativeFlag::ApplyDryRun,
        "game_agent_interact" => NativeFlag::ApplyDryRun,
        "game_match_sub"
        | "game_match_tactics"
        | "game_scouting_manage"
        | "game_transfer_offer_withdraw"
        | "game_player_release"
        | "game_loan_recall"
        | "game_clause_activate"
        | "game_set_pieces_setup"
        | "game_squad_register"
        | "game_squad_numbers_set"
        | "game_budget_adjust"
        | "game_staff_dismiss"
        | "game_staff_responsibility_assign"
        | "game_player_action"
        | "game_set_piece_priorities"
        | "game_squad_move_player"
        | "game_job_apply"
        | "game_career_manage"
        | "game_mentoring_group_set"
        | "game_friendly_cancel"
        | "game_internationals_manage"
        | "game_discipline_manage"
        | "game_training_schedule_manage"
        | "game_training_coaches_manage"
        | "game_player_training_manage"
        | "game_medical_manage"
        | "game_club_vision_negotiate"
        | "game_season_expectations_set"
        | "game_squad_bonuses_set"
        | "game_new_career_advanced" => NativeFlag::ConfirmDryRun,
        "game_holiday_go" | "game_friendly_arrange" | "game_inbox_respond" => {
            NativeFlag::ConfirmApplyOnly
        }
        "game_transfer_offer" | "game_player_offer_to_clubs" => NativeFlag::SubmitDryRun,
        "game_trade_offer" => {
            if str_arg(arguments, "action").is_some_and(|a| a.eq_ignore_ascii_case("counter")) {
                NativeFlag::SubmitDryRun
            } else if str_arg(arguments, "action").is_some_and(|a| {
                a.eq_ignore_ascii_case("accept") || a.eq_ignore_ascii_case("reject")
            }) {
                NativeFlag::ApplyDryRun
            } else {
                NativeFlag::GuardOnly
            }
        }
        "game_shortlist_manage" => {
            if has_non_null(arguments, "players") {
                NativeFlag::ApplyDryRun
            } else {
                NativeFlag::GuardOnly
            }
        }
        "game_advice_apply"
        | "save_newgen_facepack_import"
        | "save_newgen_assign"
        | "save_newgen_assign_all"
        | "save_newgen_sync"
        | "save_newgen_restore"
        | "save_newgen_roster" => NativeFlag::ApplyDryRun,
        _ => NativeFlag::GuardOnly,
    }
}

/// Whether a `Backend::GameBridge` write tool is allowed during a live match (or before a career is
/// loaded, when `is_live_match` is null).
pub fn is_live_match_exempt(name: &str) -> bool {
    matches!(
        name,
        // Match-day tools
        "game_match_play"
            | "game_match_sub"
            | "game_match_tactics"
            | "game_match_shout"
            | "game_team_talk"
            | "game_press_conference"
            | "game_continue"
            | "game_advance"
            // Lifecycle / pre-career tools
            | "game_launch"
            | "game_load_career"
            | "game_load_save"
            | "game_manager_profile_create"
            | "game_new_career"
            | "game_new_career_advanced"
            | "game_new_career_club"
            | "game_new_career_begin"
            // Low-level diagnostic & UI primitives
            | "game_event_log"
            | "game_open_panel"
            | "game_ui_press"
            | "game_ui_hover"
            | "game_ui_pointer"
            | "game_ui_set_value"
    )
}

/// Fail-closed validation of `game_state` before executing a non-match-day `GameBridge` write.
pub fn validate_live_match_state(
    tool_name: &str,
    state: Result<Value, ToolError>,
) -> Result<(), ToolError> {
    let state = match state {
        Ok(state) => state,
        // When the bridge itself is not running, preserve the honest BackendUnavailable error.
        Err(err) if err.code == Code::BackendUnavailable => return Err(err),
        Err(err) => {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!(
                    "refusing {tool_name}: cannot verify live-match state ({})",
                    err.message
                ),
                "Call game_state to verify a career is loaded and no live match is running, then retry.",
            )
            .with_details(json!({ "cause": err.message })));
        }
    };
    match state.get("is_live_match").and_then(Value::as_bool) {
        Some(false) => Ok(()),
        Some(true) => Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("refusing {tool_name} while a live match is in progress"),
            "Wait until the match ends, or use the match-day tools (game_match_sub, game_match_tactics, game_match_shout, game_team_talk).",
        )
        .with_details(json!({
            "is_live_match": true,
            "phase": state.get("phase").cloned().unwrap_or(Value::Null),
            "flow_state": state.get("flow_state").cloned().unwrap_or(Value::Null),
        }))),
        None => Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "refusing {tool_name}: live-match state (is_live_match) is unknown (phase: {})",
                state
                    .get("phase")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
            ),
            "Ensure a career is loaded (phase in_game) and the current FmAgent.dll plugin is installed (fm-mcp setup), then check game_state.",
        )
        .with_details(json!({
            "is_live_match": state.get("is_live_match").cloned().unwrap_or(Value::Null),
            "phase": state.get("phase").cloned().unwrap_or(Value::Null),
        }))),
    }
}

/// Enforce the `expect` count-agreement guard on batch write tools.
///
/// When `expect` is omitted, this succeeds. When `expect` is passed and disagrees with `actual`,
/// it refuses with `Code::PreconditionFailed` so a stale plan never acts on a changed squad/list.
pub fn check_expect(arguments: &Value, actual: usize, what: &str) -> Result<(), ToolError> {
    let Some(expected) = arguments.get("expect").and_then(Value::as_u64) else {
        return Ok(());
    };
    if expected as usize != actual {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("count mismatch for {what}: expected {expected}, game now shows {actual}"),
            "Re-run with apply: false to read the current state and planned_count, then retry with the updated expect.",
        )
        .with_details(json!({
            "what": what,
            "expected": expected,
            "actual": actual,
        })));
    }
    Ok(())
}

/// Enforce the unified dry-run and live-match guards and translate `apply` for the handler.
pub fn enforce_and_prepare(tool: &Tool, arguments: &Value) -> Result<GuardDecision, ToolError> {
    if tool.name == "game_job_interview" {
        interview_listing(arguments)?;
    }
    if tool.read_only || is_read_only_call(tool.name, arguments) {
        return Ok(GuardDecision::Run(arguments.clone()));
    }

    let apply = arguments
        .get("apply")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let flag_mode = native_flag(tool.name, arguments);

    if !apply {
        match flag_mode {
            NativeFlag::ConfirmDryRun => {
                let mut prepared = arguments.clone();
                if let Some(map) = prepared.as_object_mut() {
                    map.insert("confirm".into(), json!(false));
                }
                return Ok(GuardDecision::Run(prepared));
            }
            NativeFlag::SubmitDryRun => {
                let mut prepared = arguments.clone();
                if let Some(map) = prepared.as_object_mut() {
                    map.insert("submit".into(), json!(false));
                }
                return Ok(GuardDecision::Run(prepared));
            }
            NativeFlag::ApplyDryRun => {
                return Ok(GuardDecision::Run(arguments.clone()));
            }
            NativeFlag::ConfirmApplyOnly | NativeFlag::GuardOnly => {
                let mut planned = arguments.as_object().cloned().unwrap_or_default();
                planned.remove("apply");
                return Ok(GuardDecision::DryRun(json!({
                    "applied": false,
                    "dry_run": true,
                    "tool": tool.name,
                    "planned": planned,
                    "next_step": format!(
                        "Dry run: nothing was changed. Review the planned action and call {} again with apply: true to execute it.",
                        tool.name
                    ),
                })));
            }
        }
    }

    // apply == true: enforce fail-closed live-match write guard on non-exempt GameBridge writes.
    if tool.backend == Backend::GameBridge && !is_live_match_exempt(tool.name) {
        validate_live_match_state(tool.name, bridge::game_state())?;
    }

    let mut prepared = arguments.clone();
    if let Some(map) = prepared.as_object_mut() {
        match flag_mode {
            NativeFlag::ConfirmDryRun | NativeFlag::ConfirmApplyOnly => {
                map.insert("confirm".into(), json!(true));
            }
            NativeFlag::SubmitDryRun => {
                map.insert("submit".into(), json!(true));
            }
            NativeFlag::ApplyDryRun | NativeFlag::GuardOnly => {}
        }
    }
    Ok(GuardDecision::Run(prepared))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::find;

    #[test]
    fn live_match_guard_fails_closed_when_state_is_unknown_or_live() {
        // Explicit false -> allowed
        assert!(
            validate_live_match_state(
                "game_tactics_set",
                Ok(json!({"phase": "in_game", "is_live_match": false}))
            )
            .is_ok()
        );

        // Live match -> refused
        let live = validate_live_match_state(
            "game_tactics_set",
            Ok(json!({"phase": "in_match", "is_live_match": true})),
        )
        .unwrap_err();
        assert_eq!(live.code, Code::PreconditionFailed);
        assert!(live.message.contains("live match"), "{}", live.message);

        // Missing is_live_match (older plugin) -> refused (fail closed)
        let missing =
            validate_live_match_state("game_tactics_set", Ok(json!({"phase": "in_game"})))
                .unwrap_err();
        assert_eq!(missing.code, Code::PreconditionFailed);
        assert!(missing.message.contains("unknown"), "{}", missing.message);

        // Null is_live_match (main_menu / not_ready) -> refused (fail closed)
        let null_val = validate_live_match_state(
            "game_tactics_set",
            Ok(json!({"phase": "main_menu", "is_live_match": null})),
        )
        .unwrap_err();
        assert_eq!(null_val.code, Code::PreconditionFailed);

        // Bridge error -> refused (fail closed)
        let bridge_err = validate_live_match_state(
            "game_tactics_set",
            Err(ToolError::new(
                Code::BackendError,
                Backend::GameBridge,
                "failed to read state",
                "retry",
            )),
        )
        .unwrap_err();
        assert_eq!(bridge_err.code, Code::PreconditionFailed);

        // Bridge unavailable -> preserved as BackendUnavailable
        let unavail = validate_live_match_state(
            "game_tactics_set",
            Err(ToolError::new(
                Code::BackendUnavailable,
                Backend::GameBridge,
                "connection refused",
                "game_launch",
            )),
        )
        .unwrap_err();
        assert_eq!(unavail.code, Code::BackendUnavailable);
    }

    #[test]
    fn check_expect_refuses_count_mismatch_and_allows_match_or_omission() {
        assert!(check_expect(&json!({}), 3, "players").is_ok());
        assert!(check_expect(&json!({"expect": 3}), 3, "players").is_ok());

        let err = check_expect(&json!({"expect": 3}), 2, "players").unwrap_err();
        assert_eq!(err.code, Code::PreconditionFailed);
        assert!(err.message.contains("expected 3"), "{}", err.message);
        assert!(err.message.contains("2"), "{}", err.message);
        let details = err.details.unwrap();
        assert_eq!(details["expected"], json!(3));
        assert_eq!(details["actual"], json!(2));
    }

    #[test]
    fn dry_run_default_short_circuits_guard_only_writes_without_touching_backend() {
        let tool = find("game_tactics_set").unwrap();
        let decision = enforce_and_prepare(tool, &json!({"mentality": "Attacking"})).unwrap();
        match decision {
            GuardDecision::DryRun(reply) => {
                assert_eq!(reply["applied"], json!(false));
                assert_eq!(reply["dry_run"], json!(true));
                assert_eq!(reply["tool"], json!("game_tactics_set"));
                assert_eq!(reply["planned"], json!({"mentality": "Attacking"}));
            }
            GuardDecision::Run(_) => panic!("expected DryRun without apply: true"),
        }
    }

    #[test]
    fn dual_tools_allow_read_only_calls_without_apply() {
        let transfer_status = find("game_transfer_status").unwrap();
        let read = enforce_and_prepare(transfer_status, &json!({"name": "Bah"})).unwrap();
        assert!(matches!(read, GuardDecision::Run(_)));

        let write = enforce_and_prepare(
            transfer_status,
            &json!({"name": "Bah", "asking_price": 10_000_000}),
        )
        .unwrap();
        assert!(matches!(write, GuardDecision::DryRun(_)));

        // game_set_piece_routine: reading / previewing with side is read-only; slot writes and
        // create/duplicate/remove dry-run unless apply: true (#52, #85).
        let routine = find("game_set_piece_routine").unwrap();
        assert!(matches!(
            enforce_and_prepare(routine, &json!({"preview": true, "side": "right"})).unwrap(),
            GuardDecision::Run(_)
        ));
        assert!(matches!(
            enforce_and_prepare(routine, &json!({"slot": "A1", "instruction": "Near Post"}))
                .unwrap(),
            GuardDecision::DryRun(_)
        ));
        assert!(matches!(
            enforce_and_prepare(routine, &json!({"action": "duplicate"})).unwrap(),
            GuardDecision::DryRun(_)
        ));

        // game_set_piece_priorities: coach_assign runs native dry-run (confirm: false) by default.
        let priorities = find("game_set_piece_priorities").unwrap();
        assert_eq!(
            enforce_and_prepare(priorities, &json!({"action": "coach_assign"})).unwrap(),
            GuardDecision::Run(json!({"action": "coach_assign", "confirm": false}))
        );

        // Newly wired missing-capability tools: native dry-run & read-only modes.
        let focus = find("game_scouting_focus_manage").unwrap();
        assert_eq!(
            enforce_and_prepare(focus, &json!({"action": "delete", "name": "Strikers"})).unwrap(),
            GuardDecision::Run(json!({"action": "delete", "name": "Strikers", "confirm": false}))
        );
        let fc = find("game_friendly_cancel").unwrap();
        assert_eq!(
            enforce_and_prepare(fc, &json!({"opponent": "Porto"})).unwrap(),
            GuardDecision::Run(json!({"opponent": "Porto", "confirm": false}))
        );
        let intl = find("game_internationals_manage").unwrap();
        assert!(matches!(
            enforce_and_prepare(intl, &json!({"player": "Bah"})).unwrap(),
            GuardDecision::Run(_)
        ));
        assert_eq!(
            enforce_and_prepare(intl, &json!({"player": "Bah", "instruction": "45 minutes"}))
                .unwrap(),
            GuardDecision::Run(
                json!({"player": "Bah", "instruction": "45 minutes", "confirm": false})
            )
        );
        let disc = find("game_discipline_manage").unwrap();
        assert!(matches!(
            enforce_and_prepare(disc, &json!({"mode": "code_of_conduct"})).unwrap(),
            GuardDecision::Run(_)
        ));
        assert_eq!(
            enforce_and_prepare(
                disc,
                &json!({"mode": "code_of_conduct", "action": "increment"})
            )
            .unwrap(),
            GuardDecision::Run(
                json!({"mode": "code_of_conduct", "action": "increment", "confirm": false})
            )
        );
        let sched = find("game_training_schedule_manage").unwrap();
        assert!(matches!(
            enforce_and_prepare(sched, &json!({"action": "read"})).unwrap(),
            GuardDecision::Run(_)
        ));
        assert_eq!(
            enforce_and_prepare(sched, &json!({"action": "reset_week"})).unwrap(),
            GuardDecision::Run(json!({"action": "reset_week", "confirm": false}))
        );
        let adv = find("game_new_career_advanced").unwrap();
        assert_eq!(
            enforce_and_prepare(adv, &json!({"nations": ["Portugal"]})).unwrap(),
            GuardDecision::Run(json!({"nations": ["Portugal"], "confirm": false}))
        );
        assert!(is_live_match_exempt("game_new_career_advanced"));

        for (name, read_args, write_args) in [
            (
                "game_training_coaches_manage",
                json!({"action": "read"}),
                json!({"action": "assistant_assign"}),
            ),
            (
                "game_player_training_manage",
                json!({"player": "Bah"}),
                json!({"player": "Bah", "action": "rest"}),
            ),
            (
                "game_medical_manage",
                json!({"player": "Bah"}),
                json!({"player": "Bah", "action": "injury_risk_update"}),
            ),
        ] {
            let tool = find(name).unwrap();
            assert!(matches!(
                enforce_and_prepare(tool, &read_args).unwrap(),
                GuardDecision::Run(_)
            ));
            let mut expected = write_args.clone();
            expected["confirm"] = json!(false);
            assert_eq!(
                enforce_and_prepare(tool, &write_args).unwrap(),
                GuardDecision::Run(expected)
            );
        }
    }

    #[test]
    fn native_confirm_and_submit_tools_forward_false_on_default_apply() {
        let dismiss = find("game_staff_dismiss").unwrap();
        let dec = enforce_and_prepare(dismiss, &json!({"staff": "Coach"})).unwrap();
        assert_eq!(
            dec,
            GuardDecision::Run(json!({"staff": "Coach", "confirm": false}))
        );

        let offer = find("game_transfer_offer").unwrap();
        let dec = enforce_and_prepare(offer, &json!({"name": "Player"})).unwrap();
        assert_eq!(
            dec,
            GuardDecision::Run(json!({"name": "Player", "submit": false}))
        );

        let shortlist = find("game_shortlist_manage").unwrap();
        assert!(matches!(
            enforce_and_prepare(shortlist, &json!({"player": "A"})).unwrap(),
            GuardDecision::DryRun(_)
        ));
        assert_eq!(
            enforce_and_prepare(shortlist, &json!({"players": ["A", "B"]})).unwrap(),
            GuardDecision::Run(json!({"players": ["A", "B"]}))
        );
        let trade = find("game_trade_offer").unwrap();
        assert_eq!(
            enforce_and_prepare(trade, &json!({"action": "accept", "index": 0})).unwrap(),
            GuardDecision::Run(json!({"action": "accept", "index": 0}))
        );
        assert_eq!(
            enforce_and_prepare(trade, &json!({"action": "reject", "index": 0})).unwrap(),
            GuardDecision::Run(json!({"action": "reject", "index": 0}))
        );
    }

    #[test]
    fn match_day_tools_are_exempt_from_live_match_refusal() {
        for name in [
            "game_match_play",
            "game_match_sub",
            "game_match_tactics",
            "game_match_shout",
            "game_team_talk",
            "game_continue",
            "game_advance",
        ] {
            assert!(is_live_match_exempt(name), "{name} should be exempt");
        }
        for name in [
            "game_tactics_set",
            "game_transfer_offer",
            "game_squad_register",
            "game_save",
            "game_budget_adjust",
            "game_inbox_respond",
            "game_agent_interact",
        ] {
            assert!(!is_live_match_exempt(name), "{name} must not be exempt");
        }
    }

    #[test]
    fn game_agent_interact_is_guarded_with_read_only_list_and_native_dry_run() {
        let tool = find("game_agent_interact").unwrap();
        assert!(!tool.read_only);
        assert!(!is_live_match_exempt("game_agent_interact"));

        // Default (omitted action) and action: "list" are read-only and bypass write guard.
        assert!(is_read_only_call(
            "game_agent_interact",
            &json!({"player": "Haaland"})
        ));
        assert!(is_read_only_call(
            "game_agent_interact",
            &json!({"player": "Haaland", "action": "list"})
        ));
        assert!(matches!(
            enforce_and_prepare(tool, &json!({"player": "Haaland"})).unwrap(),
            GuardDecision::Run(_)
        ));
        assert!(matches!(
            enforce_and_prepare(tool, &json!({"player": "Haaland", "action": "list"})).unwrap(),
            GuardDecision::Run(_)
        ));

        // Interactive actions are NOT read-only; without apply: true they pass through to the
        // handler's native ApplyDryRun preview without hitting the live-match gate.
        let dry_args = json!({"player": "Haaland", "action": "availability"});
        assert!(!is_read_only_call("game_agent_interact", &dry_args));
        assert_eq!(
            enforce_and_prepare(tool, &dry_args).unwrap(),
            GuardDecision::Run(dry_args.clone())
        );

        let explicit_false =
            json!({"player": "Haaland", "action": "discuss_contract", "apply": false});
        assert!(!is_read_only_call("game_agent_interact", &explicit_false));
        assert_eq!(
            enforce_and_prepare(tool, &explicit_false).unwrap(),
            GuardDecision::Run(explicit_false)
        );

        // Live match refuses apply: true for game_agent_interact (fail closed).
        let live_err = validate_live_match_state(
            "game_agent_interact",
            Ok(json!({"phase": "in_match", "is_live_match": true})),
        )
        .unwrap_err();
        assert_eq!(live_err.code, Code::PreconditionFailed);

        // Schema stamping adds apply: false and does not expose legacy confirm/submit flags.
        let mut schema = json!({
            "type": "object",
            "properties": {"player": {"type": "string"}},
            "required": ["player"]
        });
        stamp_schema(tool, &mut schema);
        assert_eq!(schema["properties"]["apply"]["type"], json!("boolean"));
        assert_eq!(schema["properties"]["apply"]["default"], json!(false));
        assert!(schema["properties"].get("confirm").is_none());
        assert!(schema["properties"].get("submit").is_none());
    }

    #[test]
    fn game_staff_advert_applicants_reviews_read_only_and_writes_use_native_dry_run() {
        let tool = find("game_staff_advert_applicants").unwrap();
        assert!(!tool.read_only);
        for args in [json!({}), json!({"action": "review"})] {
            assert!(is_read_only_call("game_staff_advert_applicants", &args));
            assert_eq_run(enforce_and_prepare(tool, &args).unwrap(), args);
        }
        for action in ["offer_interview", "contract_decision", "select"] {
            let dry = json!({"action": action, "candidate_index": 0});
            assert!(!is_read_only_call("game_staff_advert_applicants", &dry));
            assert_eq!(
                enforce_and_prepare(tool, &dry).unwrap(),
                GuardDecision::Run(dry)
            );
        }
    }

    #[test]
    fn game_mls_draft_reads_bypass_guard_and_actions_use_native_dry_run() {
        let tool = find("game_mls_draft").unwrap();
        assert!(!tool.read_only);
        for args in [json!({}), json!({"action": "read"})] {
            assert!(is_read_only_call("game_mls_draft", &args));
            assert_eq_run(enforce_and_prepare(tool, &args).unwrap(), args);
        }
        let dry_args = json!({"action": "see_next_pick"});
        assert!(!is_read_only_call("game_mls_draft", &dry_args));
        assert_eq!(
            enforce_and_prepare(tool, &dry_args).unwrap(),
            GuardDecision::Run(dry_args)
        );
    }

    fn assert_eq_run(decision: GuardDecision, arguments: Value) {
        assert_eq!(decision, GuardDecision::Run(arguments));
    }
}
