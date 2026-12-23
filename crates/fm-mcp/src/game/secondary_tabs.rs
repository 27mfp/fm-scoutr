//! Panels a primary screen's secondary tabs open, reached through the game's own
//! `FM.UI.SelectSubtabEvent` instead of pressing a tab and a menu entry by their text (ADR 0012,
//! item 1; #50).
//!
//! Each row was recorded with `game_event_log` while the label path pressed the entry: the
//! `SelectSubtabEvent` names the panel and the object it was sent for, and the `OpenPanelEvent`
//! that follows carries the panel's addressable GUID. A cold start has not loaded every
//! `PanelID` yet, so the plugin loads it by that GUID before dispatching.

use crate::game::bridge;
use crate::game::ui::{Element, WAIT_TRIES, panel_open, pause, wait_for_panel};
use crate::reply::ToolError;

/// A secondary-tab panel: its `PanelID` name, its addressable GUID, and whether the event carries
/// the object the tab row is bound to (the club, the manager) rather than none.
struct SecondaryTab {
    panel: &'static str,
    asset_guid: &'static str,
    bound: bool,
}

const fn bound(panel: &'static str, asset_guid: &'static str) -> SecondaryTab {
    SecondaryTab {
        panel,
        asset_guid,
        bound: true,
    }
}

