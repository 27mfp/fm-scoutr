//! Home Dashboard IPC command: club health, fixtures, finances, injuries, and signals.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use fm_core::SaveFile;
use tauri::State;

use crate::artwork::ArtworkIds;
use crate::domain::{dashboard, names, squad};
use crate::dto::{
    ContractAlertDto, DashboardDto, DashboardFinancesDto, DashboardSignalDto, FixtureDto,
    InjuredPlayerDto, SquadHealthDto,
};
use crate::state::AppState;

pub fn fixture_to_dto(f: dashboard::FixtureRow, state: &AppState) -> FixtureDto {
    let opponent_unique_id = f.opponent_uid.and_then(|uid| {
        state
            .graphics
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .club_unique_id(uid)
    });
    FixtureDto {
        fixture_uid: f.fixture_uid,
        opponent_uid: f.opponent_uid,
        opponent_unique_id,
        competition_id: f.competition_id,
        date: f.date,
        competition: f.competition,
        opponent: f.opponent,
        venue: f.venue,
        played: f.played,
        score: f.score,
        result_tag: f.result_tag.map(str::to_owned),
        goals_for: f.goals_for,
        goals_against: f.goals_against,
    }
}

pub fn load_competitions(opened: &SaveFile, state: &AppState) -> HashMap<u64, String> {
    if let Ok(Some(ext)) = names::load()
        && let Ok(Some(t)) = fm_core::tables::read_with(
            opened.container(),
            opened.info(),
            "competitions",
            Some(&ext),
        )
    {
        let r = dashboard::parse_competition_names(&t.rows);
        if !r.is_empty() {
            return r;
        }
    }
    if let Ok(Some(t)) = opened.table_limited("competitions", 20_000) {
        let r = dashboard::parse_competition_names(&t.rows);
        if !r.is_empty() {
            return r;
        }
    }
    if state.catalog_path.exists()
        && let Ok(cat) = state.open_catalog_ro()
        && let Ok(snaps) = cat.snapshots()
        && let Some(first) = snaps.first()
        && let Ok(rows) = cat.table_rows(first.id, "competitions", 0, 20_000)
    {
        let r = dashboard::parse_competition_names(&rows);
        if !r.is_empty() {
            return r;
        }
    }
    HashMap::new()
}

fn count_loaned_out(opened: &SaveFile, club_uid: u32) -> usize {
    let target = Some(u64::from(club_uid));
    let rows = opened
        .table_limited("players", 150_000)
        .ok()
        .flatten()
        .map_or_default(|t| t.rows);
    rows.iter()
        .filter(|raw| {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else {
                return false;
            };
            v.get("on_loan").and_then(|x| x.as_bool()) == Some(true)
                && v.get("loan_parent_club_uid").and_then(|x| x.as_u64()) == target
                && v.get("club_uid").and_then(|x| x.as_u64()) != target
        })
        .count()
}

