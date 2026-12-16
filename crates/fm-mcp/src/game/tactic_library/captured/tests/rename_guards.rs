//! Synthetic bridge contract only: no captured Rename writer is supported.
use super::*;
use crate::reply::Code;

const SOURCE: &str = "Synthetic XI";
const TARGET: &str = "Synthetic XI R";
const TOOL: &str = "game_team_selection_preset";

fn sheet() -> Vec<Value> {
    vec![
        el("0/4", "FullScreenTeamSelection", "Panel", None),
        fake::element(
            "0/4/0/0",
            Some("dropdown-base-no-background"),
            "SIDropdown",
            None,
            &[
                "dropdown",
                "DropdownMode",
                "SpeakToActionsVisible-QuickPick",
            ],
        ),
    ]
}

fn editor() -> Vec<Value> {
    let path = "0/15/1";
    let mut field = el("0/15/1/1", "rename-field", "TextField", None);
    field["value"] = json!(SOURCE);
    let primary = "buttons-button-primary-default";
    let secondary = "buttons-button-secondary-default";
    vec![
        el(path, "GenericModalDialog", "VisualElement", None),
        el(
            "0/15/1/0",
            "dialog-title",
            "SIText",
            Some("Renomear selecção da equipa"),
        ),
        field,
        el("0/15/1/2", primary, "VisualElement", None),
        el("0/15/1/2/0", primary, "SIButton", None),
        el("0/15/1/2/0/1", "label", "SIText", Some("Ok")),
        el("0/15/1/3", secondary, "VisualElement", None),
        el("0/15/1/3/0", secondary, "SIButton", None),
        el("0/15/1/3/0/1", "label", "SIText", Some("Cancelar")),
    ]
}

fn fake_bridge(nodes: Vec<Value>, incomplete_manager: bool) -> ScriptedServer {
    ScriptedServer::start(move |s| {
        let q: Value = serde_json::from_str(s).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => {
                let mut out = fake::find(&nodes, &q);
                if incomplete_manager && q["name"] == "TacticsManageTeamSelection" {
                    out["complete"] = json!(false);
                }
                out
            }
            op => panic!("Rename guard must stop before any bindings or dispatch: {op}"),
        };
        json!({"id":id_of(s),"ok":true,"result":reply}).to_string()
    })
}

#[test]
fn rename_preview_validates_arguments_without_observing_the_game() {
    let mut nodes = sheet();
    nodes.extend(editor());
    let srv = fake_bridge(nodes, false);
    let _guard = BridgeEnv::set(srv.addr());

    let planned = json!({"action":"rename","name":SOURCE,"new_name":TARGET});
    for explicit_false in [false, true] {
        let mut args = planned.clone();
        if explicit_false {
            args["apply"] = json!(false);
        }
        let preview = engine::execute(TOOL, &args).unwrap();
        assert_eq!(preview["dry_run"], true);
        assert_eq!(preview["applied"], false);
        assert_eq!(preview["planned"], planned);
    }
    let missing = engine::execute(TOOL, &json!({"action":"rename","name":SOURCE})).unwrap_err();
    assert_eq!(missing.code, Code::InvalidArgument);
    assert!(missing.message.contains("new_name"), "{missing:?}");
    assert!(
        srv.requests().is_empty(),
        "preview performed a bridge request"
    );
}

#[test]
fn rename_refuses_stale_or_ambiguous_captured_manager_and_prefilled_editor() {
    use CapturedScene::*;
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum CapturedScene {
        PrefilledSibling,
        PrefilledOrphan,
        DuplicatedManager,
        TruncatedManager,
    }
    for (scene, why) in [
        (
            PrefilledSibling,
            "another preset panel or dialog is visible",
        ),
        (PrefilledOrphan, "dialog is not Manage Selection"),
        (
            DuplicatedManager,
            "expected one visible TacticsManageTeamSelection panel; found 2",
        ),
        (TruncatedManager, "UI traversal incomplete"),
    ] {
        let mut nodes = sheet();
        if scene != PrefilledOrphan {
            nodes.push(el(
                "0/15/0",
                "TacticsManageTeamSelection",
                "VisualElement",
                None,
            ));
        }
        if scene == DuplicatedManager {
            nodes.push(el(
                "0/15/2",
                "TacticsManageTeamSelection",
                "VisualElement",
                None,
            ));
        }
        if matches!(scene, PrefilledSibling | PrefilledOrphan) {
            nodes.extend(editor());
        }
        let srv = fake_bridge(nodes, scene == TruncatedManager);
        let _guard = BridgeEnv::set(srv.addr());
        // This Apply targets only our in-process loopback fixture, never FM.
        let error = engine::execute(
            TOOL,
            &json!({"action":"rename","name":SOURCE,"new_name":TARGET,"apply":true}),
        )
        .unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed, "{scene:?}");
        assert!(error.message.contains(why), "{scene:?}: {error:?}");
        let trace = srv.requests();
        assert!(trace.iter().any(|q| q["op"] == "ui_find"), "{scene:?}");
        assert!(
            trace
                .iter()
                .all(|q| matches!(q["op"].as_str(), Some("game_state" | "ui_find"))),
            "{scene:?}: {trace:?}"
        );
    }
}

#[test]
fn legacy_rename_refuses_homonymous_source_or_existing_target_before_dispatch() {
    for (labels, why) in [
        ([SOURCE, SOURCE], "preset missing or ambiguous"),
        ([SOURCE, TARGET], "the requested new name is in use"),
    ] {
        let mut nodes = sheet();
        nodes.extend([
            el("0/15/0", "TeamSelectionPresets", "VisualElement", None),
            el("0/15/0/0", "SavedSelectionName", "SIText", Some(labels[0])),
            el("0/15/0/1", "TeamSelectionName", "SIText", Some(labels[1])),
        ]);
        let srv = fake_bridge(nodes, false);
        let _guard = BridgeEnv::set(srv.addr());
        let error = engine::execute(
            TOOL,
            &json!({"action":"rename","name":SOURCE,"new_name":TARGET,"apply":true}),
        )
        .unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed, "{labels:?}");
        assert!(error.message.contains(why), "{labels:?}: {error:?}");
        let trace = srv.requests();
        assert!(trace.iter().any(|q| q["under"] == "0/15/0"), "{trace:?}");
        assert!(
            trace
                .iter()
                .all(|q| matches!(q["op"].as_str(), Some("game_state" | "ui_find"))),
            "{trace:?}"
        );
    }
}
