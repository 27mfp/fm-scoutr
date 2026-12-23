//! Home Dashboard IPC command: club health, fixtures, finances, injuries, standings, and signals.
//!
//! Uses SQLite-first reads whenever a matching imported snapshot exists so Home loads in <100 ms
//! without decompressing the 450 MB `.fm` container on startup (ADR 0016).

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use fm_core::SaveFile;
use serde_json::Value;
use tauri::{AppHandle, Manager};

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

/// Find a catalog snapshot matching `save_path` (by canonical path, falling back to stem/name
/// when a snapshot exists for the same career and matches the save file's in-game date).
pub fn find_matching_snapshot(state: &AppState, path: &Path) -> Option<fm_store::Snapshot> {
    if !state.catalog_path.exists() {
        return None;
    }
    let cat = state.open_catalog_ro().ok()?;
    let snaps = cat.snapshots().ok()?;
    let canon = path
        .canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned();
    if let Some(hit) = snaps.iter().find(|s| s.source == canon) {
        return Some(hit.clone());
    }
    // Match via already-cached save entry metadata (save_name + game_date) so disposable copies
    // still hit SQLite without decompressing the .fm container.
    let cached_entry = state
        .saves_cache
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|e| {
            e.path == path
                || e.path
                    .canonicalize()
                    .ok()
                    .is_some_and(|c| c.to_string_lossy() == canon)
        })
        .cloned();
    if let Some(entry) = cached_entry {
        let target_date = entry
            .info
            .as_ref()
            .and_then(|i| i.game_date)
            .map(|d| d.to_string());
        if let Some(hit) = snaps.iter().find(|s| {
            s.save_name.eq_ignore_ascii_case(&entry.name)
                && (target_date.is_none() || s.game_date == target_date)
        }) {
            return Some(hit.clone());
        }
    }
    None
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
            // Fast byte pre-filter avoids JSON-parsing ~99% of the 77k-150k players.
            if !raw.contains("\"on_loan\":true") && !raw.contains("\"on_loan\": true") {
                return false;
            }
            let Ok(v) = serde_json::from_str::<Value>(raw) else {
                return false;
            };
            v.get("on_loan").and_then(|x| x.as_bool()) == Some(true)
                && v.get("loan_parent_club_uid").and_then(|x| x.as_u64()) == target
                && v.get("club_uid").and_then(|x| x.as_u64()) != target
        })
        .count()
}

fn extract_club_budgets(club_json: &Value) -> (Option<i64>, Option<i64>) {
    let fin = club_json.get("finances").unwrap_or(club_json);
    let transfer = fin
        .get("transfer_budget_remaining")
        .or_else(|| fin.get("transfer_budget_allocated"))
        .or_else(|| fin.get("transfer_budget"))
        .or_else(|| club_json.get("transfer_budget"))
        .or_else(|| fin.get("remaining_transfer_budget"))
        .and_then(Value::as_i64);
    let wage = fin
        .get("wage_budget_weekly")
        .or_else(|| fin.get("wage_budget"))
        .or_else(|| club_json.get("wage_budget"))
        .or_else(|| fin.get("weekly_wage_budget"))
        .and_then(Value::as_i64);
    (transfer, wage)
}

fn extract_budgets_from_finances_rows(
    finances: &[String],
    club_uid: u32,
) -> (Option<i64>, Option<i64>) {
    let target = u64::from(club_uid);
    let mut best_month = String::new();
    let mut best: (Option<i64>, Option<i64>) = (None, None);
    for raw in finances {
        let Ok(v) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        if v["club_uid"].as_u64() != Some(target) {
            continue;
        }
        let month = v["month"].as_str().unwrap_or("");
        if month >= best_month.as_str() {
            let t = v["transfer_budget_remaining"]
                .as_i64()
                .or_else(|| v["transfer_budget_allocated"].as_i64())
                .or_else(|| v["transfer_budget"].as_i64());
            let w = v["wage_budget_weekly"]
                .as_i64()
                .or_else(|| v["wage_budget"].as_i64());
            if t.is_some() || w.is_some() {
                best_month = month.to_owned();
                best = (t, w);
            }
        }
    }
    best
}

#[derive(Default)]
struct LeagueStandingInfo {
    position: Option<i64>,
    league_name: Option<String>,
    points: Option<i64>,
    played: Option<i64>,
    goal_difference: Option<i64>,
}

