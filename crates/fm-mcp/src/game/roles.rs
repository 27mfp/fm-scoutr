//! Tactical roles, composed in Rust over the bridge primitives (ADR 0011).
//!
//! A pitch slot plays one **tactical role** in each **phase** (`GLOSSARY.md`). The game stores each
//! as a single bit of a flags enum, which `squad_read` reports as the slot's `IPRole` and `OOPRole`
//! entries. On an empty pitch the native lineup’s position records carry the same role flags. Changing one goes through the team selection table: its
//! "Função CPB" and "Função SPB" cells open the role edit card, whose radios set the role at once,
//! with no game event to send. A change counts as done only when `squad_read` shows it.
//!
//! The enum constants come from the interop assembly `BepInEx/interop/FM.UI.dll`
//! (`docs/game/README.md`, "Tactical roles"); the Portuguese labels from the live sweep in
//! `docs/plans/008-tactical-roles.md`.

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::ui::{self, Element};
use crate::reply::{Backend, Code, ToolError, ToolResult};

/// The team selection screen, as `game_state` lists it.
const TEAM_SELECTION: &str = "FullScreenTeamSelection";
/// The role edit card a role cell opens.
const CARD: &str = "PlayerInstructionRoleEditCard";

/// Selection indexes 0–10 are the pitch.
const PITCH_SLOTS: i64 = 11;

const OPEN_SELECTION: &str = "Open FullScreenTeamSelection with game_open_panel, then retry.";

/// The two halves of a tactical role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    InPossession,
    OutOfPossession,
}

impl Phase {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "in_possession" => Some(Self::InPossession),
            "out_of_possession" => Some(Self::OutOfPossession),
            _ => None,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::InPossession => "in_possession",
            Self::OutOfPossession => "out_of_possession",
        }
    }

    /// The `squad_read` entry that carries the role.
    fn entry(self) -> &'static str {
        match self {
            Self::InPossession => "IPRole",
            Self::OutOfPossession => "OOPRole",
        }
    }

    fn roles(self) -> &'static [(&'static str, u64)] {
        match self {
            Self::InPossession => IN_POSSESSION,
            Self::OutOfPossession => OUT_OF_POSSESSION,
        }
    }

    /// The cell's place in its table row: the "Função CPB" column comes first.
    fn column(self) -> usize {
        match self {
            Self::InPossession => 0,
            Self::OutOfPossession => 1,
        }
    }

    /// The card's header in the Portuguese game; [`crate::game::labels::is_label`] reads it in any language.
    fn header(self) -> &'static str {
        match self {
            Self::InPossession => "Função com posse de bola",
            Self::OutOfPossession => "Função sem posse de bola",
        }
    }

    fn other(self) -> Self {
        match self {
            Self::InPossession => Self::OutOfPossession,
            Self::OutOfPossession => Self::InPossession,
        }
    }
}

/// Who a role applies to: every player in the slot's position, or only the slot's player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Position,
    Player,
}

impl Scope {
    fn key(self) -> &'static str {
        match self {
            Self::Position => "position",
            Self::Player => "player",
        }
    }

    /// The card's button for this scope.
    fn button(self) -> &'static str {
        match self {
            Self::Position => "PositionButton",
            Self::Player => "PersonalisedButton",
        }
    }

    /// The sentence the card shows while this scope is chosen.
    fn label(self) -> &'static str {
        match self {
            Self::Position => "all-players-label",
            Self::Player => "personalised-label",
        }
    }
}

// Generated from FM.UI.dll's enum constants (`docs/game/README.md`, "Tactical roles"): every
// single-bit role, without the zero NoRole and the duty bits.
/// `FM.UI.InPossessionRole`: 50 roles, by value.
const IN_POSSESSION: &[(&str, u64)] = &[
    ("Goalkeeper", 1),
    ("CentreBack", 2),
    ("FullBack", 4),
    ("WingBack", 8),
    ("DefensiveMidfielder", 16),
    ("CentralMidfielder", 32),
    ("WideMidfielder", 64),
    ("Winger", 128),
    ("AttackingMidfielder", 512),
    ("DeepLyingForward", 1024),
    ("CentreForward", 2048),
    ("BallPlayingGoalkeeper", 4096),
    ("AdvancedCentreBack", 16384),
    ("DeepLyingPlaymaker", 32768),
    ("BoxToBoxMidfielder", 65536),
    ("AdvancedPlaymaker", 131072),
    ("TargetForward", 262144),
    ("Poacher", 524288),
    ("CompleteForward", 1048576),
    ("BallPlayingCentreBack", 16777216),
    ("InsideForward", 134217728),
    ("BallWinningMidfielder", 268435456),
    ("NoNonsenseCentreBack", 536870912),
    ("DefensiveWinger", 1073741824),
    ("ChannelForward", 2147483648),
    ("FreeRole", 4294967296),
    ("Anchor", 8589934592),
    ("HalfBack", 34359738368),
    ("NoNonsenseFullBack", 68719476736),
    ("Enganche", 137438953472),
    ("AdvancedWingBack", 274877906944),
    ("Regista", 549755813888),
    ("FalseNine", 1099511627776),
    ("SecondStriker", 2199023255552),
    ("WideTargetForward", 4398046511104),
    ("PlaymakingWinger", 8796093022208),
    ("InsideWingBack", 17592186044416),
    ("WideForward", 35184372088832),
    ("BoxToBoxPlaymaker", 70368744177664),
    ("Mezzala", 140737488355328),
    ("WideCentralMidfielder", 281474976710656),
    ("InsideWinger", 562949953421312),
    ("SegundoVolante", 1125899906842624),
    ("WideCentreBack", 2251799813685248),
    ("InsideFullBack", 4503599627370496),
    ("NoNonsenseGoalkeeper", 9007199254740992),
    ("OverlappingCentreBack", 18014398509481984),
    ("PlaymakingWingBack", 36028797018963968),
    ("ChannelMidfielder", 72057594037927936),
    ("MidfieldPlaymaker", 144115188075855872),
];
/// `FM.UI.OutOfPossessionRole`: 39 roles, by value.
const OUT_OF_POSSESSION: &[(&str, u64)] = &[
    ("OPGoalkeeper", 1),
    ("OPSweeperKeeper", 2),
    ("OPLineKeeper", 4),
    ("OPCentreBack", 8),
    ("OPStoppingCentreBack", 16),
    ("OPCoveringCentreBack", 32),
    ("OPWideCentreBack", 64),
    ("OPStoppingWideCentreBack", 128),
    ("OPCoveringWideCentreBack", 256),
    ("OPFullBack", 512),
    ("OPPressingFullBack", 1024),
    ("OPHoldingFullBack", 2048),
    ("OPWingBack", 4096),
    ("OPPressingWingBack", 8192),
    ("OPHoldingWingBack", 16384),
    ("OPDefensiveMidfielder", 32768),
    ("OPDroppingDefensiveMidfielder", 65536),
    ("OPPressingDefensiveMidfielder", 131072),
    ("OPScreeningDefensiveMidfielder", 262144),
    ("OPWideCoverDefensiveMidfielder", 524288),
    ("OPCentralMidfielder", 1048576),
    ("OPPressingCentralMidfielder", 134217728),
    ("OPScreeningCentralMidfielder", 268435456),
    ("OPWideCoverCentralMidfielder", 536870912),
    ("OPAttackingMidfielder", 1073741824),
    ("OPTrackingAttackingMidfielder", 2147483648),
    ("OPCentralOutletAttackingMidfielder", 4294967296),
    ("OPSplittingOutletAttackingMidfielder", 8589934592),
    ("OPWideMidfielder", 34359738368),
    ("OPTrackingWideMidfielder", 68719476736),
    ("OPWideOutletWideMidfielder", 137438953472),
    ("OPWinger", 274877906944),
    ("OPTrackingWinger", 549755813888),
    ("OPInsideOutletWinger", 1099511627776),
    ("OPWideOutletWinger", 2199023255552),
    ("OPCentreForward", 4398046511104),
    ("OPTrackingCentreForward", 8796093022208),
    ("OPCentralOutletCentreForward", 17592186044416),
    ("OPSplittingOutletCentreForward", 35184372088832),
];