#[tauri::command]
pub fn dashboard_read(
    state: State<'_, AppState>,
    save_path: String,
) -> Result<DashboardDto, String> {
    let path = Path::new(save_path.trim());
    let opened = SaveFile::open(path).map_err(|e| e.to_string())?;
    let in_game_date = opened.info().game_date.map(|d| d.to_string());

    // Keep save-level artwork IDs fresh so `scoutr-art://save-club/{uid}` resolves.
    let club_rows = opened
        .table("clubs")
        .ok()
        .flatten()
        .map_or_default(|t| t.rows);
    let comp_rows = opened
        .table("competitions")
        .ok()
        .flatten()
        .map_or_default(|t| t.rows);
    let ids = Arc::new(ArtworkIds::for_save(&club_rows, &comp_rows));
    state
        .graphics
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .set_save_ids(ids);

    let managed_row = opened
        .table_limited("managed-clubs", 1)
        .map_err(|e| e.to_string())?
        .and_then(|t| t.rows.into_iter().next());
    let manager_name = managed_row
        .as_deref()
        .and_then(|r| serde_json::from_str::<serde_json::Value>(r).ok())
        .and_then(|v| {
            v["manager_name"]
                .as_str()
                .or_else(|| v["human_name"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        });
    let managed = managed_row.as_deref().and_then(squad::parse_managed_club);

    let Some((club_uid, club_name)) = managed else {
        return Err("No human-managed club found in this save.".into());
    };

    let squad_jsons = fm_core::players::read_club(opened.container(), opened.info(), club_uid)
        .map_err(|e| e.to_string())?;
    let fixtures = opened
        .table_limited("fixtures", 100_000)
        .ok()
        .flatten()
        .map_or_default(|t| t.rows);
    let finances = opened
        .table_limited("finances", 50_000)
        .ok()
        .flatten()
        .map_or_default(|t| t.rows);
    let injuries = opened
        .table("injuries")
        .ok()
        .flatten()
        .map_or_default(|t| t.rows);
    let loaned_out = count_loaned_out(&opened, club_uid);
    let comps = load_competitions(&opened, &state);

    let data = dashboard::build_dashboard_data(
        Some(club_uid),
        Some(club_name),
        in_game_date,
        &squad_jsons,
        &fixtures,
        &finances,
        &injuries,
        loaned_out,
        &comps,
    );

    let prefs = state
        .prefs
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let mut signals = Vec::new();
    if data.expiring_6m > 0 {
        signals.push(DashboardSignalDto {
            severity: "warning".into(),
            title: format!("{} expiring contract(s)", data.expiring_6m),
            detail: "First-team contracts expiring within 6 months.".into(),
        });
    }
    if data.injured_count > 0 {
        signals.push(DashboardSignalDto {
            severity: if data.injured_count >= 4 {
                "critical"
            } else {
                "warning"
            }
            .into(),
            title: format!("{} active injury(ies)", data.injured_count),
            detail: data
                .injured_players
                .iter()
                .take(3)
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        });
    }
    if data.suspended > 0 {
        signals.push(DashboardSignalDto {
            severity: "info".into(),
            title: format!("{} suspended player(s)", data.suspended),
            detail: "Check lineup eligibility before the next match.".into(),
        });
    }
    if let Some(bal) = data.latest_balance
        && bal < 0
    {
        signals.push(DashboardSignalDto {
            severity: "critical".into(),
            title: "Negative club balance".into(),
            detail: format!("Latest balance: {}", prefs.signed_money(bal)),
        });
    }

    let club_unique_id = data.club_uid.and_then(|uid| {
        state
            .graphics
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .club_unique_id(i64::from(uid))
    });
    let canon_path = path
        .canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned();
    let career_key = state
        .open_catalog_ro()
        .ok()
        .and_then(|cat| {
            cat.snapshots()
                .ok()?
                .into_iter()
                .find(|s| s.source == canon_path)
                .map(|s| s.save_name)
        })
        .or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let shortlist_store = fm_store::shortlist::load_from(&fm_store::shortlist::data_path());
    let shortlist_count = shortlist_store.players(&career_key).len();

    Ok(DashboardDto {
        club_name: data.club_name,
        club_uid: data.club_uid,
        club_unique_id,
        manager_name,
        in_game_date: data.in_game_date,
        next_match: data.next_match.map(|f| fixture_to_dto(f, &state)),
        recent_results: data
            .recent_results
            .into_iter()
            .map(|f| fixture_to_dto(f, &state))
            .collect(),
        finances: DashboardFinancesDto {
            month: data.latest_finance_month,
            balance: data.latest_balance,
            income: data.latest_income,
            expenditure: data.latest_expenditure,
            balance_formatted: data.latest_balance.map(|v| prefs.signed_money(v)),
            income_formatted: data.latest_income.map(|v| prefs.money(v)),
            expenditure_formatted: data.latest_expenditure.map(|v| prefs.money(v)),
        },
        wage_spend: data.wage_spend,
        expiring_contracts: data
            .expiring_contracts
            .into_iter()
            .map(|c| ContractAlertDto {
                player_uid: c.player_uid,
                unique_id: c.unique_id,
                name: c.name,
                position: c.position,
                age: c.age,
                contract_end: c.contract_end,
                wage: c.wage,
            })
            .collect(),
        shortlist_count,
        squad_health: SquadHealthDto {
            first_team: data.squad_first_team,
            total: data.squad_total,
            avg_age: data.avg_age,
            avg_ca: data.avg_ca,
            expiring6m: data.expiring_6m,
            injured_count: data.injured_count,
            suspended: data.suspended,
            loaned_in: data.loaned_in,
            loaned_out: data.loaned_out,
            injured_players: data
                .injured_players
                .into_iter()
                .map(|p| InjuredPlayerDto {
                    player_uid: p.player_uid,
                    unique_id: p.unique_id,
                    name: p.name,
                    position: p.position,
                    detail: p.detail,
                    return_estimate: p.return_estimate,
                })
                .collect(),
        },
        signals,
    })
}