fn extract_league_standing(
    league_rows: &[String],
    club_uid: u32,
    comps: &HashMap<u64, String>,
) -> LeagueStandingInfo {
    let target = u64::from(club_uid);
    for raw in league_rows {
        let Ok(v) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        let comp_id = v["competition_id"].as_u64().or_else(|| v["id"].as_u64());
        let comp_name = v["competition_name"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| comp_id.and_then(|id| comps.get(&id).cloned()));
        let entries = v["rows"]
            .as_array()
            .or_else(|| v["entries"].as_array())
            .or_else(|| v["teams"].as_array())
            .or_else(|| v["standings"].as_array());
        if let Some(arr) = entries {
            for (idx, row) in arr.iter().enumerate() {
                let uid = row["club_uid"]
                    .as_u64()
                    .or_else(|| row["team_uid"].as_u64())
                    .or_else(|| row["uid"].as_u64());
                if uid == Some(target) {
                    let stats = row.get("overall").unwrap_or(row);
                    let pos = row["position"]
                        .as_i64()
                        .or_else(|| row["rank"].as_i64())
                        .or(Some((idx + 1) as i64));
                    let pts = stats["points"]
                        .as_i64()
                        .or_else(|| stats["pts"].as_i64())
                        .or_else(|| row["points"].as_i64());
                    let played = stats["played"]
                        .as_i64()
                        .or_else(|| stats["matches_played"].as_i64())
                        .or_else(|| stats["p"].as_i64())
                        .or_else(|| row["played"].as_i64());
                    let gd = stats["goal_difference"]
                        .as_i64()
                        .or_else(|| stats["gd"].as_i64())
                        .or_else(|| {
                            let gf = stats["goals_for"].as_i64()?;
                            let ga = stats["goals_against"].as_i64()?;
                            Some(gf - ga)
                        });
                    return LeagueStandingInfo {
                        position: pos,
                        league_name: comp_name,
                        points: pts,
                        played,
                        goal_difference: gd,
                    };
                }
            }
        }
    }
    LeagueStandingInfo::default()
}

struct DashboardRawInputs {
    club_uid: u32,
    club_name: String,
    manager_name: Option<String>,
    in_game_date: Option<String>,
    squad_jsons: Vec<String>,
    fixtures: Vec<String>,
    finances: Vec<String>,
    injuries: Vec<String>,
    loaned_out: usize,
    comps: HashMap<u64, String>,
    transfer_budget: Option<i64>,
    wage_budget: Option<i64>,
    standing: LeagueStandingInfo,
    career_key: String,
}