/// The Portuguese card labels and the enum names they stand for, as the live sweep paired them
/// (`docs/plans/008-tactical-roles.md`).
const PORTUGUESE: &[(Phase, &str, &str)] = &[
    (
        Phase::InPossession,
        "Central Projetado",
        "AdvancedCentreBack",
    ),
    (
        Phase::InPossession,
        "Construtor De Jogo Avançado",
        "AdvancedPlaymaker",
    ),
    (Phase::InPossession, "Médio Ofensivo", "AttackingMidfielder"),
    (
        Phase::InPossession,
        "Central De Construção",
        "BallPlayingCentreBack",
    ),
    (
        Phase::InPossession,
        "Guarda-Redes De Construção",
        "BallPlayingGoalkeeper",
    ),
    (Phase::InPossession, "Médio Centro", "CentralMidfielder"),
    (Phase::InPossession, "Defesa Central", "CentreBack"),
    (Phase::InPossession, "Avançado", "CentreForward"),
    (
        Phase::InPossession,
        "Avançado Ataca-Espaços",
        "ChannelForward",
    ),
    (
        Phase::InPossession,
        "Médio Entrelinhas",
        "ChannelMidfielder",
    ),
    (Phase::InPossession, "Avançado Recuado", "DeepLyingForward"),
    (
        Phase::InPossession,
        "Construtor De Jogo Recuado",
        "DeepLyingPlaymaker",
    ),
    (
        Phase::InPossession,
        "Médio Defensivo",
        "DefensiveMidfielder",
    ),
    (Phase::InPossession, "Falso Nove", "FalseNine"),
    (
        Phase::InPossession,
        "Médio Área-A-Área",
        "BoxToBoxMidfielder",
    ),
    (
        Phase::InPossession,
        "Construtor De Jogo Área-A-Área",
        "BoxToBoxPlaymaker",
    ),
    (Phase::InPossession, "Criador Livre", "FreeRole"),
    (Phase::InPossession, "Central Aberto", "WideCentreBack"),
    (
        Phase::InPossession,
        "Central De Projecção Ofensiva",
        "OverlappingCentreBack",
    ),
    (Phase::InPossession, "Ala Projetado", "AdvancedWingBack"),
    (Phase::OutOfPossession, "Central Aberto", "OPWideCentreBack"),
    (
        Phase::OutOfPossession,
        "Central Aberto De Antecipação",
        "OPStoppingWideCentreBack",
    ),
    (
        Phase::OutOfPossession,
        "Central Aberto De Cobertura",
        "OPCoveringWideCentreBack",
    ),
    (Phase::OutOfPossession, "Ala", "OPWingBack"),
    (
        Phase::OutOfPossession,
        "Ala Trabalhador",
        "OPPressingWingBack",
    ),
    (
        Phase::OutOfPossession,
        "Ala De Contenção",
        "OPHoldingWingBack",
    ),
    (Phase::InPossession, "Segundo Avançado", "SecondStriker"),
    (
        Phase::OutOfPossession,
        "Médio Defensivo Trabalhador",
        "OPPressingDefensiveMidfielder",
    ),
    (
        Phase::OutOfPossession,
        "Médio Defensivo De Cobertura Lateral",
        "OPWideCoverDefensiveMidfielder",
    ),
    (Phase::OutOfPossession, "Médio Ala", "OPWideMidfielder"),
    (
        Phase::OutOfPossession,
        "Médio Ala Esforçado",
        "OPTrackingWideMidfielder",
    ),
    (
        Phase::OutOfPossession,
        "Médio Ala De Transição",
        "OPWideOutletWideMidfielder",
    ),
    (
        Phase::OutOfPossession,
        "Avançado De Desmarcação",
        "OPSplittingOutletCentreForward",
    ),
    (Phase::InPossession, "Defesa Lateral", "FullBack"),
    (Phase::InPossession, "Guarda-Redes", "Goalkeeper"),
    (Phase::InPossession, "Pivô", "HalfBack"),
    (Phase::InPossession, "Avançado Interior", "InsideForward"),
    (Phase::InPossession, "Lateral Invertido", "InsideFullBack"),
    (Phase::InPossession, "Ala Invertido", "InsideWingBack"),
    (
        Phase::InPossession,
        "Extremo De Apoio Interior",
        "InsideWinger",
    ),
    (
        Phase::InPossession,
        "Médio De Construção",
        "MidfieldPlaymaker",
    ),
    (
        Phase::InPossession,
        "Central Pragmático",
        "NoNonsenseCentreBack",
    ),
    (
        Phase::InPossession,
        "Guarda-Redes Pragmático",
        "NoNonsenseGoalkeeper",
    ),
    (
        Phase::InPossession,
        "Ala De Construção",
        "PlaymakingWingBack",
    ),
    (
        Phase::InPossession,
        "Construtor De Jogo Aberto",
        "PlaymakingWinger",
    ),
    (Phase::InPossession, "Avançado De Área", "Poacher"),
    (
        Phase::InPossession,
        "Avançado De Referência",
        "TargetForward",
    ),
    (
        Phase::InPossession,
        "Médio Centro Aberto",
        "WideCentralMidfielder",
    ),
    (Phase::InPossession, "Avançado Aberto", "WideForward"),
    (Phase::InPossession, "Ala", "WingBack"),
    (Phase::InPossession, "Extremo", "Winger"),
    (
        Phase::OutOfPossession,
        "Médio Centro",
        "OPCentralMidfielder",
    ),
    (
        Phase::OutOfPossession,
        "Avançado De Ligação",
        "OPCentralOutletCentreForward",
    ),
    (Phase::OutOfPossession, "Defesa Central", "OPCentreBack"),
    (Phase::OutOfPossession, "Avançado", "OPCentreForward"),
    (
        Phase::OutOfPossession,
        "Central De Cobertura",
        "OPCoveringCentreBack",
    ),
    (
        Phase::OutOfPossession,
        "Médio Defensivo",
        "OPDefensiveMidfielder",
    ),
    (
        Phase::OutOfPossession,
        "Médio Defensivo Recuado",
        "OPDroppingDefensiveMidfielder",
    ),
    (Phase::OutOfPossession, "Defesa Lateral", "OPFullBack"),
    (Phase::OutOfPossession, "Guarda-Redes", "OPGoalkeeper"),
    (
        Phase::OutOfPossession,
        "Lateral De Contenção",
        "OPHoldingFullBack",
    ),
    (
        Phase::OutOfPossession,
        "Extremo Invertido De Transição",
        "OPInsideOutletWinger",
    ),
    (Phase::OutOfPossession, "Guarda-Redes Fixo", "OPLineKeeper"),
    (
        Phase::OutOfPossession,
        "Médio Trabalhador",
        "OPPressingCentralMidfielder",
    ),
    (
        Phase::OutOfPossession,
        "Lateral Trabalhador",
        "OPPressingFullBack",
    ),
    (
        Phase::OutOfPossession,
        "Médio De Proteção",
        "OPScreeningCentralMidfielder",
    ),
    (
        Phase::OutOfPossession,
        "Médio Defensivo De Proteção",
        "OPScreeningDefensiveMidfielder",
    ),
    (
        Phase::OutOfPossession,
        "Central De Antecipação",
        "OPStoppingCentreBack",
    ),
    (
        Phase::OutOfPossession,
        "Guarda-Redes Líbero",
        "OPSweeperKeeper",
    ),
    (
        Phase::OutOfPossession,
        "Avançado Esforçado",
        "OPTrackingCentreForward",
    ),
    (
        Phase::OutOfPossession,
        "Extremo Esforçado",
        "OPTrackingWinger",
    ),
    (
        Phase::OutOfPossession,
        "Médio De Cobertura Lateral",
        "OPWideCoverCentralMidfielder",
    ),
    (
        Phase::OutOfPossession,
        "Extremo De Transição",
        "OPWideOutletWinger",
    ),
    (Phase::OutOfPossession, "Extremo", "OPWinger"),
];

/// The enum name of a role value, or `None` for zero, a duty bit or a bit this table lacks.
pub(crate) fn decode(phase: Phase, value: u64) -> Option<&'static str> {
    phase
        .roles()
        .iter()
        .find(|(_, bit)| *bit == value)
        .map(|(name, _)| *name)
}

fn role_json(phase: Phase, value: Option<u64>) -> Value {
    json!({"role": value.and_then(|value| decode(phase, value)), "value": value})
}

/// A label folded for matching: lower case, without accents, single spaces.
fn fold(text: &str) -> String {
    let lower = ui::strip_markup(text).to_lowercase();
    let plain: String = lower
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            other => other,
        })
        .collect();
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The enum name a Portuguese card label stands for.
fn portuguese(phase: Phase, label: &str) -> Option<&'static str> {
    let label = fold(label);
    PORTUGUESE
        .iter()
        .find(|(of, text, _)| *of == phase && fold(text) == label)
        .map(|(_, _, name)| *name)
}

/// One pitch slot as `squad_read` reports it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Slot {
    pub(crate) index: i64,
    person: String,
    player_index: Option<i64>,
    in_possession: Option<u64>,
    out_of_possession: Option<u64>,
    /// The slot's tactical position, a `PositionMask` value (`squad_read`'s `Position`).
    pub(crate) position: Option<u64>,
}

impl Slot {
    fn role(&self, phase: Phase) -> Option<u64> {
        match phase {
            Phase::InPossession => self.in_possession,
            Phase::OutOfPossession => self.out_of_possession,
        }
    }
}

/// The pitch slots the team selection has bound, by selection index.
fn pitch() -> Result<Vec<Slot>, ToolError> {
    let reply = bridge::people(None).map_err(|error| {
        if error.code == Code::BackendError {
            error.next(OPEN_SELECTION)
        } else {
            error
        }
    })?;
    Ok(slots_in(&reply))
}

/// The pitch slots in a `squad_read` reply, by selection index.
pub(crate) fn slots_in(reply: &Value) -> Vec<Slot> {
    let mut slots: Vec<Slot> = reply["people"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let index = row["selection_index"]
                .as_i64()
                .filter(|index| (0..PITCH_SLOTS).contains(index))?;
            let entry = |phase: Phase| row["entries"][phase.entry()].as_str()?.parse().ok();
            let in_possession = entry(Phase::InPossession);
            let out_of_possession = entry(Phase::OutOfPossession);
            // A record with an index but no role is not the team selection's.
            if in_possession.is_none() && out_of_possession.is_none() {
                return None;
            }
            Some(Slot {
                index,
                person: row["person"].as_str()?.to_string(),
                player_index: row["player_index"].as_i64(),
                in_possession,
                out_of_possession,
                position: row["entries"]["Position"]
                    .as_str()
                    .and_then(|text| text.parse().ok()),
            })
        })
        .collect();
    slots.sort_by_key(|slot| slot.index);
    slots
}

fn no_selection() -> ToolError {
    ToolError::new(
        Code::PreconditionFailed,
        Backend::GameBridge,
        "no screen has bound a team selection: squad_read found no pitch slot with a role",
        OPEN_SELECTION,
    )
}

fn role_row(
    index: i64,
    person: Option<&str>,
    player_index: Option<i64>,
    ip: Option<u64>,
    oop: Option<u64>,
) -> Value {
    json!({
        "slot": index,
        "person": person,
        "player_index": player_index,
        "in_possession": role_json(Phase::InPossession, ip),
        "out_of_possession": role_json(Phase::OutOfPossession, oop),
    })
}

/// The pitch bindings describe a position even if it has no occupant. Their binding names are
/// not team selection indexes: use TeamSelectionIndex, never the slot name or iteration order.
fn bound_pitch_roles(reply: &Value) -> ToolResult {
    let pitch = &reply["pitch"];
    let absent = || {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "neither squad_read nor lineup_read found a bound pitch slot with a role",
            OPEN_SELECTION,
        )
    };
    if pitch["source"] != "tactic-positions2" {
        return Err(absent());
    }
    let slots = pitch["slots"].as_array().ok_or_else(absent)?;
    let mut seen = std::collections::BTreeSet::new();
    let mut rows = std::collections::BTreeMap::new();
    for slot in slots {
        let numbers = &slot["numbers"];
        let int = |key: &str| {
            numbers[key]
                .as_i64()
                .or_else(|| numbers[key].as_str()?.parse().ok())
        };
        let Some(index) =
            int("TeamSelectionIndex").filter(|index| (0..PITCH_SLOTS).contains(index))
        else {
            continue;
        };
        if !seen.insert(index) {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!(
                    "lineup_read reports more than one pitch record for selection index {index}"
                ),
                OPEN_SELECTION,
            ));
        }
        let role = |phase: Phase| {
            let n = &numbers[phase.entry()];
            n.as_u64().or_else(|| n.as_str()?.parse().ok())
        };
        let (ip, oop) = (role(Phase::InPossession), role(Phase::OutOfPossession));
        if ip.is_none() && oop.is_none() {
            continue;
        }
        let raw_player = int("PlayerIndex");
        let empty = slot["empty"] == true || raw_player.is_some_and(|n| n < 0);
        let person = if empty {
            None
        } else {
            slot["player"].as_str().filter(|name| !name.is_empty())
        };
        let player_index = raw_player.filter(|n| *n >= 0 && !empty);
        rows.insert(index, role_row(index, person, player_index, ip, oop));
    }
    if rows.is_empty() {
        return Err(absent());
    }
    Ok(
        json!({"complete":rows.len()==PITCH_SLOTS as usize,"slots":rows.into_values().collect::<Vec<_>>()}),
    )
}

/// The `game_roles_read` tool: every pitch slot's role in both phases. The read-only fallback
/// is intentionally not used by role edits: unoccupied positions cannot open a player's card.
pub fn roles_read(_: &Value) -> ToolResult {
    let slots = pitch()?;
    if slots.is_empty() {
        return bound_pitch_roles(&bridge::lineup_read()?);
    }
    let rows: Vec<Value> = slots
        .iter()
        .map(|slot| {
            role_row(
                slot.index,
                Some(&slot.person),
                slot.player_index,
                slot.in_possession,
                slot.out_of_possession,
            )
        })
        .collect();
    Ok(json!({"slots":rows,"complete":slots.len()==PITCH_SLOTS as usize}))
}

