//! Tactics `Conselho` (Advice) dropdown reader & applier (#140 item 2).
//!
//! Live-verified on FM 27 (2026-12-07, `TacticalPlannerTool`):
//! Pressing the `SIDropdown` under `AdviceDropdownVisible` opens `FloatingElement` with four
//! language-independent anchor nodes under `AdviceOptionSwitch`:
//! - `TacticsEvaluation` -> opens `TacticsEvaluationCard`
//! - `StartingXI`        -> opens `SuggestedLine-upCard`
//! - `UpcomingMatch`     -> opens `StaffMeetingCard`
//! - `DataHub`           -> opens `Data Hub` (already read by `game_data_hub_read`)

use serde_json::{Value, json};

use crate::game::ui::{
    Element, find, not_confirmed, open_panels, pause, plain, press, shown, strip_markup, wait_for,
    wait_for_panel,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

const ADVICE_DROPDOWN_HOST: &str = "AdviceDropdownVisible";
const FLOATING_MENU: &str = "FloatingElement";
const TACTICS_EVAL_CARD: &str = "TacticsEvaluationCard";
const SUGGESTED_LINEUP_CARD: &str = "SuggestedLine-upCard";
const STAFF_MEETING_CARD: &str = "StaffMeetingCard";
const CLOSE_BUTTON: &str = "buttons-controls-pc-default";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AdviceSection {
    Evaluation,
    StartingXi,
    StaffMeeting,
    All,
}

impl AdviceSection {
    pub(crate) fn parse(raw: Option<&str>) -> Result<Self, ToolError> {
        let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(Self::All);
        };
        match s.to_lowercase().replace('-', "_").as_str() {
            "evaluation" | "tactics_evaluation" | "tactics" | "avaliacao" | "avaliação" => {
                Ok(Self::Evaluation)
            }
            "starting_xi" | "startingxi" | "lineup" | "suggested_lineup" | "seleccao"
            | "selecção" => Ok(Self::StartingXi),
            "staff_meeting" | "upcoming_match" | "upcoming" | "staff" | "proximo_jogo"
            | "próximo_jogo" => Ok(Self::StaffMeeting),
            "all" => Ok(Self::All),
            other => Err(ToolError::invalid(
                format!(
                    "game_tactics_advice_read: section must be one of \"evaluation\", \"starting_xi\", \"staff_meeting\", \"all\", not {other:?}"
                ),
                "Pass section as \"evaluation\", \"starting_xi\", \"staff_meeting\", or \"all\".",
            )),
        }
    }

    fn anchor(self) -> &'static str {
        match self {
            Self::Evaluation => "TacticsEvaluation",
            Self::StartingXi => "StartingXI",
            Self::StaffMeeting => "UpcomingMatch",
            Self::All => "TacticsEvaluation",
        }
    }

    fn panel(self) -> &'static str {
        match self {
            Self::Evaluation => TACTICS_EVAL_CARD,
            Self::StartingXi => SUGGESTED_LINEUP_CARD,
            Self::StaffMeeting => STAFF_MEETING_CARD,
            Self::All => TACTICS_EVAL_CARD,
        }
    }
}

/// Close an advice overlay card if it is open, leaving `TacticalPlannerTool` visible.
fn close_card(panel: &str) {
    if let Ok(Some(card)) =
        shown(json!({ "name": panel, "limit": 2 })).map(|v| v.into_iter().next())
        && let Ok(Some(btn)) = shown(json!({
            "name": CLOSE_BUTTON,
            "under": card.path,
            "limit": 3
        }))
        .map(|v| v.into_iter().next())
    {
        let _ = press(&btn);
        pause();
        return;
    }
    let _ = crate::game::bridge::open_tab(Some("TacticalPlannerTool"));
    pause();
}