fn load_dashboard_from_catalog(
    state: &AppState,
    snap: &fm_store::Snapshot,
) -> Result<DashboardRawInputs, String> {
    let cat = state.open_catalog_ro()?;
    let managed_row = cat
        .table_rows(snap.id, "managed-clubs", 0, 1)
        .ok()
        .and_then(|v| v.into_iter().next());
    let manager_name = managed_row
        .as_deref()
        .and_then(|r| serde_json::from_str::<Value>(r).ok())
        .and_then(|v| {
            v["manager_name"]
                .as_str()
                .or_else(|| v["human_name"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        });
    let managed = managed_row
        .as_deref()
        .and_then(squad::parse_managed_club)
        .or_else(|| {
            cat.managed_club(snap.id)
                .ok()
                .flatten()
                .and_then(|(u, n)| u32::try_from(u).ok().map(|uid| (uid, n)))
        });
    let Some((club_uid, club_name)) = managed else {
        return Err("No human-managed club found in catalog snapshot.".into());
    };

    // Load only the managed club's players via primary-key SQLite lookups (1-3 ms!).
    let players_snap = state.ensure_players_snapshot(snap.id)?;
    let target_uid = i64::from(club_uid);
    let mut squad_jsons = Vec::new();
    for (ord, p) in players_snap.players.iter().enumerate() {
        if p.row.club_uid == Some(target_uid)
            && let Ok(Some(raw)) = cat.player_profile(snap.id, ord as i64, p.row.uid)
        {
            squad_jsons.push(raw);
        }
    }

    let comp_rows = cat
        .table_rows(snap.id, "competitions", 0, 20_000)
        .unwrap_or_default();
    let mut comps = dashboard::parse_competition_names(&comp_rows);
    if let Ok(Some(ext)) = names::load() {
        for raw in &comp_rows {
            if let Ok(v) = serde_json::from_str::<Value>(raw)
                && let Some(id) = v["id"].as_u64()
                && let Some(db_id) = v["database_id"]
                    .as_u64()
                    .and_then(|d| u32::try_from(d).ok())
                && let Some(n) = ext.name(db_id)
            {
                comps.insert(id, n.to_owned());
            }
        }
    }

    let fixtures = cat
        .table_rows(snap.id, "fixtures", 0, 100_000)
        .unwrap_or_default();
    let finances = cat
        .table_rows(snap.id, "finances", 0, 50_000)
        .unwrap_or_default();
    let injuries = cat
        .table_rows(snap.id, "injuries", 0, 20_000)
        .unwrap_or_default();
    let league_rows = cat
        .table_rows(snap.id, "league-tables", 0, 500)
        .unwrap_or_default();

    let (fin_transfer, fin_wage) = extract_budgets_from_finances_rows(&finances, club_uid);
    let (club_transfer, club_wage) = if fin_transfer.is_some() && fin_wage.is_some() {
        (None, None)
    } else {
        cat.club_profile(snap.id, target_uid)
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .map(|v| extract_club_budgets(v.get("club").unwrap_or(&v)))
            .unwrap_or((None, None))
    };
    let transfer_budget = fin_transfer.or(club_transfer);
    let wage_budget = fin_wage.or(club_wage);

    let standing = extract_league_standing(&league_rows, club_uid, &comps);

    Ok(DashboardRawInputs {
        club_uid,
        club_name,
        manager_name,
        in_game_date: snap.game_date.clone(),
        squad_jsons,
        fixtures,
        finances,
        injuries,
        loaned_out: 0,
        comps,
        transfer_budget,
        wage_budget,
        standing,
        career_key: snap.save_name.clone(),
    })
}

fn load_dashboard_from_save(state: &AppState, path: &Path) -> Result<DashboardRawInputs, String> {
    let opened = SaveFile::open(path).map_err(|e| e.to_string())?;
    let in_game_date = opened.info().game_date.map(|d| d.to_string());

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
        .and_then(|r| serde_json::from_str::<Value>(r).ok())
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

    let (transfer_budget, wage_budget) = club_rows
        .iter()
        .find_map(|raw| {
            let v: Value = serde_json::from_str(raw).ok()?;
            (v["uid"].as_u64() == Some(u64::from(club_uid))).then(|| extract_club_budgets(&v))
        })
        .unwrap_or((None, None));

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
    let league_rows = opened
        .table_limited("league-tables", 500)
        .ok()
        .flatten()
        .map_or_default(|t| t.rows);
    let loaned_out = count_loaned_out(&opened, club_uid);
    let (fin_transfer, fin_wage) = extract_budgets_from_finances_rows(&finances, club_uid);
    let transfer_budget = fin_transfer.or(transfer_budget);
    let wage_budget = fin_wage.or(wage_budget);
    let comps = load_competitions(&opened, state);
    let standing = extract_league_standing(&league_rows, club_uid, &comps);
    let career_key = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    Ok(DashboardRawInputs {
        club_uid,
        club_name,
        manager_name,
        in_game_date,
        squad_jsons,
        fixtures,
        finances,
        injuries,
        loaned_out,
        comps,
        transfer_budget,
        wage_budget,
        standing,
        career_key,
    })
}

#[tauri::command]
pub async fn dashboard_read(app: AppHandle, save_path: String) -> Result<DashboardDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        dashboard_read_sync(&state, &save_path)
    })
    .await
    .map_err(|e| format!("dashboard task failed: {e}"))?
}