/// Recorded on an experiment save in Portuguese (2026-12-03). The Club, Squad, Recruitment and
/// Training entries carry the club's id; the Portal's Career entries carry the manager's. A tab
/// with no dropdown (Adeptos, Listas Preferenciais, Intensidade, Orientar, Base de dados de
/// Jogadores, Mensagens) sends the parameterless `OpenSubtabEvent` when pressed, but the same
/// `SelectSubtabEvent` opens it. The All Staff, Job Centre, Staff Search, Fixtures, Player
/// Database, Transfer Status and Messages rows were recorded in English (2026-12-04); Job Centre
/// carries the manager's id, Transfer Status carries the viewed player's id on `PlayerReport`,
/// Messages (`PortalMessagesTool`) carries no object id (like `GoOnHolidayCard`, `ObjectUniqueID`
/// is `-1` and the panel binds `human.Team` from the portal), and the others carry the club's.
const ROWS: [SecondaryTab; 46] = [
    // ClubScreen
    bound("ClubVisionCard", "eeeab88fa446f5147a744eefc51bf031"),
    bound("ClubFinancesCard", "bfe8536ad46ef054cb5682ca44d91b0c"),
    bound(
        "FinancesLeagueSpecificCard",
        "f5cdd6202621df34392129863fb4ec76",
    ),
    bound("ClubFacilitiesCard", "6ac245609970052488a498460d16d4f7"),
    bound("ClubAffiliatesCard", "08c2d1212edd2e4479a4e725a4d6bc85"),
    bound("ClubSupportersCard", "0bc05f9601b07db468b6ec7078a417db"),
    bound("ClubAllStaffTool", "9ba550b513bf5144da547e7d87df80da"),
    bound("FeedbackCard", "06657ad388e5cc142aeb8a19707845ad"),
    // SquadScreen
    bound("SquadAtmosphereCard", "7d9c93953e66d3d468a7acd301e08618"),
    bound("SquadPromisesCard", "259b7b1ce5adce94187449760f6964d4"),
    bound(
        "MedicalCentreCurrentInjuriesReport",
        "441b97c2507a7674da333bd6ad56c0bd",
    ),
    bound(
        "SquadInternationalsTool",
        "65540f95134655b48b0857786150bf3b",
    ),
    bound("DisciplineTool", "1d20cdf2399f034488de49b4c6762090"),
    bound("SquadCaptainsCard", "f60867965de3a7f4fbe75b641bee20af"),
    bound("SquadRegistrationCard", "2711315fec49f2e4cbcbcadd361774b2"),
    bound("SquadNumbersTool", "4b39af3b111fcfd4f84f4d1fa74ceaf9"),
    bound("SquadLoansCard", "6329caa4335143c44a1ede0337d12df7"),
    bound(
        "YouthReportSiteYouthCandidatesTool",
        "e88d1df476224bc4aa5751e7ff122497",
    ),
    // RecruitmentScreen
    bound("RecruitmentClausesCard", "13766ffa5c7373840b9107ebea20da52"),
    bound(
        "RecruitmentAgentOffersCard",
        "ab4a032f168f1404bba7507b09e1cc64",
    ),
    bound(
        "RecruitmentScoutAssignmentsCard",
        "5ccd19d87218c4a40b10dd2f612884da",
    ),
    bound("ScoutingRangeCard", "9005a99750b539947b692133937d8220"),
    bound(
        "RecruitmentScoutPrioritiesCard",
        "6bc226ccaa1b5cd46bdd9d7d05d503a2",
    ),
    bound(
        "RecruitmentShortlistTool",
        "6eb3e66627a5fe7469f9d179885acaa9",
    ),
    bound(
        "RecruitmentTransferActivityTool",
        "ab4d79ab8c8ef994d967c50b148bacb6",
    ),
    bound(
        "RecruitmentTransferHistoryReport",
        "7d082c85954edba46a6213e6ad4e93c2",
    ),
    bound("DraftAllocationsCard", "1cf3f138509b64d40b66f86a4399987f"),
    bound(
        "CompetitionEstimatedTradeValuesCard",
        "e1392e6c34e34b24b827963a5f1b91f6",
    ),
    bound(
        "CompetitionWaiverListTool",
        "00af432166161374eaa49bd6cad56f8b",
    ),
    bound("RecruitmentFocusTool", "c914d186dea95f44a997f5d3609862c7"),
    bound(
        "RecruitmentSquadPlannerReport",
        "32b8aab26a73bd84c90f1a32d9dff682",
    ),
    bound(
        "RecruitmentPlayerRecommendationsCard",
        "c6308dba088ce2b4faba8a570681ccf6",
    ),
    bound("TransferRoomOutTool", "840146e7fd2e49a4598c46942aeb1204"),
    bound("TransferRoomInTool", "7733510c642db204da1f9cafc3793c29"),
    bound("JobCentreCard", "fd9dc01d3924aa744aefe07fdd8472c2"),
    bound("StaffSearchReport", "a6331fde9dbe9fa47a9da59a7fc09715"),
    bound("PlayerSearchReport", "bfe5117deac3c454f8970018733ac664"),
    // PlayerReport
    bound("TransferStatus", "4e92c72ee28a583469674458c2a78141"),
    // TrainingScreen
    bound("TrainingIntensityCard", "6f6099935b22261459f76dc63f312b14"),
    bound("MentoringCard", "d4f349f49047bdb47a53216fa71298f3"),
    bound(
        "TeamIndividualTrainingTool",
        "41012275212b88b46957d71fc17c5876",
    ),
    // PortalScreen
    SecondaryTab {
        panel: "PortalMessagesTool",
        asset_guid: "b557c0aee6f6fcb4eb20a1212a26b388",
        bound: false,
    },
    SecondaryTab {
        panel: "GoOnHolidayCard",
        asset_guid: "7ee51df42b0a89646a12ba40c2446ee5",
        bound: false,
    },
    bound("JobMarketReport", "5b0a6d8141dcf4d4d984c668a4a94404"),
    bound("MyCareerMyContractCard", "00f51e1cd2f1bfd46806c90cabb6da7f"),
    bound(
        "CalendarToolFixturesTab",
        "cc93f9746a2f0204d8d5a7bcb3fb316f",
    ),
];

/// Match the navigation FM is actually showing, not the career name, locale, a loaded
/// PanelID, or a national side visited from a club career.
pub(super) fn national_primary(screen: &str) -> Result<Option<&'static str>, ToolError> {
    national_primary_with_scope(screen, false)
}