/// Read the pitch until `done` holds, or give up after `READ_BACK_TRIES`.
fn read_back(done: impl Fn(&[Slot]) -> bool) -> Result<(bool, Vec<Slot>), ToolError> {
    crate::game::ui::read_until(
        crate::game::ui::READ_BACK_TRIES,
        pitch,
        |slots: &Vec<Slot>| done(slots),
    )
}

fn role_of(slots: &[Slot], index: i64, phase: Phase) -> Option<u64> {
    slots
        .iter()
        .find(|slot| slot.index == index)
        .and_then(|slot| slot.role(phase))
}

/// Every slot and phase whose role differs between `before` and `after`, except `skip`.
fn changes(before: &[Slot], after: &[Slot], skip: (i64, Phase)) -> Vec<Value> {
    let mut changed = Vec::new();
    for slot in after {
        for phase in [Phase::InPossession, Phase::OutOfPossession] {
            if (slot.index, phase) == skip {
                continue;
            }
            let was = role_of(before, slot.index, phase);
            if was != slot.role(phase) {
                changed.push(json!({
                    "slot": slot.index,
                    "phase": phase.key(),
                    "before": role_json(phase, was),
                    "after": role_json(phase, slot.role(phase)),
                }));
            }
        }
    }
    changed
}

/// The role cell of `slot` for `phase` in the team selection table.
///
/// `ui_find` from the document root stops 64 levels down, above the table's cells, so the search
/// starts at the table. Its first eleven rows hold the pitch slots in [`table_row`] order, each with
/// the "Função CPB" and the "Função SPB" cell (live, 2026-12-02); bench rows have none.
fn role_cell(slots: &[Slot], slot: i64, phase: Phase) -> Result<Element, ToolError> {
    let step = "find the role cell";
    let row = table_row(slots, slot).ok_or_else(|| {
        ui::not_confirmed(
            step,
            format!("slot {slot}'s position does not place it in the player table"),
        )
        .with_details(json!({
            "step": step,
            "positions": slots.iter().map(|slot| json!({"slot": slot.index, "position": slot.position})).collect::<Vec<_>>(),
        }))
    })?;
    let table = ui::shown(json!({"name": "Table"}))?
        .into_iter()
        .find(|table| table.under("TableLayout"))
        .ok_or_else(|| {
            ui::not_confirmed(step, "the team selection shows no player table")
                .next("Open FullScreenTeamSelection with game_open_panel on its player table, then retry.")
        })?;
    let cells: Vec<Element> = ui::shown(json!({"type": "SIButton", "under": table.path}))?
        .into_iter()
        .filter(|cell| {
            cell.ancestors
                .starts_with(&CELL_ANCESTORS.map(String::from))
        })
        .collect();
    if cells.len() != 2 * PITCH_SLOTS as usize {
        return Err(ui::not_confirmed(
            step,
            format!(
                "the player table shows {} role cells, not one per phase for each of the {PITCH_SLOTS} pitch slots",
                cells.len()
            ),
        ));
    }
    Ok(cells[2 * row + phase.column()].clone())
}

/// Where a tactical position sorts in the player table: by band from the goalkeeper up, then right
/// to left; of two or three slots in one central position, the right-sided (`2^21`) first, then the
/// plain one, then the left-sided (`2^20`).
///
/// The `PositionMask` names come from the game's metadata; the values are the ones `squad_read`
/// reported for the 4-3-3, 4-2-3-1 and 5-2-3 tactics, whose tables sorted this way (live,
/// 2026-12-02). The wide strikers' values are inferred from the declaration order.
fn table_key(position: u64) -> Option<(u8, u8)> {
    const LEFT_SIDED: u64 = 1 << 20;
    const RIGHT_SIDED: u64 = 1 << 21;
    let side = match position & (LEFT_SIDED | RIGHT_SIDED) {
        RIGHT_SIDED => 0,
        0 => 1,
        LEFT_SIDED => 2,
        _ => return None,
    };
    let (band, across) = match position & !(LEFT_SIDED | RIGHT_SIDED) {
        1 => (0, 1),      // Goalkeeper
        2 => (1, 1),      // SweeperCentreNotInUse
        4 => (2, 0),      // DefenderRight
        16 => (2, 1),     // DefenderCentre
        8 => (2, 2),      // DefenderLeft
        32 => (3, 0),     // WingBackRight
        128 => (3, 1),    // DefensiveMidfielderCentre
        64 => (3, 2),     // WingBackLeft
        256 => (4, 0),    // MidfielderRight
        1_024 => (4, 1),  // MidfielderCentre
        512 => (4, 2),    // MidfielderLeft
        2_048 => (5, 0),  // AttackingMidfielderRight
        8_192 => (5, 1),  // AttackingMidfielderCentre
        4_096 => (5, 2),  // AttackingMidfielderLeft
        32_768 => (6, 0), // AttackerRight
        16_384 => (6, 1), // AttackerCentre
        65_536 => (6, 2), // AttackerLeft
        _ => return None,
    };
    Some((band, across * 3 + side))
}

/// The pitch slots' selection indexes in the order the player table lists their rows: sorted by
/// [`table_key`]. `None` when a position is unknown or two slots share a place, rather than guess.
pub(crate) fn table_order(slots: &[Slot]) -> Option<Vec<i64>> {
    let mut keys = slots
        .iter()
        .map(|slot| Some((slot.position.and_then(table_key)?, slot.index)))
        .collect::<Option<Vec<_>>>()?;
    keys.sort_unstable();
    if keys.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return None;
    }
    Some(keys.into_iter().map(|(_, index)| index).collect())
}

/// The table row of `slot`: its place in [`table_order`].
fn table_row(slots: &[Slot], slot: i64) -> Option<usize> {
    table_order(slots)?.iter().position(|index| *index == slot)
}

/// The names right above a role cell, innermost first.
const CELL_ANCESTORS: [&str; 2] = ["parent-anchor", "buttons-hybrid-split-button"];

fn card_root() -> Result<Option<String>, ToolError> {
    Ok(ui::find(json!({"name": CARD, "limit": 3}))?
        .into_iter()
        .next()
        .map(|card| card.path))
}

/// Close the role card if it is open, and wait until `game_state` no longer lists it.
fn close_card() -> Result<(), ToolError> {
    let step = "close the role card";
    if !ui::open_panels()?.iter().any(|panel| panel == CARD) {
        return Ok(());
    }
    let card = card_root()?.ok_or_else(|| {
        ui::not_confirmed(
            step,
            "game_state lists the role card but no element carries its name",
        )
    })?;
    let close = ui::find(json!({"name": "close-button", "under": card, "limit": 3}))?
        .into_iter()
        .next()
        .ok_or_else(|| ui::not_confirmed(step, "the role card shows no close button"))?;
    bridge::ui_press(&close.path, None, true)?;
    ui::wait_for_panel_closed(step, CARD)
}

/// The card's header for the phase it edits.
fn header(card: &str) -> Result<Option<String>, ToolError> {
    let Some(block) = ui::find(json!({"name": "IPRoleBlock", "under": card, "limit": 3}))?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    Ok(
        ui::shown(json!({"type": "SIText", "under": block.path, "limit": 5}))?
            .into_iter()
            .find_map(|text| text.text.filter(|text| !text.trim().is_empty())),
    )
}

/// The scope the card shows: the one whose sentence is on screen.
fn scope_shown(card: &str) -> Result<Option<Scope>, ToolError> {
    for scope in [Scope::Player, Scope::Position] {
        let shown = ui::shown(json!({"name": scope.label(), "under": card, "limit": 3}))?;
        if shown.iter().any(|label| {
            label
                .text
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
        }) {
            return Ok(Some(scope));
        }
    }
    Ok(None)
}

/// One role the card offers.
struct Choice {
    radio: Element,
    label: String,
    selected: bool,
}

fn choices(card: &str) -> Result<Vec<Choice>, ToolError> {
    let radios = ui::shown(json!({"type": "SIRadioButton", "under": card}))?;
    let labels = ui::labels_named(&radios, Some("TacticalRole"))?;
    radios
        .into_iter()
        .zip(labels)
        .map(|(radio, label)| {
            let label = label.map(|label| ui::strip_markup(&label)).ok_or_else(|| {
                ui::not_confirmed(
                    "read the roles",
                    format!("the role radio at {} has no label", radio.path),
                )
            })?;
            let selected = radio.value.as_deref() == Some("true");
            Ok(Choice {
                radio,
                label,
                selected,
            })
        })
        .collect()
}

/// Press the radio that was selected when the card was read, to undo a press that landed on
/// another slot. Whether it was pressed.
fn restore(card: &str, read: &[Choice]) -> Result<bool, ToolError> {
    let Some(original) = read.iter().find(|choice| choice.selected) else {
        return Ok(false);
    };
    let now = choices(card)?;
    let Some(radio) = now.iter().find(|choice| choice.label == original.label) else {
        return Ok(false);
    };
    ui::press(&radio.radio)?;
    Ok(true)
}

fn options_json(phase: Phase, choices: &[Choice]) -> Vec<Value> {
    choices
        .iter()
        .map(|choice| json!({"label": choice.label, "role": portuguese(phase, &choice.label)}))
        .collect()
}

/// Which of the card's roles `want` names: a label, matched ignoring case and accents, or an enum
/// name when the card's labels are the Portuguese ones this module knows.
///
/// The enum name of the role the slot plays (`plays`) is its selected radio, whatever the label.
fn choose(
    phase: Phase,
    want: &str,
    choices: &[Choice],
    plays: Option<&str>,
) -> Result<usize, ToolError> {
    let folded = fold(want);
    if let Some(at) = choices
        .iter()
        .position(|choice| fold(&choice.label) == folded)
    {
        return Ok(at);
    }
    let options = options_json(phase, choices);
    let labels: Vec<&str> = choices.iter().map(|choice| choice.label.as_str()).collect();
    if let Some(name) = phase
        .roles()
        .iter()
        .map(|(name, _)| *name)
        .find(|name| name.eq_ignore_ascii_case(want.trim()))
    {
        let mapped: Vec<Option<&str>> = labels
            .iter()
            .map(|label| portuguese(phase, label))
            .collect();
        if let Some(at) = mapped.iter().position(|role| *role == Some(name)) {
            return Ok(at);
        }
        if plays == Some(name)
            && let Some(at) = choices.iter().position(|choice| choice.selected)
        {
            return Ok(at);
        }
        if mapped.iter().all(Option::is_none) {
            return Err(ToolError::invalid(
                format!(
                    "{want:?} is an enum name, which only the Portuguese card labels map to; this card shows other labels"
                ),
                "Pass one of the listed labels as the card shows it.",
            )
            .with_details(json!({"step": "choose the role", "options": options})));
        }
    }
    let unmapped: Vec<&str> = labels
        .iter()
        .copied()
        .filter(|label| portuguese(phase, label).is_none())
        .collect();
    let message = if unmapped.is_empty() || !is_enum(phase, want) {
        format!(
            "{want:?} is not a role the card offers for this slot in this phase: {}",
            labels.join(", ")
        )
    } else {
        format!(
            "{want:?} is not among the card's labels this server can name; it may be one of {}",
            unmapped.join(", ")
        )
    };
    Err(ToolError::invalid(
        message,
        "Pass one of the listed labels as the card shows it, or its enum name.",
    )
    .with_details(json!({"step": "choose the role", "options": options})))
}

