//! Panels a primary screen's secondary tabs open, reached through the game's own
//! `FM.UI.SelectSubtabEvent` instead of pressing a tab and a menu entry by their text (ADR 0012,
//! item 1; #50).
//!
//! Each row was recorded with `game_event_log` while the label path pressed the entry: the
//! `SelectSubtabEvent` names the panel and the object it was sent for, and the `OpenPanelEvent`
//! that follows carries the panel's addressable GUID. A cold start has not loaded every
//! `PanelID` yet, so the plugin loads it by that GUID before dispatching.

use crate::game::bridge;
use crate::game::ui::{WAIT_TRIES, panel_open, pause, wait_for_panel};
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
const ROWS: [SecondaryTab; 42] = [
    // ClubScreen
    bound("ClubVisionCard", "eeeab88fa446f5147a744eefc51bf031"),
    bound("ClubFinancesCard", "bfe8536ad46ef054cb5682ca44d91b0c"),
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

/// Open `panel` from `screen`'s secondary tabs by event. `Ok(false)` means the event path did not
/// open it: the panel has no recorded row, the bridge predates the operation, the tab list has no
/// unique row for it, or the event was sent and the panel never opened. The caller then falls back
/// to its own navigation.
pub(crate) fn open_by_event(screen: &str, panel: &str) -> Result<bool, ToolError> {
    if panel_open(panel)? {
        return Ok(true);
    }
    let Some(tab) = ROWS.iter().find(|tab| tab.panel == panel) else {
        return Ok(false);
    };
    // Always bring the screen to the front: the tab list the plugin reads the bound object from
    // belongs to the screen on show, and a player report over it keeps it in open_panels while
    // showing its own tabs.
    bridge::open_tab(Some(screen))?;
    wait_for_panel(screen, screen)?;
    dispatch_and_wait(tab)
}

/// Open `panel` from the secondary tabs of the screen already in front, without calling
/// `open_tab` (for non-primary screens such as `PlayerReport` whose tab list carries the viewed
/// person's id). Always dispatches so a panel already in `open_panels` for another object rebinds
/// to the current one.
pub(crate) fn open_current_by_event(panel: &str) -> Result<bool, ToolError> {
    let Some(tab) = ROWS.iter().find(|tab| tab.panel == panel) else {
        return Ok(false);
    };
    dispatch_and_wait(tab)
}

fn dispatch_and_wait(tab: &SecondaryTab) -> Result<bool, ToolError> {
    if !bridge::open_secondary_tab(tab.panel, tab.asset_guid, tab.bound)? {
        return Ok(false);
    }
    // A dispatched event the game ignores (a tab disabled for this club, say) leaves the screen
    // as it was; the label path may still reach the panel, so it is not an error yet.
    if !poll_panel(tab.panel)? {
        return Ok(false);
    }
    wait_for_panel(tab.panel, tab.panel)?;
    pause();
    Ok(true)
}

fn poll_panel(panel: &str) -> Result<bool, ToolError> {
    for _ in 0..WAIT_TRIES {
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