fn national_primary_with_scope(
    screen: &str,
    require_complete: bool,
) -> Result<Option<&'static str>, ToolError> {
    let (national, button) = match screen {
        "SquadScreen" => ("InternationalSquadScreen", "NationSquadButton"),
        "RecruitmentScreen" => ("NationalPoolScreen", "NationalPoolButton"),
        "ClubScreen" => ("NationScreen", "NationButton"),
        _ => return Ok(None),
    };
    let controls = if require_complete {
        // A partial traversal cannot authorize reusing an existing foreign club card.
        super::visible_actions::visible(serde_json::json!({"name":button}))?
    } else {
        // Keep the existing event-to-label fallback working on older bridges.
        crate::game::ui::shown(serde_json::json!({"name":button,"limit":12}))?
    };
    let mut matched = controls
        .iter()
        .filter(|e| e.name.as_deref() == Some(button) && e.under("ManagingNationButtons"));
    let Some(control) = matched.next() else {
        return Ok(None);
    };
    if !control.enabled || matched.next().is_some() {
        return Err(crate::game::ui::not_confirmed(
            national,
            "National-team navigation is disabled or ambiguous; no tab was opened.",
        ));
    }
    Ok(Some(national))
}

fn route_unavailable(screen: &str, panel: &str) -> ToolError {
    crate::game::ui::not_confirmed(
        panel,
        format!(
            "{panel} is not available in the active national-team navigation ({screen}); no club screen was substituted."
        ),
    )
}

/// A report can already be in open_panels for a club the manager visited.
/// Require an unambiguous managed national owner before collecting the texts.
/// Detached overlays need binding evidence; the active primary alone is not proof.
fn guard_squad_report(panel: &str, path: &str) -> Result<Option<&'static str>, ToolError> {
    let Some(primary) = national_primary_with_scope("SquadScreen", true)? else {
        return Ok(None);
    };
    let panels = super::ui::open_panels()?;
    let roots = super::visible_actions::visible(serde_json::json!({"name": panel}))?;
    if !panels.iter().any(|p| p == primary)
        || !panels.iter().any(|p| p == panel)
        || panels.iter().any(|p| p == "SquadScreen")
        || !matches!(roots.as_slice(), [root] if root.path == path
            && root.name.as_deref() == Some(panel) && root.under(primary)
            && !root.under("SquadScreen") && !root.under("ClubScreen"))
    {
        return Err(super::visible_actions::unavailable(format!(
            "Cannot verify {panel} in the active national-team navigation ({primary}); no squad data read."
        )));
    }
    Ok(Some(primary))
}

/// A UI path can be recycled between finding the national report and reading
/// its text. Recheck the owner even when leaving national management would make
/// a fresh, standalone guard succeed as an ordinary club read.
pub(super) fn squad_report_texts(
    panel: &str,
    path: &str,
    limit: i64,
) -> Result<Vec<Element>, ToolError> {
    let before = guard_squad_report(panel, path)?;
    let texts = super::ui::shown(serde_json::json!({"type":"SIText","under":path,"limit":limit}))?;
    let after = guard_squad_report(panel, path)?;
    let prefix = format!("{path}/");
    if before != after
        || (before.is_some()
            && texts.iter().any(|e| {
                !e.path.starts_with(&prefix) || e.under("SquadScreen") || e.under("ClubScreen")
            }))
    {
        return Err(super::visible_actions::unavailable(format!(
            "Cannot verify {panel}: national-team ownership changed during capture; no squad data read."
        )));
    }
    Ok(texts)
}