fn is_enum(phase: Phase, want: &str) -> bool {
    phase
        .roles()
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case(want.trim()))
}

/// What `role_set` was asked to do.
struct Request {
    slot: i64,
    phase: Phase,
    role: String,
    scope: Scope,
}

impl Request {
    fn parse(arguments: &Value) -> Result<Self, ToolError> {
        let slot = arguments["slot"]
            .as_i64()
            .filter(|slot| (0..PITCH_SLOTS).contains(slot))
            .ok_or_else(|| {
                ToolError::invalid(
                    "slot must be a pitch selection index from 0 to 10",
                    "Pass the slot as game_roles_read numbers it.",
                )
            })?;
        let phase = arguments["phase"]
            .as_str()
            .and_then(Phase::parse)
            .ok_or_else(|| {
                ToolError::invalid(
                    "phase must be in_possession or out_of_possession",
                    "Pass phase in_possession for the role with the ball, out_of_possession without it.",
                )
            })?;
        let role = arguments["role"]
            .as_str()
            .map(str::trim)
            .filter(|role| !role.is_empty())
            .ok_or_else(|| {
                ToolError::invalid(
                    "role must name a role",
                    "Pass the role's label as the card shows it, or its enum name from game_roles_read.",
                )
            })?
            .to_string();
        let scope = match arguments.get("scope").and_then(Value::as_str) {
            None | Some("position") => Scope::Position,
            Some("player") => Scope::Player,
            Some(other) => {
                return Err(ToolError::invalid(
                    format!("scope {other:?} is neither position nor player"),
                    "Pass scope position (every player in the slot's position, the default) or player (only the slot's player).",
                ));
            }
        };
        Ok(Self {
            slot,
            phase,
            role,
            scope,
        })
    }
}

/// The `game_role_set` tool: set one slot's role in one phase through the role card, and confirm it
/// by reading the selection back. The card is closed on every path.
pub fn role_set(arguments: &Value) -> ToolResult {
    let request = Request::parse(arguments)?;
    if !ui::open_panels()?
        .iter()
        .any(|panel| panel == TEAM_SELECTION)
    {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the team selection screen is not open",
            OPEN_SELECTION,
        ));
    }
    close_card()?;
    let before = pitch()?;
    if before.is_empty() {
        return Err(no_selection());
    }
    let Some(target) = before.iter().find(|slot| slot.index == request.slot) else {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "pitch slot {} holds nobody, so it has no role card",
                request.slot
            ),
            "Fill the slot with game_lineup_set or game_quick_pick, then retry.",
        ));
    };
    let target = target.clone();

    let cell = role_cell(&before, request.slot, request.phase)?;
    ui::press(&cell)?;
    let opened = ui::wait_for_panel("open the role card", CARD);
    let result = opened.and_then(|()| on_card(&request, &target, &before, &cell));
    let closed = close_card();
    match (result, closed) {
        (Err(error), _) => Err(error),
        (Ok(reply), Err(error)) => {
            Err(error.with_details(json!({"step": "close the role card", "reply": reply})))
        }
        (Ok(reply), Ok(())) => Ok(reply),
    }
}

/// The steps on the open card: check it, set the scope, press the role, read it back.
fn on_card(request: &Request, target: &Slot, before: &[Slot], cell: &Element) -> ToolResult {
    let phase = request.phase;
    let mut card = card_root()?.ok_or_else(|| {
        ui::not_confirmed(
            "open the role card",
            "the role card has no element carrying its name",
        )
    })?;
    let header = header(&card)?;
    if header
        .as_deref()
        .is_some_and(|h| crate::game::labels::is_label(h, &[phase.other().header()]))
    {
        return Err(ui::not_confirmed(
            "open the role card",
            format!(
                "the cell for slot {} opened the card for the other phase ({:?})",
                request.slot,
                phase.other().key()
            ),
        ));
    }

    let scope_before = scope_shown(&card)?;
    let scope_changed = scope_before != Some(request.scope);
    if scope_changed {
        let step = "choose the scope";
        let button = ui::shown(json!({"name": request.scope.button(), "under": card, "limit": 3}))?
            .into_iter()
            .next()
            .ok_or_else(|| {
                ui::not_confirmed(
                    step,
                    format!("the role card shows no {}", request.scope.button()),
                )
            })?;
        ui::press(&button)?;
        ui::wait_for(
            step,
            &format!("the {} scope showing", request.scope.key()),
            || Ok((scope_shown(&card)? == Some(request.scope)).then_some(())),
        )?;
        // After the scope changes, the radios go on showing the old role for a moment (live,
        // 2026-12-02); a card opened afresh shows the new one at once.
        close_card()?;
        ui::press(cell)?;
        ui::wait_for_panel("reopen the role card", CARD)?;
        card = card_root()?.ok_or_else(|| {
            ui::not_confirmed(
                "reopen the role card",
                "the role card has no element carrying its name",
            )
        })?;
        if scope_shown(&card)? != Some(request.scope) {
            return Err(ui::not_confirmed(
                step,
                format!(
                    "the reopened card does not show the {} scope",
                    request.scope.key()
                ),
            ));
        }
    }

    let choices = choices(&card)?;
    if choices.is_empty() {
        return Err(ui::not_confirmed(
            "read the roles",
            "the role card shows no role to choose",
        ));
    }
    // Choosing the scope can change the role by itself: the press is judged against this read.
    let baseline = if scope_changed {
        pitch()?
    } else {
        before.to_vec()
    };
    let was = role_of(&baseline, request.slot, phase);
    // A Portuguese card names its selected role: it must be the slot's, or the row was another's.
    let shown = choices
        .iter()
        .find(|choice| choice.selected)
        .and_then(|choice| portuguese(phase, &choice.label));
    let plays = was.and_then(|value| decode(phase, value));
    if let (Some(shown), Some(plays)) = (shown, plays)
        && shown != plays
    {
        return Err(ui::not_confirmed(
            "open the role card",
            format!(
                "the card opened for slot {} shows {shown} selected, but the slot plays {plays}: the table row is another slot's",
                request.slot
            ),
        ));
    }
    let at = choose(phase, &request.role, &choices, plays)?;
    let chosen = &choices[at];
    let expected = portuguese(phase, &chosen.label);
    // The game's value decides whether the role is already set when the label names an enum; the
    // radio only when it does not.
    let already = match expected {
        Some(name) => was.and_then(|value| decode(phase, value)) == Some(name),
        None => chosen.selected,
    };

    let after = if already {
        baseline
    } else {
        ui::press(&chosen.radio)?;
        let (confirmed, after) = read_back(|slots| {
            let now = role_of(slots, request.slot, phase);
            match expected {
                Some(name) => now.and_then(|value| decode(phase, value)) == Some(name),
                None => now != was,
            }
        })?;
        if !confirmed {
            // A press that moved another slot is put back with the radio the card now shows as
            // the original; one that moved nothing needs nothing put back.
            let elsewhere = changes(&baseline, &after, (request.slot, phase));
            let restored = if elsewhere.is_empty() {
                None
            } else {
                Some(restore(&card, &choices)?)
            };
            return Err(ToolError::new(
                Code::NotConfirmed,
                Backend::GameBridge,
                format!(
                    "pressed {:?} but slot {} shows {} in {}",
                    chosen.label,
                    request.slot,
                    role_json(phase, role_of(&after, request.slot, phase)),
                    phase.key()
                ),
                "Call game_roles_read to see every slot's roles, then retry.",
            )
            .with_details(json!({
                "step": "read the role back",
                "also_changed": elsewhere,
                "restored": restored,
            })));
        }
        after
    };

    let now = role_of(&after, request.slot, phase);
    let original = target.role(phase);
    Ok(json!({
        "confirmed": true,
        "changed": now != original || scope_changed,
        "slot": request.slot,
        "person": target.person,
        "phase": phase.key(),
        "scope": request.scope.key(),
        "scope_before": scope_before.map(Scope::key),
        "label": chosen.label,
        "before": role_json(phase, original),
        "after": role_json(phase, now),
        "options": options_json(phase, &choices),
        "also_changed": changes(before, &after, (request.slot, phase)),
        "header": header,
    }))
}

/// The player instructions card opened by pressing `OpenPlayerInstructionsButton` on the role card.
const INSTRUCTIONS_CARD: &str = "PlayerInstructionsCard";
/// The `SIButton` on `PlayerInstructionRoleEditCard` that opens `PlayerInstructionsCard`.
const OPEN_PLAYER_INSTRUCTIONS_BUTTON: &str = "OpenPlayerInstructionsButton";
/// Element name prefix for every instruction group tile on `PlayerInstructionsCard`.
const INSTRUCTION_GROUP_PREFIX: &str = "PlayerInstructionGroup";
/// Maximum stepper clicks in one direction while searching for a value on an instruction group.
const MAX_STEP_CLICKS: usize = 8;

/// One player instruction group read from `PlayerInstructionsCard`.
#[derive(Clone, Debug)]
struct InstructionGroup {
    group: String,
    path: String,
    value: String,
    editable: bool,
}

impl InstructionGroup {
    fn as_json(&self) -> Value {
        json!({
            "group": self.group,
            "value": self.value,
            "editable": self.editable,
        })
    }
}

/// Parse common `(slot, phase, scope)` arguments shared by the player instruction tools.
fn parse_slot_phase_scope(arguments: &Value) -> Result<(i64, Phase, Scope), ToolError> {
    let slot = arguments["slot"]
        .as_i64()
        .filter(|slot| (0..PITCH_SLOTS).contains(slot))
        .ok_or_else(|| {
            ToolError::invalid(
                "slot must be a pitch selection index from 0 to 10",
                "Pass the slot as game_roles_read numbers it.",
            )
        })?;
    let phase = arguments["phase"]
        .as_str()
        .and_then(Phase::parse)
        .ok_or_else(|| {
            ToolError::invalid(
                "phase must be in_possession or out_of_possession",
                "Pass phase in_possession for instructions with the ball, out_of_possession without it.",
            )
        })?;
    let scope = match arguments.get("scope").and_then(Value::as_str) {
        None | Some("position") => Scope::Position,
        Some("player") => Scope::Player,
        Some(other) => {
            return Err(ToolError::invalid(
                format!("scope {other:?} is neither position nor player"),
                "Pass scope position (every player in the slot's position, the default) or player (only the slot's player).",
            ));
        }
    };
    Ok((slot, phase, scope))
}