/// Open one of the Tactics `Conselho` overlay cards via `AdviceDropdownVisible`.
fn open_advice_card(section: AdviceSection) -> Result<Element, ToolError> {
    let panel = section.panel();
    let step = "tactics_advice";
    if let Some(existing) = shown(json!({ "name": panel, "limit": 2 }))?
        .into_iter()
        .next()
    {
        return Ok(existing);
    }
    crate::game::tactics::open_tactics()?;
    let host = wait_for(step, "AdviceDropdownVisible on tactics screen", || {
        Ok(shown(json!({ "name": ADVICE_DROPDOWN_HOST, "limit": 3 }))?
            .into_iter()
            .next())
    })?;
    let dropdown = shown(json!({ "type": "SIDropdown", "under": host.path, "limit": 3 }))?
        .into_iter()
        .next()
        .ok_or_else(|| {
            not_confirmed(
                step,
                "Conselho SIDropdown not found under AdviceDropdownVisible",
            )
        })?;

    let open_floating = || -> Result<Option<Element>, ToolError> {
        Ok(find(json!({ "name": FLOATING_MENU, "limit": 5 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0))
    };
    let menu = if let Some(existing) = open_floating()? {
        existing
    } else {
        press(&dropdown)?;
        wait_for(step, "Conselho dropdown menu opening", open_floating)?
    };
    let anchor = section.anchor();
    let target = shown(json!({ "name": anchor, "under": menu.path, "limit": 3 }))?
        .into_iter()
        .next()
        .ok_or_else(|| {
            let _ = press(&dropdown);
            ToolError::new(
                Code::NotFound,
                Backend::GameBridge,
                format!("Conselho option {anchor:?} is not present in the dropdown"),
                "Retry from the Tactics screen when the club has an assistant manager.",
            )
        })?;
    press(&target)?;
    wait_for_panel(step, panel)?;
    pause();
    wait_for(step, &format!("{panel} root element"), || {
        Ok(shown(json!({ "name": panel, "limit": 2 }))?
            .into_iter()
            .next())
    })
}

/// Parse visible `SIText` lines of `TacticsEvaluationCard` into structured summary JSON.
pub(crate) fn parse_evaluation_texts(texts: &[String]) -> Value {
    let mut style = None;
    let mut formation = None;
    let mut items = Vec::new();
    for raw in texts {
        let s = strip_markup(raw).trim().to_string();
        if s.is_empty()
            || matches!(
                s.as_str(),
                "CPB" | "SPB" | "IP" | "OOP" | "TÁCTICAS" | "TACTICS"
            )
        {
            continue;
        }
        if formation.is_none()
            && s.chars().next().is_some_and(|c| c.is_ascii_digit())
            && s.contains('-')
        {
            formation = Some(s);
            continue;
        }
        if style.is_none()
            && s.len() <= 40
            && !s.contains('.')
            && !matches!(
                s.to_lowercase().as_str(),
                "prós" | "pros" | "contras" | "cons"
            )
        {
            style = Some(s.clone());
        }
        if !items.contains(&s) {
            items.push(s);
        }
    }
    json!({
        "panel": TACTICS_EVAL_CARD,
        "style": style,
        "formation": formation,
        "items": items,
    })
}

fn is_position_code(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() || t.len() > 14 {
        return false;
    }
    matches!(
        t,
        "GR" | "GK"
            | "MD"
            | "DM"
            | "D (D)"
            | "D (C)"
            | "D (E)"
            | "D (R)"
            | "D (L)"
            | "DA (D)"
            | "DA (E)"
            | "WB (R)"
            | "WB (L)"
            | "M (D)"
            | "M (C)"
            | "M (E)"
            | "M (R)"
            | "M (L)"
            | "MO (D)"
            | "MO (C)"
            | "MO (E)"
            | "AM (R)"
            | "AM (C)"
            | "AM (L)"
            | "PL (C)"
            | "ST (C)"
    )
}

/// Parse visible `SIText` lines of `SuggestedLine-upCard` into advisor, summary, and suggested XI.
pub(crate) fn parse_suggested_lineup_texts(texts: &[String]) -> Value {
    let cleaned: Vec<String> = texts
        .iter()
        .map(|t| strip_markup(t).trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let mut advisor = None;
    let mut summary = None;
    let mut apply_label = None;
    let mut players = Vec::new();

    let mut i = 0;
    while i < cleaned.len() {
        let cur = &cleaned[i];
        let low = cur.to_lowercase();
        if (low.starts_with("opinião de")
            || low.starts_with("opinion of")
            || low.starts_with("advice from"))
            && i + 1 < cleaned.len()
        {
            advisor = Some(cleaned[i + 1].clone());
            i += 2;
            continue;
        }
        if summary.is_none()
            && (low.contains("jogos nos próximos") || low.contains("games in the next"))
        {
            summary = Some(cur.clone());
            i += 1;
            continue;
        }
        if low.contains("plantel recomendado")
            || low.contains("recommended squad")
            || low.contains("use recommended")
        {
            apply_label = Some(cur.clone());
            i += 1;
            continue;
        }
        if is_position_code(cur) && i + 1 < cleaned.len() {
            let pos = cur.clone();
            let player = cleaned[i + 1].clone();
            let reason = cleaned
                .get(i + 2)
                .filter(|next| {
                    !is_position_code(next)
                        && next.len() > 6
                        && !next.chars().all(|c| c.is_ascii_digit())
                })
                .cloned();
            let step = if reason.is_some() { 3 } else { 2 };
            players.push(json!({
                "position": pos,
                "player": player,
                "reason": reason,
            }));
            i += step;
            continue;
        }
        i += 1;
    }

    json!({
        "panel": SUGGESTED_LINEUP_CARD,
        "advisor": advisor,
        "summary": summary,
        "players_count": players.len(),
        "players": players,
        "can_apply": apply_label.is_some(),
        "apply_label": apply_label,
    })
}

/// Parse visible `SIText` lines of `StaffMeetingCard` into tabs, advisor, counts, and advice items.
pub(crate) fn parse_staff_meeting_texts(texts: &[String]) -> Value {
    let cleaned: Vec<String> = texts
        .iter()
        .map(|t| strip_markup(t).trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let mut tabs = Vec::new();
    let mut actions_header = None;
    let mut observations_header = None;
    let mut can_apply_available = false;
    let mut can_confirm_all = false;
    let mut items = Vec::new();

    for s in &cleaned {
        let low = s.to_lowercase();
        if matches!(
            low.as_str(),
            "plantel"
                | "tácticas"
                | "recrutamento"
                | "treino"
                | "clube"
                | "squad"
                | "tactics"
                | "recruitment"
                | "training"
                | "club"
        ) {
            if !tabs.contains(s) {
                tabs.push(s.clone());
            }
            continue;
        }
        if low.starts_with("acções (") || low.starts_with("ações (") || low.starts_with("actions (")
        {
            actions_header = Some(s.clone());
            continue;
        }
        if low.starts_with("observações (") || low.starts_with("observations (") {
            observations_header = Some(s.clone());
            continue;
        }
        if low.contains("aplicar acções disponíveis")
            || low.contains("aplicar ações disponíveis")
            || low.contains("apply available actions")
        {
            can_apply_available = true;
            continue;
        }
        if low.contains("confirmar todos os conselhos") || low.contains("acknowledge all advice") {
            can_confirm_all = true;
            continue;
        }
        if s.len() >= 12 && !items.contains(s) {
            items.push(s.clone());
        }
    }

    json!({
        "panel": STAFF_MEETING_CARD,
        "tabs": tabs,
        "actions_header": actions_header,
        "observations_header": observations_header,
        "can_apply_available": can_apply_available,
        "can_confirm_all": can_confirm_all,
        "items": items,
    })
}

fn read_section(section: AdviceSection) -> Result<Value, ToolError> {
    let card = open_advice_card(section)?;
    let raw_texts: Vec<String> = shown(json!({
        "type": "SIText",
        "under": card.path,
        "limit": 140
    }))?
    .into_iter()
    .filter_map(|el| el.text)
    .collect();
    let parsed = match section {
        AdviceSection::Evaluation => parse_evaluation_texts(&raw_texts),
        AdviceSection::StartingXi => parse_suggested_lineup_texts(&raw_texts),
        AdviceSection::StaffMeeting => parse_staff_meeting_texts(&raw_texts),
        AdviceSection::All => unreachable!(),
    };
    close_card(section.panel());
    Ok(parsed)
}

/// The `game_tactics_advice_read` tool: read the Tactics `Conselho` dropdown cards
/// (`TacticsEvaluationCard`, `SuggestedLine-upCard`, `StaffMeetingCard`). Fog-of-war-safe.
pub fn tactics_advice_read(arguments: &Value) -> ToolResult {
    let section = AdviceSection::parse(arguments.get("section").and_then(Value::as_str))?;
    match section {
        AdviceSection::All => {
            let evaluation = read_section(AdviceSection::Evaluation)?;
            let starting_xi = read_section(AdviceSection::StartingXi)?;
            let staff_meeting = read_section(AdviceSection::StaffMeeting)?;
            Ok(json!({
                "fog_of_war_safe": true,
                "section": "all",
                "evaluation": evaluation,
                "starting_xi": starting_xi,
                "staff_meeting": staff_meeting,
            }))
        }
        single => {
            let data = read_section(single)?;
            Ok(json!({
                "fog_of_war_safe": true,
                "section": match single {
                    AdviceSection::Evaluation => "evaluation",
                    AdviceSection::StartingXi => "starting_xi",
                    AdviceSection::StaffMeeting => "staff_meeting",
                    AdviceSection::All => "all",
                },
                "data": data,
            }))
        }
    }
}

/// The `game_tactics_advice_apply` tool: apply the assistant's suggested starting XI on
/// `SuggestedLine-upCard` (`section: "starting_xi"`) or apply/acknowledge staff advice on
/// `StaffMeetingCard` (`section: "staff_meeting"`, `action: "apply_available" | "confirm_all"`).
pub fn tactics_advice_apply(arguments: &Value) -> ToolResult {
    let sec_raw = arguments
        .get("section")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("starting_xi");
    let section = match sec_raw.to_lowercase().replace('-', "_").as_str() {
        "starting_xi" | "startingxi" | "lineup" | "suggested_lineup" => AdviceSection::StartingXi,
        "staff_meeting" | "upcoming_match" | "staff" => AdviceSection::StaffMeeting,
        other => {
            return Err(ToolError::invalid(
                format!(
                    "game_tactics_advice_apply: section must be \"starting_xi\" or \"staff_meeting\", not {other:?}"
                ),
                "Pass section as \"starting_xi\" or \"staff_meeting\".",
            ));
        }
    };
    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_else(|| match section {
            AdviceSection::StartingXi => "apply_recommended".to_string(),
            AdviceSection::StaffMeeting => "apply_available".to_string(),
            _ => "apply_recommended".to_string(),
        });

    let card = open_advice_card(section)?;
    let texts = shown(json!({ "type": "SIText", "under": card.path, "limit": 140 }))?;
    let needle_match = |el: &Element| -> bool {
        let Some(s) = plain(el) else {
            return false;
        };
        let low = s.to_lowercase();
        match (section, action.as_str()) {
            (AdviceSection::StartingXi, _) => {
                low.contains("plantel recomendado")
                    || low.contains("recommended squad")
                    || low.contains("use recommended")
            }
            (AdviceSection::StaffMeeting, "confirm_all" | "acknowledge_all") => {
                low.contains("confirmar todos os conselhos")
                    || low.contains("acknowledge all advice")
            }
            (AdviceSection::StaffMeeting, _) => {
                low.contains("aplicar acções disponíveis")
                    || low.contains("aplicar ações disponíveis")
                    || low.contains("apply available actions")
            }
            _ => false,
        }
    };
    let Some(target) = texts.into_iter().find(needle_match) else {
        close_card(section.panel());
        return Err(ToolError::new(
            Code::NotFound,
            Backend::GameBridge,
            format!(
                "no actionable button for {action:?} is enabled on {}",
                section.panel()
            ),
            "Call game_tactics_advice_read first to see whether actions are available.",
        ));
    };
    let label = plain(&target).unwrap_or_default();
    press(&target)?;
    pause();
    let still_open = open_panels()?.iter().any(|p| p == section.panel());
    if still_open {
        close_card(section.panel());
    }
    Ok(json!({
        "applied": true,
        "section": match section {
            AdviceSection::StartingXi => "starting_xi",
            AdviceSection::StaffMeeting => "staff_meeting",
            _ => "unknown",
        },
        "action": action,
        "pressed": label,
        "panel": section.panel(),
    }))
}

const TEAM_SELECTION: &str = "FullScreenTeamSelection";
const RULES_TOGGLE: &str = "RulesVisibilityToggle";
const COLLAPSED_RULES: &str = "CollapsedRules";
const EXPANDED_RULES: &str = "ExpandedRules";
const EXPAND_RULES_BUTTON: &str = "expandButton";
const COLLAPSE_RULES_BUTTON: &str = "collapseButton";

/// Parse visible `SIText` elements under `ExpandedRules` into `(header, rules)`.
pub(crate) fn parse_match_rules_texts(texts: &[Element]) -> (Option<String>, Vec<String>) {
    let mut header = None;
    let mut rules = Vec::new();
    for el in texts {
        if !el.shown || el.under(COLLAPSE_RULES_BUTTON) || el.under("CollapseRules") {
            continue;
        }
        let Some(cleaned) = plain(el) else {
            continue;
        };
        if cleaned.is_empty() {
            continue;
        }
        if el.name.as_deref() == Some("text") && header.is_none() {
            header = Some(cleaned);
        } else if !rules.contains(&cleaned) {
            rules.push(cleaned);
        }
    }
    (header, rules)
}

/// The `game_match_rules_read` tool (#140 item 3): read the competition's matchday squad rules
/// (`Regras - <Competition>` / `Sem Regras de Jogo`) from `FullScreenTeamSelection`'s
/// `RulesVisibilityToggle` (`CollapsedRules` -> `expandButton` -> `ExpandedRules`), collapsing
/// it back cleanly when expanded by this call. Fog-of-war-safe read-only tool.
pub fn match_rules_read(_arguments: &Value) -> ToolResult {
    const STEP: &str = "match_rules_read";
    if !open_panels()?.iter().any(|p| p == TEAM_SELECTION) {
        crate::game::bridge::open_tab(Some(TEAM_SELECTION))?;
        wait_for_panel(STEP, TEAM_SELECTION)?;
        pause();
    }
    let Some(toggle) = shown(json!({ "name": RULES_TOGGLE, "limit": 3 }))?
        .into_iter()
        .next()
    else {
        // Competition with no matchday rules (e.g. a friendly) shows a static notice in hasRulesSwitch.
        let fallback_header = shown(json!({ "name": "hasRulesSwitch", "limit": 3 }))?
            .into_iter()
            .next()
            .and_then(|sw| {
                shown(json!({ "type": "SIText", "under": sw.path, "limit": 6 }))
                    .ok()
                    .and_then(|tx| tx.into_iter().find_map(|el| plain(&el)))
            });
        return Ok(json!({
            "fog_of_war_safe": true,
            "has_rules": false,
            "header": fallback_header,
            "rules_count": 0,
            "rules": [],
        }));
    };

    let mut we_expanded = false;
    let expanded = if let Some(existing) = shown(json!({
        "name": EXPANDED_RULES,
        "under": toggle.path,
        "limit": 3
    }))?
    .into_iter()
    .next()
    {
        existing
    } else if let Some(expand_btn) = shown(json!({
        "name": EXPAND_RULES_BUTTON,
        "under": toggle.path,
        "limit": 3
    }))?
    .into_iter()
    .next()
    {
        press(&expand_btn)?;
        we_expanded = true;
        wait_for(
            STEP,
            "ExpandedRules opening on FullScreenTeamSelection",
            || {
                Ok(shown(json!({
                    "name": EXPANDED_RULES,
                    "under": toggle.path,
                    "limit": 3
                }))?
                .into_iter()
                .next())
            },
        )?
    } else {
        let collapsed_header = shown(json!({
            "name": COLLAPSED_RULES,
            "under": toggle.path,
            "limit": 2
        }))?
        .into_iter()
        .next()
        .and_then(|c| {
            shown(json!({ "type": "SIText", "under": c.path, "limit": 5 }))
                .ok()
                .and_then(|tx| tx.into_iter().find_map(|el| plain(&el)))
        });
        return Ok(json!({
            "fog_of_war_safe": true,
            "has_rules": false,
            "header": collapsed_header,
            "rules_count": 0,
            "rules": [],
        }));
    };

    let texts = shown(json!({ "type": "SIText", "under": expanded.path, "limit": 60 }))?;
    let (header, rules) = parse_match_rules_texts(&texts);

    if we_expanded
        && let Ok(Some(collapse_btn)) = shown(json!({
            "name": COLLAPSE_RULES_BUTTON,
            "under": expanded.path,
            "limit": 3
        }))
        .map(|v| v.into_iter().next())
    {
        let _ = press(&collapse_btn);
        pause();
    }

    Ok(json!({
        "fog_of_war_safe": true,
        "has_rules": !rules.is_empty(),
        "header": header,
        "rules_count": rules.len(),
        "rules": rules,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_advice_section_variants() {
        assert_eq!(AdviceSection::parse(None).unwrap(), AdviceSection::All);
        assert_eq!(
            AdviceSection::parse(Some("evaluation")).unwrap(),
            AdviceSection::Evaluation
        );
        assert_eq!(
            AdviceSection::parse(Some("starting_xi")).unwrap(),
            AdviceSection::StartingXi
        );
        assert_eq!(
            AdviceSection::parse(Some("staff_meeting")).unwrap(),
            AdviceSection::StaffMeeting
        );
        assert_eq!(
            AdviceSection::parse(Some("upcoming_match")).unwrap(),
            AdviceSection::StaffMeeting
        );
        assert_eq!(
            AdviceSection::parse(Some("bogus")).unwrap_err().code,
            Code::InvalidArgument
        );
    }

    #[test]
    fn parse_evaluation_extracts_style_formation_and_items() {
        let raw: Vec<String> = vec![
            "CPB",
            "SPB",
            "Contras",
            "Não há nenhum conselho disponível nesta altura",
            "Controlo da Posse de Bola",
            "4-1-2-3 MD Com Extremos",
            "TÁCTICAS",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let out = parse_evaluation_texts(&raw);
        assert_eq!(out["formation"], json!("4-1-2-3 MD Com Extremos"));
        assert_eq!(out["style"], json!("Controlo da Posse de Bola"));
        assert!(
            out["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v.as_str().unwrap().contains("Não há nenhum conselho"))
        );
    }

    #[test]
    fn parse_suggested_lineup_extracts_advisor_players_and_apply_button() {
        let raw: Vec<String> = vec![
            "Opinião de:",
            "João Coimbra (Treinador Adjunto Principal/Ofensivo)",
            "3 jogos nos próximos 0 dias",
            "GR",
            "<color=\"#FFFFFF\">Jakob Odehnal</color>",
            "Tem a moral alta e está bem animado.",
            "D (C)",
            "<color=\"#FFFFFF\">Diego Coxi</color>",
            "Tem-se saído bem nos treinos ultimamente.",
            "Pedir para usar plantel recomendado",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let out = parse_suggested_lineup_texts(&raw);
        assert_eq!(
            out["advisor"],
            json!("João Coimbra (Treinador Adjunto Principal/Ofensivo)")
        );
        assert_eq!(out["players_count"], json!(2));
        assert_eq!(out["players"][0]["position"], json!("GR"));
        assert_eq!(out["players"][0]["player"], json!("Jakob Odehnal"));
        assert_eq!(out["players"][1]["player"], json!("Diego Coxi"));
        assert_eq!(out["can_apply"], json!(true));
    }

    #[test]
    fn parse_staff_meeting_extracts_tabs_counts_and_actions() {
        let raw: Vec<String> = vec![
            "Plantel",
            "Tácticas",
            "Recrutamento",
            "Treino",
            "Clube",
            "Aplicar Acções Disponíveis",
            "Confirmar todos os conselhos",
            "Acções (2)",
            "Observações (6)",
            "Ambiente no Clube (1)",
            "Só queria dizer que Edney tem jogado bastante bem ultimamente.",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let out = parse_staff_meeting_texts(&raw);
        assert_eq!(out["tabs"].as_array().unwrap().len(), 5);
        assert_eq!(out["actions_header"], json!("Acções (2)"));
        assert_eq!(out["observations_header"], json!("Observações (6)"));
        assert_eq!(out["can_apply_available"], json!(true));
        assert_eq!(out["can_confirm_all"], json!(true));
    }

    #[test]
    fn parse_match_rules_extracts_header_and_rules_and_skips_collapse_button() {
        let els = vec![
            Element::parse(&json!({
                "path": "0/1",
                "name": "text",
                "shown": true,
                "text": "Regras - <color=\"#FFFFFF\"><link=\"0\">Liga Portugal</link></color>",
                "ancestors": ["ExpandedRules", "RulesVisibilityToggle"]
            })),
            Element::parse(&json!({
                "path": "0/2",
                "name": null,
                "shown": true,
                "text": "Ocultar",
                "ancestors": ["collapseButton", "CollapseRules", "ExpandedRules"]
            })),
            Element::parse(&json!({
                "path": "0/3",
                "name": null,
                "shown": true,
                "text": "Apenas podem jogar jogadores inscritos nesta competição.",
                "ancestors": ["View", "unity-content-container"]
            })),
        ];
        let (header, rules) = parse_match_rules_texts(&els);
        assert_eq!(header.as_deref(), Some("Regras - Liga Portugal"));
        assert_eq!(
            rules,
            vec!["Apenas podem jogar jogadores inscritos nesta competição.".to_string()]
        );
    }
}