/// Open the primary even if it is behind a player overlay.
pub(super) fn bring_to_front(screen: &str) -> Result<(), ToolError> {
    bridge::open_tab(Some(screen))?;
    wait_for_panel(screen, screen)
}
/// Open `panel` from `screen`'s secondary tabs by event. `Ok(false)` means the event path did not
/// open it: the panel has no recorded row, the bridge predates the operation, the tab list has no
/// unique row for it, or the event was sent and the panel never opened. The caller then falls back
/// to its own navigation.
pub(crate) fn open_by_event(screen: &str, panel: &str) -> Result<bool, ToolError> {
    open_by_event_guarded(screen, panel, || Ok(())).map(|result| result != SecondaryOpen::NotOpened)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SecondaryOpen {
    AlreadyOpen,
    Opened,
    NotOpened,
}

/// Opt-in gate for a caller whose scope must still be clear at each
/// dispatch. There is a state read/wait between the two native events.
pub(super) fn open_by_event_guarded(
    screen: &str,
    panel: &str,
    before_dispatch: impl Fn() -> Result<(), ToolError>,
) -> Result<SecondaryOpen, ToolError> {
    let club_only =
        screen == "ClubScreen" && matches!(panel, "ClubVisionCard" | "ClubSupportersCard");
    // open_panels can still contain a card for a club the manager was viewing.
    // Prove the current navigation supports these managed-club tools before reusing such a card.
    if club_only && let Some(national) = national_primary_with_scope(screen, true)? {
        return Err(route_unavailable(national, panel));
    }
    if panel_open(panel)? {
        return Ok(SecondaryOpen::AlreadyOpen);
    }
    let Some(tab) = ROWS.iter().find(|tab| tab.panel == panel) else {
        return Ok(SecondaryOpen::NotOpened);
    };
    // Always bring the screen to the front: the tab list the plugin reads the bound object from
    // belongs to the screen on show, and a player report over it keeps it in open_panels while
    // showing its own tabs.
    let national = if club_only {
        None
    } else {
        national_primary(screen)?
    };
    before_dispatch()?;
    bring_to_front(national.unwrap_or(screen))?;
    before_dispatch()?;
    let opened = dispatch_and_wait(tab)?;
    // ObjectIdOf in the bridge accepts only a unique enabled entry from the
    // CURRENT secondary navigation. Never use a club fallback on a national tab.
    if !opened && let Some(national) = national {
        return Err(route_unavailable(national, panel));
    }
    Ok(if opened {
        SecondaryOpen::Opened
    } else {
        SecondaryOpen::NotOpened
    })
}

/// Open `panel` from the secondary tabs of the screen already in front, without calling
/// `open_tab` (for non-primary screens such as `PlayerReport` whose tab list carries the viewed
/// person's id). Always dispatches so a panel already in `open_panels` for another object rebinds
/// to the current one.
pub(crate) fn open_current_by_event(panel: &str) -> Result<bool, ToolError> {
    open_current_within(panel, WAIT_TRIES)
}

/// A caller with another verified route (or an actionable blocker) need not spend
/// the entire generic navigation timeout on an event that a teamless portal ignores.
pub(super) fn open_current_within(panel: &str, tries: u32) -> Result<bool, ToolError> {
    let Some(tab) = ROWS.iter().find(|tab| tab.panel == panel) else {
        return Ok(false);
    };
    dispatch_within(tab, tries)
}

fn dispatch_and_wait(tab: &SecondaryTab) -> Result<bool, ToolError> {
    dispatch_within(tab, WAIT_TRIES)
}

fn dispatch_within(tab: &SecondaryTab, tries: u32) -> Result<bool, ToolError> {
    if !bridge::open_secondary_tab(tab.panel, tab.asset_guid, tab.bound)? {
        return Ok(false);
    }
    // A dispatched event the game ignores (a tab disabled for this club, say) leaves the screen
    // as it was; the label path may still reach the panel, so it is not an error yet.
    if !poll_panel(tab.panel, tries)? {
        return Ok(false);
    }
    pause();
    Ok(true)
}

fn poll_panel(panel: &str, tries: u32) -> Result<bool, ToolError> {
    for _ in 0..tries {
        if panel_open(panel)? {
            return Ok(true);
        }
        pause();
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn national_navigation_routes_the_real_primary_and_checks_the_bound_subtab() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use crate::game::ui::fake::{element, find};
        use serde_json::{Value, json};
        use std::sync::atomic::{AtomicU8, Ordering};
        for (screen, button, primary, panel, label, bound) in [
            (
                "RecruitmentScreen",
                "NationalPoolButton",
                "NationalPoolScreen",
                "PlayerSearchReport",
                "Base de dados de jogadores",
                true,
            ),
            (
                "RecruitmentScreen",
                "NationalPoolButton",
                "NationalPoolScreen",
                "JobCentreCard",
                "Staff Recruitment",
                true,
            ),
            (
                "SquadScreen",
                "NationSquadButton",
                "InternationalSquadScreen",
                "SquadAtmosphereCard",
                "Dinâmica",
                true,
            ),
            (
                "SquadScreen",
                "NationSquadButton",
                "InternationalSquadScreen",
                "SquadPromisesCard",
                "Promises",
                false,
            ),
            (
                "SquadScreen",
                "NationSquadButton",
                "InternationalSquadScreen",
                "MedicalCentreCurrentInjuriesReport",
                "Departamento Médico",
                false,
            ),
            (
                "ClubScreen",
                "NationButton",
                "NationScreen",
                "ClubVisionCard",
                "Visão do Clube",
                false,
            ),
            (
                "ClubScreen",
                "NationButton",
                "NationScreen",
                "ClubSupportersCard",
                "Supporters",
                false,
            ),
        ] {
            let state = AtomicU8::new(0);
            let nav = [element(
                "0/bar/1",
                Some(button),
                "TemplateContainer",
                Some(label),
                &["ManagingNationButtons"],
            )];
            let server = ScriptedServer::start(move |line| {
                let r: Value = serde_json::from_str(line).unwrap();
                let result = match r["op"].as_str().unwrap() {
                    "game_state" => json!({"open_panels":match state.load(Ordering::SeqCst){
                        0=> vec!["PortalScreen"],1=>vec![primary],_=>vec![primary,panel]}}),
                    "ui_find" => find(&nav, &r),
                    "open_tab" => {
                        assert_eq!(r["panel"], primary);
                        state.store(1, Ordering::SeqCst);
                        json!({"dispatched":true})
                    }
                    "open_bound_secondary_tab" => {
                        assert_eq!(r["panel"], panel);
                        assert_eq!(state.load(Ordering::SeqCst), 1);
                        if bound {
                            state.store(2, Ordering::SeqCst);
                        }
                        json!({"dispatched":bound})
                    }
                    op => panic!("unexpected {op}"),
                };
                json!({"id":id_of(line),"ok":true,"result":result}).to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            let res = super::open_by_event(screen, panel);
            if bound {
                assert!(res.unwrap());
            } else {
                assert!(res.unwrap_err().message.contains("national-team"));
            }
            if screen == "ClubScreen" {
                assert!(
                    !server
                        .requests()
                        .iter()
                        .any(|r| r["op"] == "open_tab" || r["op"] == "open_bound_secondary_tab")
                );
            }
        }
    }

    #[test]
    fn visiting_nation_profile_is_not_a_managed_nation_and_ambiguous_nav_is_rejected() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use crate::game::ui::fake::{element, find};
        use serde_json::{Value, json};
        for count in [0, 2] {
            let mut nav = vec![element(
                "0/profile/n",
                Some("NationButton"),
                "VisualElement",
                Some("Portugal"),
                &["NationScreen"],
            )];
            for i in 0..count {
                nav.push(element(
                    &format!("0/bar/{i}"),
                    Some("NationButton"),
                    "VisualElement",
                    None,
                    &["ManagingNationButtons"],
                ));
            }
            let server = ScriptedServer::start(move |line| {
                let r: Value = serde_json::from_str(line).unwrap();
                assert_eq!(r["op"], "ui_find");
                json!({"id":id_of(line),"ok":true,"result":find(&nav,&r)}).to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            let route = super::national_primary("ClubScreen");
            if count == 0 {
                assert_eq!(route.unwrap(), None)
            } else {
                assert!(route.is_err())
            }
        }
    }

    #[test]
    fn club_only_readers_never_reuse_open_foreign_club_cards_in_national_context() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use crate::game::ui::fake::{element, find};
        use serde_json::{Value, json};
        for (locale, title) in [("PT", "Portugal"), ("EN", "England")] {
            for (tool, panel) in [
                ("game_club_vision_read", "ClubVisionCard"),
                ("game_supporters_read", "ClubSupportersCard"),
            ] {
                for complete in [true, false] {
                    let nav = [element(
                        "0/1/0",
                        Some("NationButton"),
                        "TemplateContainer",
                        Some(title),
                        &["ManagingNationButtons"],
                    )];
                    let server = ScriptedServer::start(move |line| {
                        let q: Value = serde_json::from_str(line).unwrap();
                        let result = match q["op"].as_str().unwrap() {
                            "game_state" => {
                                json!({"open_panels":["NationScreen",panel],"is_live_match":false})
                            }
                            "ui_find" if q["name"] == "NationButton" => {
                                let mut snapshot = find(&nav, &q);
                                if !complete {
                                    snapshot["complete"] = json!(false);
                                    snapshot["matches"] = json!([]);
                                }
                                snapshot
                            }
                            op => panic!("{locale}/{tool}: unexpected {op} for {}", q["name"]),
                        };
                        json!({"id":id_of(line),"ok":true,"result":result}).to_string()
                    });
                    let _env = BridgeEnv::set(server.addr());
                    let err = crate::engine::execute(tool, &json!({})).unwrap_err();
                    if complete {
                        assert!(
                            err.message.contains("active national-team navigation"),
                            "{err:?}"
                        );
                    } else {
                        assert!(err.message.contains("UI traversal incomplete"), "{err:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn managed_nation_does_not_inherit_reports_from_a_visited_club_squad() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use crate::game::ui::fake::{element, find};
        use serde_json::{Value, json};

        for (locale, title) in [("PT", "Portugal"), ("EN", "England")] {
            for (tool, panel) in [
                ("game_promises_read", "SquadPromisesCard"),
                ("game_squad_dynamics_read", "SquadAtmosphereCard"),
                ("game_medical_read", "MedicalCentreCurrentInjuriesReport"),
            ] {
                for (state, expected) in [
                    ("visited-club", false),
                    ("navigation-truncated", false),
                    ("both-primaries", false),
                    ("foreign-root", false),
                    ("two-visible-roots", false),
                    ("detached-overlay", false),
                    ("visited-club-root", false),
                    ("overlapping-roots", false),
                    ("ordinary-club", true),
                    ("managed-nation", true),
                ] {
                    let nav = if state == "ordinary-club" {
                        "NationScreen"
                    } else {
                        "ManagingNationButtons"
                    };
                    let club = "SquadScreen";
                    let nation = "InternationalSquadScreen";
                    let owner = if matches!(
                        state,
                        "managed-nation"
                            | "two-visible-roots"
                            | "detached-overlay"
                            | "visited-club-root"
                            | "overlapping-roots"
                    ) {
                        nation
                    } else {
                        club
                    };
                    let panels = match state {
                        "both-primaries" => vec![club, nation, panel],
                        "foreign-root" => vec![nation, panel],
                        _ => vec![owner, panel],
                    };
                    let ancestors = match state {
                        "detached-overlay" => vec![],
                        "visited-club-root" => vec!["ClubScreen"],
                        "overlapping-roots" => vec!["ClubScreen", nation],
                        _ => vec![owner],
                    };
                    let mut elements = vec![
                        element(
                            "0/1",
                            Some("NationSquadButton"),
                            "TemplateContainer",
                            Some(title),
                            &[nav],
                        ),
                        element("0/2", Some(panel), "TemplateContainer", None, &ancestors),
                        element(
                            "0/2/0",
                            None,
                            "SIText",
                            Some("fixture row"),
                            &[panel, owner],
                        ),
                    ];
                    if state == "two-visible-roots" {
                        elements.push(element(
                            "0/3",
                            Some(panel),
                            "TemplateContainer",
                            None,
                            &[club],
                        ));
                    }
                    let server = ScriptedServer::start(move |line| {
                        let q: Value = serde_json::from_str(line).unwrap();
                        let result = match q["op"].as_str().unwrap() {
                            "game_state" => json!({"open_panels":panels,"is_live_match":false}),
                            "ui_find" => {
                                let mut snapshot = find(&elements, &q);
                                if q["name"] == "NationSquadButton"
                                    && state == "navigation-truncated"
                                {
                                    snapshot["complete"] = json!(false);
                                    snapshot["matches"] = json!([]);
                                }
                                snapshot
                            }
                            op => panic!("{locale}/{tool}: unexpected dispatch {op}"),
                        };
                        json!({"id":id_of(line),"ok":true,"result":result}).to_string()
                    });
                    let _env = BridgeEnv::set(server.addr());
                    let result = crate::engine::execute(tool, &json!({}));
                    assert_eq!(
                        result.is_ok(),
                        expected,
                        "{locale}/{tool} {state}: {result:?}"
                    );
                    if !expected {
                        assert!(!server.requests().iter().any(|r| r["type"] == "SIText"));
                    }
                }
            }
        }
    }

    #[test]
    fn managed_squad_report_readback_rejects_recycled_paths_and_foreign_texts() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use crate::game::ui::fake::{element, find};
        use serde_json::{Value, json};

        for (tool, panel) in [
            ("game_promises_read", "SquadPromisesCard"),
            ("game_squad_dynamics_read", "SquadAtmosphereCard"),
            ("game_medical_read", "MedicalCentreCurrentInjuriesReport"),
        ] {
            for scenario in [
                "stable-nation",
                "stable-club",
                "nation-to-club",
                "club-to-nation",
                "replaced-root",
                "foreign-text",
                "out-of-root-text",
            ] {
                let mut nation = !matches!(scenario, "stable-club" | "club-to-nation");
                let mut root = "0/2";
                let server = ScriptedServer::start(move |line| {
                    let q: Value = serde_json::from_str(line).unwrap();
                    let capturing = q["type"] == "SIText" && q["under"] == "0/2";
                    if capturing && matches!(scenario, "nation-to-club" | "club-to-nation") {
                        nation = !nation;
                    }
                    let owner = if nation {
                        "InternationalSquadScreen"
                    } else {
                        "SquadScreen"
                    };
                    let ans = match q["op"].as_str().unwrap() {
                        "game_state" => json!({"open_panels":[owner,panel],"is_live_match":false}),
                        "ui_find" => {
                            let mut rows = vec![element(
                                root,
                                Some(panel),
                                "TemplateContainer",
                                None,
                                &[owner],
                            )];
                            if nation {
                                rows.push(element(
                                    "0/1",
                                    Some("NationSquadButton"),
                                    "TemplateContainer",
                                    Some("Portugal"),
                                    &["ManagingNationButtons"],
                                ));
                            }
                            if capturing {
                                let text_owner = if scenario == "foreign-text" {
                                    "ClubScreen"
                                } else {
                                    owner
                                };
                                rows.push(element(
                                    "0/2/0",
                                    None,
                                    "SIText",
                                    Some("fixture row"),
                                    &[panel, text_owner],
                                ));
                                if scenario == "replaced-root" {
                                    root = "0/4";
                                }
                            }
                            let mut reply = find(&rows, &q);
                            if capturing && scenario == "out-of-root-text" {
                                reply["matches"][0]["path"] = json!("0/3/0");
                            }
                            reply
                        }
                        op => panic!("{tool}/{scenario}: unexpected dispatch {op}"),
                    };
                    json!({"id":id_of(line),"ok":true,"result":ans}).to_string()
                });
                let _env = BridgeEnv::set(server.addr());
                let got = crate::engine::execute(tool, &json!({}));
                if matches!(scenario, "stable-nation" | "stable-club") {
                    assert!(got.is_ok(), "{tool}/{scenario}: {got:?}");
                } else {
                    let err = got.unwrap_err();
                    assert_eq!(
                        err.code,
                        crate::reply::Code::PreconditionFailed,
                        "{tool}/{scenario}"
                    );
                    assert!(
                        err.message.contains("national-team"),
                        "{tool}/{scenario}: {err:?}"
                    );
                }
                assert_eq!(
                    server
                        .requests()
                        .iter()
                        .filter(|q| q["type"] == "SIText")
                        .count(),
                    1,
                    "{tool}/{scenario}"
                );
            }
        }
    }

    #[test]
    fn each_panel_has_one_well_formed_row() {
        for (index, tab) in ROWS.iter().enumerate() {
            assert_eq!(tab.asset_guid.len(), 32, "{}", tab.panel);
            assert!(
                tab.asset_guid
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
                "{}",
                tab.panel
            );
            assert!(
                ROWS[index + 1..]
                    .iter()
                    .all(|other| other.panel != tab.panel),
                "{} is listed twice",
                tab.panel
            );
        }
    }
}