/// Open `PlayerInstructionRoleEditCard` for `(slot, phase)` and align its `scope`.
/// Returns `(card_path, target_slot, header, scope_before)`.
fn open_card_for_slot(
    slot: i64,
    phase: Phase,
    scope: Scope,
) -> Result<(String, Slot, Option<String>, Option<Scope>), ToolError> {
    if !ui::open_panels()?
        .iter()
        .any(|panel| panel == TEAM_SELECTION)
    {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the team selection screen is not open",
            OPEN_SELECTION,
        ));
    }
    close_card()?;
    let before = pitch()?;
    if before.is_empty() {
        return Err(no_selection());
    }
    let Some(target) = before.iter().find(|entry| entry.index == slot).cloned() else {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("pitch slot {slot} holds nobody, so it has no role card"),
            "Fill the slot with game_lineup_set or game_quick_pick, then retry.",
        ));
    };
    let cell = role_cell(&before, slot, phase)?;
    ui::press(&cell)?;
    ui::wait_for_panel("open the role card", CARD)?;
    let mut card = card_root()?.ok_or_else(|| {
        ui::not_confirmed(
            "open the role card",
            "the role card has no element carrying its name",
        )
    })?;
    let card_header = header(&card)?;
    if card_header
        .as_deref()
        .is_some_and(|h| crate::game::labels::is_label(h, &[phase.other().header()]))
    {
        return Err(ui::not_confirmed(
            "open the role card",
            format!(
                "the cell for slot {slot} opened the card for the other phase ({:?})",
                phase.other().key()
            ),
        ));
    }
    let scope_before = scope_shown(&card)?;
    if scope_before != Some(scope) {
        let step = "choose the scope";
        let button = ui::shown(json!({"name": scope.button(), "under": card, "limit": 3}))?
            .into_iter()
            .next()
            .ok_or_else(|| {
                ui::not_confirmed(step, format!("the role card shows no {}", scope.button()))
            })?;
        ui::press(&button)?;
        ui::wait_for(step, &format!("the {} scope showing", scope.key()), || {
            Ok((scope_shown(&card)? == Some(scope)).then_some(()))
        })?;
        close_card()?;
        ui::press(&cell)?;
        ui::wait_for_panel("reopen the role card", CARD)?;
        card = card_root()?.ok_or_else(|| {
            ui::not_confirmed(
                "reopen the role card",
                "the role card has no element carrying its name",
            )
        })?;
        if scope_shown(&card)? != Some(scope) {
            return Err(ui::not_confirmed(
                step,
                format!("the reopened card does not show the {} scope", scope.key()),
            ));
        }
    }
    Ok((card, target, card_header, scope_before))
}

fn instructions_card_root() -> Result<Option<String>, ToolError> {
    Ok(ui::find(json!({"name": INSTRUCTIONS_CARD, "limit": 3}))?
        .into_iter()
        .next()
        .map(|card| card.path))
}

/// Close `PlayerInstructionsCard` if it is open (returning to `PlayerInstructionRoleEditCard`),
/// then close `PlayerInstructionRoleEditCard`.
fn close_instructions_cards() -> Result<(), ToolError> {
    if ui::open_panels()?
        .iter()
        .any(|panel| panel == INSTRUCTIONS_CARD)
        && let Some(card) = instructions_card_root()?
        && let Some(back) = ui::find(json!({"name": "BackButton", "under": card, "limit": 3}))?
            .into_iter()
            .next()
    {
        ui::press(&back)?;
        let _ = ui::wait_for_panel_closed("close player instructions", INSTRUCTIONS_CARD);
    }
    close_card()
}

/// The out-of-possession tab container on `PlayerInstructionsCard` (`TabButtons`).
const OOP_INSTRUCTIONS_TAB_CONTAINER: &str =
    "PlayerInstructionGroupsOutOfPossessionTileCompositionSet";

/// Select the out-of-possession tab element from `PlayerInstructionsCard`'s
/// `navigation-tab-title-text` elements by its structural container name.
fn oop_instructions_tab(tabs: &[Element]) -> Option<&Element> {
    tabs.iter()
        .find(|el| el.under(OOP_INSTRUCTIONS_TAB_CONTAINER))
}

/// Press `OpenPlayerInstructionsButton` on `PlayerInstructionRoleEditCard`, wait for
/// `PlayerInstructionsCard` to open, switch to the out-of-possession tab when needed, and return
/// `(tab_label, instructions_card_path)`.
fn open_instructions_card(role_card: &str, phase: Phase) -> Result<(String, String), ToolError> {
    let step = "open player instructions";
    let button = ui::shown(json!({
        "name": OPEN_PLAYER_INSTRUCTIONS_BUTTON,
        "type": "SIButton",
        "under": role_card,
        "limit": 3
    }))?
    .into_iter()
    .next()
    .ok_or_else(|| {
        ui::not_confirmed(step, "the role card shows no OpenPlayerInstructionsButton")
    })?;
    let label = ui::shown(json!({"type": "SIText", "under": button.path, "limit": 5}))?
        .into_iter()
        .find_map(|el| ui::plain(&el))
        .unwrap_or_default();
    ui::press(&button)?;
    ui::wait_for_panel(step, INSTRUCTIONS_CARD)?;
    let card = instructions_card_root()?.ok_or_else(|| {
        ui::not_confirmed(
            step,
            "PlayerInstructionsCard opened but no element carries its name",
        )
    })?;
    if phase == Phase::OutOfPossession {
        let tabs =
            ui::find(json!({"name": "navigation-tab-title-text", "under": card, "limit": 6}))?;
        let oop_tab = oop_instructions_tab(&tabs).cloned().ok_or_else(|| {
            ui::not_confirmed(
                step,
                "PlayerInstructionsCard shows no out-of-possession tab",
            )
        })?;
        ui::press(&oop_tab)?;
        ui::pause();
    }
    Ok((label, card))
}

/// Read the current value text of one `PlayerInstructionGroup*` tile.
fn read_group_value(group_path: &str) -> Result<String, ToolError> {
    let text =
        ui::shown(json!({"name": "name", "type": "SIText", "under": group_path, "limit": 3}))?
            .into_iter()
            .find_map(|el| el.text.map(|t| ui::strip_markup(&t)))
            .unwrap_or_default();
    Ok(text)
}

/// Read every `PlayerInstructionGroup*` tile inside `PlayerInstructionsCard`.
fn read_instruction_groups(card: &str) -> Result<Vec<InstructionGroup>, ToolError> {
    let tiles = ui::find(json!({
        "type": "BindableVariableSizedGridElement",
        "under": card,
        "limit": 40
    }))?;
    let mut groups = Vec::new();
    for tile in tiles {
        let Some(name) = tile.name.as_deref() else {
            continue;
        };
        let Some(short) = name.strip_prefix(INSTRUCTION_GROUP_PREFIX) else {
            continue;
        };
        if short.is_empty() {
            continue;
        }
        let value = read_group_value(&tile.path)?;
        if value.is_empty() {
            continue;
        }
        // Arrow buttons live inside `HoverControls` (`SIVisible`), so find without the shown filter.
        let has_left =
            !ui::find(json!({"name": "leftarrowbutton", "under": tile.path, "limit": 2}))?
                .is_empty();
        let has_right =
            !ui::find(json!({"name": "rightarrowbutton", "under": tile.path, "limit": 2}))?
                .is_empty();
        groups.push(InstructionGroup {
            group: short.to_string(),
            path: tile.path,
            value,
            editable: has_left || has_right,
        });
    }
    Ok(groups)
}

/// Match a requested group name (with or without `PlayerInstructionGroup` prefix, case-insensitive).
fn match_instruction_group(groups: &[InstructionGroup], want: &str) -> Result<usize, ToolError> {
    let trimmed = want.trim();
    let stripped = trimmed
        .strip_prefix(INSTRUCTION_GROUP_PREFIX)
        .unwrap_or(trimmed);
    let needle = fold(stripped);
    if let Some(idx) = groups.iter().position(|g| fold(&g.group) == needle) {
        return Ok(idx);
    }
    let options: Vec<Value> = groups.iter().map(InstructionGroup::as_json).collect();
    Err(ToolError::invalid(
        format!("{want:?} is not an instruction group on this card"),
        "Pass group as one of the group names returned by game_player_instructions_read (for example AttackingWidth, Shooting, PassingRisk).",
    )
    .with_details(json!({ "instructions": options })))
}

fn value_matches(current: &str, want: &str) -> bool {
    fold(current) == fold(want)
}

/// Step a `PlayerInstructionGroup*` tile left or right by pressing its arrow button.
/// Returns `Ok(Some(new_value))` if the value changed, or `Ok(None)` if it stayed at the boundary.
fn step_group(
    group_path: &str,
    button_name: &str,
    before: &str,
) -> Result<Option<String>, ToolError> {
    let Some(btn) = ui::find(json!({"name": button_name, "under": group_path, "limit": 2}))?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    if !btn.enabled {
        return Ok(None);
    }
    ui::press(&btn)?;
    let (moved, after) = ui::read_until(
        ui::STEP_READS,
        || read_group_value(group_path),
        |after| after != before,
    )?;
    Ok(moved.then_some(after))
}

/// Step an instruction group to `want_value`, searching right then left. If not found, restores
/// the original value and returns `InvalidArgument` with all observed options.
fn set_group_value(
    group: &InstructionGroup,
    want_value: &str,
) -> Result<(String, bool), ToolError> {
    let original = group.value.clone();
    if value_matches(&original, want_value) {
        return Ok((original, false));
    }
    if !group.editable {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "instruction group {:?} is locked for this slot's role (current value {:?})",
                group.group, original
            ),
            "Choose a different role or an editable group (game_player_instructions_read).",
        ));
    }

    let mut seen = vec![original.clone()];
    let mut current = original.clone();

    // Search to the right first.
    for _ in 0..MAX_STEP_CLICKS {
        let Some(next) = step_group(&group.path, "rightarrowbutton", &current)? else {
            break;
        };
        current = next;
        if !seen.contains(&current) {
            seen.push(current.clone());
        }
        if value_matches(&current, want_value) {
            return Ok((current, true));
        }
    }

    // Then sweep to the left across the full range.
    for _ in 0..(MAX_STEP_CLICKS * 2) {
        let Some(next) = step_group(&group.path, "leftarrowbutton", &current)? else {
            break;
        };
        current = next;
        if !seen.contains(&current) {
            seen.push(current.clone());
        }
        if value_matches(&current, want_value) {
            return Ok((current, true));
        }
    }

    // Not found: step back right to restore the original value.
    for _ in 0..(MAX_STEP_CLICKS * 2) {
        if current == original {
            break;
        }
        let Some(next) = step_group(&group.path, "rightarrowbutton", &current)? else {
            break;
        };
        current = next;
    }

    Err(ToolError::invalid(
        format!(
            "{want_value:?} is not an option for instruction group {:?}",
            group.group
        ),
        "Pass one of the listed options for this group.",
    )
    .with_details(json!({
        "group": group.group,
        "options": seen,
        "restored": current == original,
    })))
}

/// The `game_player_instructions_read` tool: open one pitch slot's role card, open
/// `PlayerInstructionsCard`, read every instruction group and its current value, and close both
/// cards.
pub fn player_instructions_read(arguments: &Value) -> ToolResult {
    let (slot, phase, scope) = parse_slot_phase_scope(arguments)?;
    let _ = close_instructions_cards();
    let result = open_card_for_slot(slot, phase, scope).and_then(
        |(role_card, target, card_header, scope_before)| {
            let (tab_label, card) = open_instructions_card(&role_card, phase)?;
            let groups = read_instruction_groups(&card)?;
            let instructions: Vec<Value> = groups.iter().map(InstructionGroup::as_json).collect();
            Ok(json!({
                "slot": slot,
                "person": target.person,
                "phase": phase.key(),
                "scope": scope.key(),
                "scope_before": scope_before.map(Scope::key),
                "header": card_header,
                "tab": tab_label,
                "count": instructions.len(),
                "instructions": instructions,
            }))
        },
    );
    let closed = close_instructions_cards();
    match (result, closed) {
        (Err(error), _) => Err(error),
        (Ok(reply), Err(error)) => {
            Err(error.with_details(json!({"step": "close player instructions", "reply": reply})))
        }
        (Ok(reply), Ok(())) => Ok(reply),
    }
}