fn dashboard_read_sync(state: &AppState, save_path: &str) -> Result<DashboardDto, String> {
    let path = Path::new(save_path.trim());
    let inputs = if let Some(snap) = find_matching_snapshot(state, path)
        && let Ok(from_cat) = load_dashboard_from_catalog(state, &snap)
    {
        from_cat
    } else {
        load_dashboard_from_save(state, path)?
    };

    let data = dashboard::build_dashboard_data(
        Some(inputs.club_uid),
        Some(inputs.club_name),
        inputs.in_game_date,
        &inputs.squad_jsons,
        &inputs.fixtures,
        &inputs.finances,
        &inputs.injuries,
        inputs.loaned_out,
        &inputs.comps,
    );

    let prefs = state
        .prefs
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let is_pt = matches!(
        prefs.language,
        crate::domain::preferences::Language::Portuguese
    );
    let mut signals = Vec::new();
    if data.expiring_6m > 0 {
        signals.push(DashboardSignalDto {
            severity: "warning".into(),
            title: if is_pt {
                format!("{} contrato(s) a terminar", data.expiring_6m)
            } else {
                format!("{} expiring contract(s)", data.expiring_6m)
            },
            detail: if is_pt {
                "Contratos da equipa principal a expirar em menos de 6 meses.".into()
            } else {
                "First-team contracts expiring within 6 months.".into()
            },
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
            title: if is_pt {
                format!("{} lesão(ões) ativa(s)", data.injured_count)
            } else {
                format!("{} active injury(ies)", data.injured_count)
            },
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
            title: if is_pt {
                format!("{} jogador(es) suspenso(s)", data.suspended)
            } else {
                format!("{} suspended player(s)", data.suspended)
            },
            detail: if is_pt {
                "Verifica a elegibilidade do plantel antes do próximo jogo.".into()
            } else {
                "Check lineup eligibility before the next match.".into()
            },
        });
    }
    if let Some(bal) = data.latest_balance
        && bal < 0
    {
        signals.push(DashboardSignalDto {
            severity: "critical".into(),
            title: if is_pt {
                "Saldo negativo do clube".into()
            } else {
                "Negative club balance".into()
            },
            detail: if is_pt {
                format!("Saldo mais recente: {}", prefs.signed_money(bal))
            } else {
                format!("Latest balance: {}", prefs.signed_money(bal))
            },
        });
    }

    let club_unique_id = data.club_uid.and_then(|uid| {
        state
            .graphics
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .club_unique_id(i64::from(uid))
    });
    let shortlist_store = fm_store::shortlist::load_from(&fm_store::shortlist::data_path());
    let shortlist_count = shortlist_store.players(&inputs.career_key).len();

    Ok(DashboardDto {
        club_name: data.club_name,
        club_uid: data.club_uid,
        club_unique_id,
        manager_name: inputs.manager_name,
        in_game_date: data.in_game_date,
        next_match: data.next_match.map(|f| fixture_to_dto(f, state)),
        recent_results: data
            .recent_results
            .into_iter()
            .map(|f| fixture_to_dto(f, state))
            .collect(),
        finances: DashboardFinancesDto {
            month: data.latest_finance_month,
            balance: data.latest_balance,
            income: data.latest_income,
            expenditure: data.latest_expenditure,
            transfer_budget: inputs.transfer_budget,
            wage_budget: inputs.wage_budget,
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
        league_position: inputs.standing.position,
        league_name: inputs.standing.league_name,
        points: inputs.standing.points,
        played: inputs.standing.played,
        goal_difference: inputs.standing.goal_difference,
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

#[cfg(test)]
mod dashboard_extract_tests {
    use super::*;

    #[test]
    fn extract_budgets_reads_latest_finances_row() {
        let rows = vec![
            serde_json::json!({
                "club_uid": 1001,
                "transfer_budget_remaining": 15_000_000,
                "wage_budget_weekly": 1_250_000
            })
            .to_string(),
            serde_json::json!({
                "club_uid": 2002,
                "transfer_budget_remaining": 5_000_000,
                "wage_budget_weekly": 500_000
            })
            .to_string(),
        ];
        let (tb, wb) = extract_budgets_from_finances_rows(&rows, 1001);
        assert_eq!(tb, Some(15_000_000));
        assert_eq!(wb, Some(1_250_000));

        let (tb2, wb2) = extract_budgets_from_finances_rows(&rows, 9999);
        assert_eq!((tb2, wb2), (None, None));
    }

    #[test]
    fn extract_league_standing_reads_nested_overall_stats() {
        let rows = vec![serde_json::json!({
            "competition_id": 131,
            "rows": [
                {
                    "position": 1,
                    "club_uid": 1487,
                    "overall": { "played": 20, "points": 54, "goals_for": 48, "goals_against": 11 }
                },
                {
                    "position": 2,
                    "club_uid": 1488,
                    "overall": { "played": 20, "points": 49, "goals_for": 40, "goals_against": 15 }
                }
            ]
        })
        .to_string()];
        let mut comps = HashMap::new();
        comps.insert(131u64, "Primeira Liga".to_owned());

        let info = extract_league_standing(&rows, 1487, &comps);
        assert_eq!(info.league_name.as_deref(), Some("Primeira Liga"));
        assert_eq!(info.position, Some(1));
        assert_eq!(info.points, Some(54));
        assert_eq!(info.played, Some(20));
        assert_eq!(info.goal_difference, Some(37));
    }
}