/// The `game_player_instructions_set` tool: open one pitch slot's role card, open
/// `PlayerInstructionsCard`, set each requested `{group, value}` instruction by stepping its
/// control and confirming the read-back, then close both cards.
pub fn player_instructions_set(arguments: &Value) -> ToolResult {
    let (slot, phase, scope) = parse_slot_phase_scope(arguments)?;
    let entries = arguments
        .get("instructions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut wanted: Vec<(String, String)> = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        let group = entry
            .get("group")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|group| !group.is_empty());
        let value = entry
            .get("value")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let (Some(group), Some(value)) = (group, value) else {
            return Err(ToolError::invalid(
                format!("instructions[{at}] must carry non-empty group and value: {entry}"),
                "Pass instructions as [{\"group\": \"AttackingWidth\", \"value\": \"Normal\"}].",
            ));
        };
        wanted.push((group.to_string(), value.to_string()));
    }
    if wanted.is_empty() {
        return Err(ToolError::invalid(
            "instructions must hold at least one {group, value} entry",
            "Pass instructions as [{\"group\": \"AttackingWidth\", \"value\": \"Normal\"}].",
        ));
    }

    let _ = close_instructions_cards();
    let result = open_card_for_slot(slot, phase, scope).and_then(
        |(role_card, target, card_header, scope_before)| {
            let (tab_label, card) = open_instructions_card(&role_card, phase)?;
            let mut applied = Vec::new();
            for (want_group, want_value) in &wanted {
                let groups = read_instruction_groups(&card)?;
                let idx = match_instruction_group(&groups, want_group)?;
                let group = &groups[idx];
                let before = group.value.clone();
                let (after, changed) = set_group_value(group, want_value)?;
                applied.push(json!({
                    "group": group.group,
                    "before": before,
                    "after": after,
                    "changed": changed,
                }));
            }
            let final_groups: Vec<Value> = read_instruction_groups(&card)?
                .iter()
                .map(InstructionGroup::as_json)
                .collect();
            let changed = applied.iter().any(|row| row["changed"] == json!(true));
            Ok(json!({
                "confirmed": true,
                "changed": changed,
                "slot": slot,
                "person": target.person,
                "phase": phase.key(),
                "scope": scope.key(),
                "scope_before": scope_before.map(Scope::key),
                "header": card_header,
                "tab": tab_label,
                "applied": applied,
                "instructions": final_groups,
            }))
        },
    );
    let closed = close_instructions_cards();
    match (result, closed) {
        (Err(error), _) => Err(error),
        (Ok(reply), Err(error)) => {
            Err(error.with_details(json!({"step": "close player instructions", "reply": reply})))
        }
        (Ok(reply), Ok(())) => Ok(reply),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    #[test]
    fn decode_names_a_role_bit_and_nothing_else() {
        assert_eq!(
            decode(Phase::InPossession, 4_096),
            Some("BallPlayingGoalkeeper")
        );
        assert_eq!(decode(Phase::InPossession, 1 << 52), Some("InsideFullBack"));
        assert_eq!(decode(Phase::OutOfPossession, 2), Some("OPSweeperKeeper"));
        assert_eq!(
            decode(Phase::OutOfPossession, 1 << 44),
            Some("OPCentralOutletCentreForward")
        );
        // Zero, a duty bit, and a bit no role uses.
        assert_eq!(decode(Phase::InPossession, 0), None);
        assert_eq!(decode(Phase::InPossession, 2_097_152), None);
        assert_eq!(decode(Phase::OutOfPossession, 1 << 62), None);
        assert_eq!(IN_POSSESSION.len(), 50);
        assert_eq!(OUT_OF_POSSESSION.len(), 39);
    }

    #[test]
    fn every_portuguese_label_names_a_role_of_its_phase() {
        for (phase, label, name) in PORTUGUESE {
            assert!(
                phase.roles().iter().any(|(role, _)| role == name),
                "{label} -> {name}"
            );
        }
        assert_eq!(portuguese(Phase::InPossession, "pivo"), Some("HalfBack"));
        assert_eq!(
            portuguese(Phase::OutOfPossession, "  médio   DE proteção "),
            Some("OPScreeningCentralMidfielder")
        );
        assert_eq!(portuguese(Phase::OutOfPossession, "Pivô"), None);
    }

    /// `squad_read`'s `Position` per slot and the table's row order, from the live tactics.
    const T433: [u64; 11] = [
        1, 4, 2_097_168, 1_048_592, 8, 128, 2_098_176, 1_049_600, 2_048, 4_096, 16_384,
    ];
    const T4231: [u64; 11] = [
        1, 4, 2_097_168, 1_048_592, 8, 2_097_280, 8_192, 1_048_704, 2_048, 16_384, 4_096,
    ];
    const T4231_ROWS: [i64; 11] = [0, 1, 2, 3, 4, 5, 7, 8, 6, 10, 9];
    const T523: [u64; 11] = [
        1, 2_097_168, 16, 1_048_592, 32, 2_097_280, 1_048_704, 64, 2_048, 4_096, 16_384,
    ];

    fn slots_at(positions: [u64; 11]) -> Vec<Slot> {
        (0..PITCH_SLOTS)
            .map(|index| Slot {
                index,
                person: String::new(),
                player_index: None,
                in_possession: None,
                out_of_possession: None,
                position: Some(positions[index as usize]),
            })
            .collect()
    }

    fn rows(positions: [u64; 11]) -> Vec<i64> {
        let slots = slots_at(positions);
        let mut rows = vec![-1; 11];
        for slot in 0..PITCH_SLOTS {
            rows[table_row(&slots, slot).unwrap()] = slot;
        }
        rows
    }

    #[test]
    fn the_table_sorts_the_pitch_slots_as_the_live_tables_did() {
        assert_eq!(rows(T433), (0..11).collect::<Vec<_>>());
        assert_eq!(rows(T523), (0..11).collect::<Vec<_>>());
        assert_eq!(rows(T4231), T4231_ROWS);
    }

    #[test]
    fn an_unknown_or_shared_position_places_no_slot() {
        let mut unknown = T433;
        unknown[5] = 1 << 19;
        assert_eq!(table_row(&slots_at(unknown), 0), None);
        let mut shared = T433;
        shared[3] = shared[2];
        assert_eq!(table_row(&slots_at(shared), 0), None);
    }

    const FULL_BACK: u64 = 4;
    const WING_BACK: u64 = 8;
    const INSIDE_FULL_BACK: u64 = 1 << 52;
    const OP_FULL_BACK: u64 = 512;
    const OP_PRESSING_FULL_BACK: u64 = 1_024;

    /// What a role radio's press does in the scripted game.
    #[derive(Clone, Copy, PartialEq)]
    enum Press {
        Sets,
        Nothing,
        /// Sets the role on slot 2 instead.
        Elsewhere,
    }

    /// The scripted game: eleven slots, the table, and the role card.
    struct Game {
        roles: Vec<(u64, u64)>,
        card: Option<(i64, Phase)>,
        scope: Scope,
        press: Press,
        portuguese: bool,
        /// How many radio reads after a scope press still show the role before it, as the game's
        /// card does for a moment.
        lag: u32,
        stale: Option<(u32, u64)>,
        /// The slots in the order the table lists their rows.
        rows: Vec<i64>,
    }

    impl Game {
        fn new() -> Self {
            Self {
                roles: (0..PITCH_SLOTS)
                    .map(|_| (FULL_BACK, OP_FULL_BACK))
                    .collect(),
                card: None,
                scope: Scope::Position,
                press: Press::Sets,
                portuguese: true,
                lag: 0,
                stale: None,
                rows: T4231_ROWS.to_vec(),
            }
        }

        fn options(&self, phase: Phase) -> Vec<(&'static str, &'static str, u64)> {
            match phase {
                Phase::InPossession => vec![
                    ("Defesa Lateral", "Full Back", FULL_BACK),
                    ("Ala", "Wing-Back", WING_BACK),
                    ("Lateral Invertido", "Inverted Full-Back", INSIDE_FULL_BACK),
                ],
                Phase::OutOfPossession => vec![
                    ("Defesa Lateral", "Full Back", OP_FULL_BACK),
                    (
                        "Lateral Trabalhador",
                        "Pressing Full-Back",
                        OP_PRESSING_FULL_BACK,
                    ),
                ],
            }
        }

        fn role(&mut self, slot: i64, phase: Phase) -> &mut u64 {
            let roles = &mut self.roles[slot as usize];
            match phase {
                Phase::InPossession => &mut roles.0,
                Phase::OutOfPossession => &mut roles.1,
            }
        }

        fn element(path: String, extra: Value) -> Value {
            let mut element =
                json!({"path": path, "shown": true, "enabled": true, "ancestors": []});
            for (key, value) in extra.as_object().unwrap() {
                element[key] = value.clone();
            }
            element
        }

        fn find(&mut self, request: &Value) -> Vec<Value> {
            let (name, kind, under) = (
                request["name"].as_str(),
                request["type"].as_str(),
                request["under"].as_str(),
            );
            let card = self.card;
            match (name, kind, under) {
                (Some("Table"), _, None) => vec![Self::element(
                    "T".into(),
                    json!({"name": "Table", "ancestors": ["OutsideMatchExpanded", "Expanded", "TableLayout"]}),
                )],
                (None, Some("SIButton"), Some("T")) => self
                    .rows
                    .iter()
                    .flat_map(|&slot| {
                        (0..2).map(move |column| {
                            Self::element(
                                format!("T/{slot}/{column}"),
                                json!({"ancestors": CELL_ANCESTORS}),
                            )
                        })
                    })
                    .collect(),
                (Some(CARD), _, None) if card.is_some() => {
                    vec![Self::element("C".into(), json!({"name": CARD}))]
                }
                (Some("IPRoleBlock"), _, Some("C")) => vec![Self::element("C/h".into(), json!({}))],
                (None, Some("SIText"), Some("C/h")) => {
                    let (_, phase) = card.unwrap();
                    let text = if self.portuguese {
                        phase.header()
                    } else {
                        "Role"
                    };
                    vec![Self::element("C/h/0".into(), json!({"text": text}))]
                }
                (Some(label), _, Some("C"))
                    if label == Scope::Position.label() || label == Scope::Player.label() =>
                {
                    let on = label == self.scope.label();
                    vec![Self::element(
                        format!("C/{label}"),
                        json!({"text": if on { "Sentence." } else { "" }, "shown": on}),
                    )]
                }
                (Some(button), _, Some("C"))
                    if button == Scope::Position.button() || button == Scope::Player.button() =>
                {
                    vec![Self::element(format!("C/{button}"), json!({}))]
                }
                (None, Some("SIRadioButton"), Some("C")) => {
                    let (slot, phase) = card.unwrap();
                    let current = match self.stale {
                        Some((left, value)) if left > 0 => {
                            self.stale = Some((left - 1, value));
                            value
                        }
                        _ => *self.role(slot, phase),
                    };
                    self.options(phase)
                        .iter()
                        .enumerate()
                        .map(|(at, (_, _, value))| {
                            Self::element(
                                format!("C/o/{at}"),
                                json!({"value": if *value == current { "true" } else { "false" }}),
                            )
                        })
                        .collect()
                }
                (Some("TacticalRole"), Some("SIText"), Some(_)) => {
                    let (_, phase) = card.unwrap();
                    let portuguese = self.portuguese;
                    self.options(phase)
                        .iter()
                        .enumerate()
                        .map(|(at, (pt, en, _))| {
                            Self::element(
                                format!("C/o/{at}/t"),
                                json!({"name": "TacticalRole", "text": if portuguese { pt } else { en }}),
                            )
                        })
                        .collect()
                }
                (Some("close-button"), _, Some("C")) => {
                    vec![Self::element("C/x".into(), json!({}))]
                }
                other => panic!("unexpected ui_find {other:?}"),
            }
        }

        fn press(&mut self, path: &str) {
            let parts: Vec<&str> = path.split('/').collect();
            match parts.as_slice() {
                ["T", slot, column] => {
                    let phase = if *column == "0" {
                        Phase::InPossession
                    } else {
                        Phase::OutOfPossession
                    };
                    self.card = Some((slot.parse().unwrap(), phase));
                }
                ["C", "o", at] => {
                    let (slot, phase) = self.card.unwrap();
                    let value = self.options(phase)[at.parse::<usize>().unwrap()].2;
                    match self.press {
                        Press::Sets => *self.role(slot, phase) = value,
                        Press::Nothing => {}
                        Press::Elsewhere => *self.role(2, phase) = value,
                    }
                }
                ["C", "x"] => {
                    self.card = None;
                    self.stale = None;
                }
                ["C", button] if *button == Scope::Player.button() => {
                    self.scope = Scope::Player;
                    let (slot, phase) = self.card.unwrap();
                    self.stale = Some((self.lag, *self.role(slot, phase)));
                    // The game brings back the player's remembered role.
                    *self.role(slot, phase) = self.options(phase)[1].2;
                }
                ["C", button] if *button == Scope::Position.button() => {
                    self.scope = Scope::Position;
                    let (slot, phase) = self.card.unwrap();
                    self.stale = Some((self.lag, *self.role(slot, phase)));
                    *self.role(slot, phase) = self.options(phase)[0].2;
                }
                other => panic!("unexpected ui_press {other:?}"),
            }
        }

        fn people(&self) -> Vec<Value> {
            self.roles
                .iter()
                .enumerate()
                .map(|(slot, (ip, oop))| {
                    json!({
                        "person": format!("825307168:28,1685218662:{}", 0x0100_0000 + 100 + slot),
                        "player_index": 100 + slot,
                        "selection_index": slot,
                        "entries": {
                            "IPRole": ip.to_string(),
                            "OOPRole": oop.to_string(),
                            "Index": slot.to_string(),
                            "Position": T4231[slot].to_string(),
                        },
                    })
                })
                .collect()
        }

        fn answer(&mut self, line: &str) -> String {
            let request: Value = serde_json::from_str(line).unwrap();
            let result = match request["op"].as_str().unwrap() {
                "game_state" => {
                    let mut panels = vec![TEAM_SELECTION];
                    if self.card.is_some() {
                        panels.push(CARD);
                    }
                    json!({"phase": "in_game", "open_panels": panels})
                }
                "squad_read" => json!({"people": self.people()}),
                "ui_find" => json!({"matches": self.find(&request), "complete": true}),
                "ui_press" => {
                    self.press(request["path"].as_str().unwrap());
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        }
    }

    fn serve(game: Game) -> (ScriptedServer, Arc<Mutex<Game>>) {
        let game = Arc::new(Mutex::new(game));
        let shared = Arc::clone(&game);
        let server = ScriptedServer::start(move |line| shared.lock().unwrap().answer(line));
        (server, game)
    }

    fn presses(server: &ScriptedServer) -> Vec<String> {
        server
            .requests()
            .into_iter()
            .filter(|request| request["op"] == json!("ui_press"))
            .map(|request| request["path"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn roles_read_decodes_every_pitch_slot() {
        let mut game = Game::new();
        game.roles[1] = (INSIDE_FULL_BACK, OP_PRESSING_FULL_BACK);
        game.roles[2] = (1 << 61, 0);
        let (server, _game) = serve(game);
        let _env = BridgeEnv::set(server.addr());

        let reply = roles_read(&json!({})).unwrap();
        assert_eq!(reply["complete"], json!(true));
        assert_eq!(reply["slots"].as_array().unwrap().len(), 11);
        assert_eq!(
            reply["slots"][1]["in_possession"],
            json!({"role": "InsideFullBack", "value": INSIDE_FULL_BACK})
        );
        assert_eq!(
            reply["slots"][1]["out_of_possession"]["role"],
            json!("OPPressingFullBack")
        );
        assert_eq!(
            reply["slots"][2]["in_possession"],
            json!({"role": null, "value": 1_u64 << 61})
        );
        assert_eq!(
            reply["slots"][2]["out_of_possession"],
            json!({"role": null, "value": 0})
        );
    }

    #[test]
    fn empty_pitch_reads_all_eleven_roles_from_bindings_in_both_languages() {
        // The labels table changes with the client language; the bound numbers do not.
        for tactics in ["Tactics", "Tácticas"] {
            crate::game::labels::testing::translate("Tácticas", tactics);
            let server = ScriptedServer::start(move |line| {
                let request: Value = serde_json::from_str(line).unwrap();
                let result = match request["op"].as_str().unwrap() {
                    "squad_read" => json!({"people":[]}),
                    "lineup_read" => {
                        let slots=(0..PITCH_SLOTS).rev().map(|i|json!({
                            "slot":(i+20).to_string(),"empty":true,"player":null,
                            "numbers":{"TeamSelectionIndex":i.to_string(),"PlayerIndex":"-1",
                                "IPRole":if i==0 {"4096"} else {"2048"},
                                "OOPRole":if i==0 {"2"} else {"4398046511104"}}
                        })).collect::<Vec<_>>();
                        json!({"pitch":{"source":"tactic-positions2","slots":slots,"total":11,"filled":0,"verified":true}})
                    }
                    op => panic!("role read must only observe the lineup, not {op}"),
                };
                json!({"id":id_of(line),"ok":true,"result":result}).to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            let reply = roles_read(&json!({})).unwrap();
            assert_eq!(reply["complete"], true);
            let slots = reply["slots"].as_array().unwrap();
            assert_eq!(slots.len(), 11);
            for (i, s) in slots.iter().enumerate() {
                assert_eq!(s["slot"], i);
                assert!(s["person"].is_null() && s["player_index"].is_null());
                assert_eq!(
                    s["in_possession"]["value"],
                    if i == 0 { 4096 } else { 2048 }
                );
                assert_eq!(
                    s["out_of_possession"]["value"],
                    if i == 0 { 2u64 } else { 4398046511104 }
                );
            }
            assert_eq!(slots[0]["in_possession"]["role"], "BallPlayingGoalkeeper");
            assert_eq!(slots[0]["out_of_possession"]["role"], "OPSweeperKeeper");
        }
        crate::game::labels::testing::set(&[]);
    }

    #[test]
    fn bindings_never_invent_slots_roles_or_players_and_refuse_duplicates() {
        let slot = |i: Value, ip: Value, oop: Value| {
            json!({"slot":"0", "player":null, "empty":null,
            "numbers":{"TeamSelectionIndex":i,"IPRole":ip,"OOPRole":oop}})
        };
        let select = |slots: Vec<Value>| {
            bound_pitch_roles(
                &json!({"pitch":{"source":"tactic-positions2","slots":slots,"verified":false}}),
            )
        };
        let unknown = slot(json!(3), json!(1_u64 << 61), Value::Null);
        let reply = select(vec![
            unknown.clone(),
            slot(json!("?"), json!("4096"), json!("2")),
            slot(json!(11), json!("4096"), json!("2")),
            slot(json!(4), Value::Null, json!("bad")),
        ])
        .unwrap();
        assert_eq!(reply["complete"], false);
        assert_eq!(reply["slots"].as_array().unwrap().len(), 1);
        assert_eq!(
            reply["slots"][0]["in_possession"],
            json!({"role":null,"value":1_u64<<61})
        );
        assert_eq!(
            reply["slots"][0]["out_of_possession"],
            json!({"role":null,"value":null})
        );
        assert!(select(vec![unknown.clone(), unknown]).is_err());
    }

    #[test]
    fn roles_read_with_no_selection_bound_is_a_precondition() {
        let server = ScriptedServer::start(|line| {
            json!({"id": id_of(line), "ok": true, "result": {"people": []}}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let error = roles_read(&json!({})).unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed);
        assert!(error.next_step.contains("FullScreenTeamSelection"));
    }

    #[test]
    fn role_set_refuses_bad_arguments_before_the_bridge() {
        for bad in [
            json!({"slot": 11, "phase": "in_possession", "role": "Ala"}),
            json!({"slot": -1, "phase": "in_possession", "role": "Ala"}),
            json!({"slot": 1, "phase": "attack", "role": "Ala"}),
            json!({"slot": 1, "phase": "in_possession", "role": "  "}),
            json!({"slot": 1, "phase": "in_possession", "role": "Ala", "scope": "team"}),
        ] {
            assert_eq!(
                role_set(&bad).unwrap_err().code,
                Code::InvalidArgument,
                "{bad}"
            );
        }
    }

    #[test]
    fn role_set_by_label_presses_the_radio_and_confirms_it() {
        let (server, game) = serve(Game::new());
        let _env = BridgeEnv::set(server.addr());

        let reply =
            role_set(&json!({"slot": 3, "phase": "in_possession", "role": "lateral invertido"}))
                .unwrap();
        assert_eq!(reply["confirmed"], json!(true));
        assert_eq!(reply["changed"], json!(true));
        assert_eq!(reply["label"], json!("Lateral Invertido"));
        assert_eq!(
            reply["before"],
            json!({"role": "FullBack", "value": FULL_BACK})
        );
        assert_eq!(
            reply["after"],
            json!({"role": "InsideFullBack", "value": INSIDE_FULL_BACK})
        );
        assert_eq!(reply["also_changed"], json!([]));
        assert_eq!(
            reply["options"][1],
            json!({"label": "Ala", "role": "WingBack"})
        );
        assert_eq!(presses(&server), ["T/3/0", "C/o/2", "C/x"]);
        assert!(game.lock().unwrap().card.is_none());
    }

    #[test]
    fn role_set_by_enum_name_finds_the_portuguese_label() {
        let (server, game) = serve(Game::new());
        let _env = BridgeEnv::set(server.addr());
        let reply = role_set(
            &json!({"slot": 4, "phase": "out_of_possession", "role": "OPPressingFullBack"}),
        )
        .unwrap();
        assert_eq!(reply["after"]["role"], json!("OPPressingFullBack"));
        assert_eq!(presses(&server), ["T/4/1", "C/o/1", "C/x"]);
        assert_eq!(
            game.lock().unwrap().roles[4],
            (FULL_BACK, OP_PRESSING_FULL_BACK)
        );
    }

    #[test]
    fn an_enum_name_on_a_card_in_another_language_is_refused_and_the_card_closed() {
        let mut game = Game::new();
        game.portuguese = false;
        let (server, game) = serve(game);
        let _env = BridgeEnv::set(server.addr());
        let error = role_set(&json!({"slot": 4, "phase": "in_possession", "role": "WingBack"}))
            .unwrap_err();
        assert_eq!(error.code, Code::InvalidArgument);
        assert!(error.message.contains("Portuguese"), "{}", error.message);
        assert_eq!(presses(&server), ["T/4/0", "C/x"]);
        assert!(game.lock().unwrap().card.is_none());
        // The card's own label works in any language.
        let reply =
            role_set(&json!({"slot": 4, "phase": "in_possession", "role": "wing-back"})).unwrap();
        assert_eq!(reply["after"]["role"], json!("WingBack"));
    }

    #[test]
    fn a_role_the_card_does_not_offer_is_refused_with_the_labels() {
        let (server, game) = serve(Game::new());
        let _env = BridgeEnv::set(server.addr());
        let error = role_set(&json!({"slot": 0, "phase": "in_possession", "role": "Falso Nove"}))
            .unwrap_err();
        assert_eq!(error.code, Code::InvalidArgument);
        assert!(
            error.message.contains("Lateral Invertido"),
            "{}",
            error.message
        );
        let details = error.details.unwrap();
        assert_eq!(details["options"].as_array().unwrap().len(), 3);
        assert_eq!(presses(&server), ["T/0/0", "C/x"]);
        assert_eq!(game.lock().unwrap().roles[0], (FULL_BACK, OP_FULL_BACK));
    }

    #[test]
    fn a_role_already_set_presses_no_radio() {
        let (server, _game) = serve(Game::new());
        let _env = BridgeEnv::set(server.addr());
        let reply =
            role_set(&json!({"slot": 5, "phase": "in_possession", "role": "Defesa Lateral"}))
                .unwrap();
        assert_eq!(reply["changed"], json!(false));
        assert_eq!(presses(&server), ["T/5/0", "C/x"]);
    }

    #[test]
    fn a_press_that_does_not_show_is_not_confirmed_and_the_card_still_closes() {
        let mut game = Game::new();
        game.press = Press::Nothing;
        let (server, game) = serve(game);
        let _env = BridgeEnv::set(server.addr());
        let error =
            role_set(&json!({"slot": 3, "phase": "in_possession", "role": "Ala"})).unwrap_err();
        assert_eq!(error.code, Code::NotConfirmed);
        assert!(game.lock().unwrap().card.is_none());
        assert_eq!(presses(&server).last().unwrap(), "C/x");
    }

    #[test]
    fn a_press_that_lands_on_another_slot_is_put_back_and_reported() {
        let mut game = Game::new();
        game.press = Press::Elsewhere;
        let (server, game) = serve(game);
        let _env = BridgeEnv::set(server.addr());
        let error =
            role_set(&json!({"slot": 3, "phase": "in_possession", "role": "Ala"})).unwrap_err();
        assert_eq!(error.code, Code::NotConfirmed);
        let details = error.details.unwrap();
        assert_eq!(details["also_changed"][0]["slot"], json!(2));
        assert_eq!(details["restored"], json!(true));
        assert_eq!(presses(&server), ["T/3/0", "C/o/1", "C/o/0", "C/x"]);
        assert_eq!(game.lock().unwrap().roles[2], (FULL_BACK, OP_FULL_BACK));
    }

    #[test]
    fn a_player_scope_presses_personalised_first() {
        let (server, game) = serve(Game::new());
        let _env = BridgeEnv::set(server.addr());
        let reply = role_set(&json!({"slot": 1, "phase": "in_possession", "role": "Lateral Invertido", "scope": "player"})).unwrap();
        assert_eq!(reply["scope"], json!("player"));
        assert_eq!(reply["scope_before"], json!("position"));
        assert_eq!(reply["after"]["role"], json!("InsideFullBack"));
        assert_eq!(
            presses(&server),
            [
                "T/1/0",
                "C/PersonalisedButton",
                "C/x",
                "T/1/0",
                "C/o/2",
                "C/x"
            ]
        );
        assert_eq!(game.lock().unwrap().scope, Scope::Player);
    }

    #[test]
    fn a_position_scope_over_a_personalised_role_presses_position() {
        let mut game = Game::new();
        game.scope = Scope::Player;
        game.roles[1].0 = WING_BACK;
        let (server, _game) = serve(game);
        let _env = BridgeEnv::set(server.addr());
        // Position brings back Defesa Lateral, which is the role asked for: no radio is pressed.
        let reply =
            role_set(&json!({"slot": 1, "phase": "in_possession", "role": "Defesa Lateral"}))
                .unwrap();
        assert_eq!(reply["changed"], json!(true));
        assert_eq!(reply["before"]["role"], json!("WingBack"));
        assert_eq!(reply["after"]["role"], json!("FullBack"));
        assert_eq!(
            presses(&server),
            ["T/1/0", "C/PositionButton", "C/x", "T/1/0", "C/x"]
        );
    }

    /// Live, 2026-12-02: after "Posição" the radios still showed the personalised role, so the
    /// radio asked for looked unselected, its press changed nothing, and the restore pressed the
    /// stale radio, setting the personalised role on the whole position.
    #[test]
    fn radios_that_lag_behind_a_scope_change_are_not_trusted() {
        let mut game = Game::new();
        game.scope = Scope::Player;
        game.roles[1].0 = WING_BACK;
        game.lag = 2;
        let (server, game) = serve(game);
        let _env = BridgeEnv::set(server.addr());
        let reply =
            role_set(&json!({"slot": 1, "phase": "in_possession", "role": "Defesa Lateral"}))
                .unwrap();
        assert_eq!(reply["after"]["role"], json!("FullBack"));
        assert_eq!(
            presses(&server),
            ["T/1/0", "C/PositionButton", "C/x", "T/1/0", "C/x"]
        );
        assert_eq!(game.lock().unwrap().roles[1].0, FULL_BACK);
    }

    #[test]
    fn lagging_radios_on_a_card_in_another_language_are_read_until_they_settle() {
        let mut game = Game::new();
        game.portuguese = false;
        game.scope = Scope::Player;
        game.roles[1].0 = WING_BACK;
        game.lag = 2;
        let (server, game) = serve(game);
        let _env = BridgeEnv::set(server.addr());
        let reply =
            role_set(&json!({"slot": 1, "phase": "in_possession", "role": "full back"})).unwrap();
        assert_eq!(reply["after"]["role"], json!("FullBack"));
        assert_eq!(
            presses(&server),
            ["T/1/0", "C/PositionButton", "C/x", "T/1/0", "C/x"]
        );
        assert_eq!(game.lock().unwrap().roles[1].0, FULL_BACK);
    }

    #[test]
    fn role_set_presses_the_row_the_table_sorts_the_slot_into() {
        let (server, game) = serve(Game::new());
        let _env = BridgeEnv::set(server.addr());
        role_set(&json!({"slot": 6, "phase": "out_of_possession", "role": "Lateral Trabalhador"}))
            .unwrap();
        assert_eq!(presses(&server), ["T/6/1", "C/o/1", "C/x"]);
        assert_eq!(game.lock().unwrap().roles[6].1, OP_PRESSING_FULL_BACK);
    }

    #[test]
    fn a_portuguese_card_for_another_slot_is_closed_untouched() {
        let mut game = Game::new();
        // The table lists the rows in selection order, which the sort does not expect.
        game.rows = (0..PITCH_SLOTS).collect();
        game.roles[8].0 = WING_BACK;
        let (server, game) = serve(game);
        let _env = BridgeEnv::set(server.addr());
        let error =
            role_set(&json!({"slot": 6, "phase": "in_possession", "role": "Lateral Invertido"}))
                .unwrap_err();
        assert_eq!(error.code, Code::NotConfirmed);
        assert!(
            error.message.contains("another slot's"),
            "{}",
            error.message
        );
        assert_eq!(presses(&server), ["T/8/0", "C/x"]);
        let game = game.lock().unwrap();
        assert_eq!(game.roles[6].0, FULL_BACK);
        assert_eq!(game.roles[8].0, WING_BACK);
    }

    #[test]
    fn role_set_needs_the_team_selection_screen() {
        let server = ScriptedServer::start(|line| {
            let result = json!({"phase": "in_game", "open_panels": ["PortalScreen"]});
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let error =
            role_set(&json!({"slot": 1, "phase": "in_possession", "role": "Ala"})).unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed);
        assert!(error.next_step.contains("FullScreenTeamSelection"));
    }

    #[test]
    fn match_instruction_group_handles_prefix_and_case() {
        let grp = |group: &str, value: &str| InstructionGroup {
            group: group.to_string(),
            path: "0/1".to_string(),
            value: value.to_string(),
            editable: true,
        };
        let groups = vec![
            grp("AttackingWidth", "Normal"),
            grp("Shooting", "Padrão"),
            grp("PassingRisk", "Padrão"),
        ];
        assert_eq!(
            match_instruction_group(&groups, "attackingwidth").unwrap(),
            0
        );
        assert_eq!(
            match_instruction_group(&groups, "PlayerInstructionGroupShooting").unwrap(),
            1
        );
        let missing = match_instruction_group(&groups, "NoSuchGroup").unwrap_err();
        assert_eq!(missing.code, Code::InvalidArgument);
    }

    #[test]
    fn player_instructions_set_refuses_empty_or_malformed_list_before_the_game() {
        let empty = player_instructions_set(&json!({
            "slot": 1,
            "phase": "in_possession",
            "instructions": []
        }))
        .unwrap_err();
        assert_eq!(empty.code, Code::InvalidArgument);

        let bad_entry = player_instructions_set(&json!({
            "slot": 1,
            "phase": "in_possession",
            "instructions": [{"group": "AttackingWidth", "value": "   "}]
        }))
        .unwrap_err();
        assert_eq!(bad_entry.code, Code::InvalidArgument);
        assert!(bad_entry.message.contains("instructions[0]"));
    }

    #[test]
    fn oop_instructions_tab_matches_container_regardless_of_language() {
        let tabs = vec![
            Element::parse(&json!({
                "path": "0/1/0",
                "name": "navigation-tab-title-text",
                "text": "Avec le ballon",
                "shown": true,
                "ancestors": [
                    "navigation-tab-default-default",
                    "PlayerInstructionGroupsInPossessionTileCompositionSet",
                    "TabButtons"
                ]
            })),
            Element::parse(&json!({
                "path": "0/1/1",
                "name": "navigation-tab-title-text",
                "text": "Sans le ballon",
                "shown": true,
                "ancestors": [
                    "navigation-tab-default-default",
                    "PlayerInstructionGroupsOutOfPossessionTileCompositionSet",
                    "TabButtons"
                ]
            })),
        ];
        let picked = oop_instructions_tab(&tabs).unwrap();
        assert_eq!(picked.path, "0/1/1");
    }
}
