//! Session fog-of-war enforcement (#51).
//!
//! Full-truth save tools (`FULL_TRUTH_TOOLS`) return or rank by current and potential ability, and
//! `MANAGED_CLUB_ONLY_WITH_FOG` tools reveal another club's hidden tactic, books or facilities when
//! passed a `club` argument. The server refuses these calls until the session explicitly sets the
//! fog of war via `server_fog_of_war_set` (`mode: "on" | "off"`), and blocks them whenever the fog
//! of war is `"on"`.

use serde_json::{Value, json};

use crate::instructions::FULL_TRUTH_TOOLS;
use crate::reply::{Backend, Code, ToolError};

/// Save tools that may read the managed club with the fog on, but reveal hidden information about
/// other clubs when given an explicit `club` argument.
pub const MANAGED_CLUB_ONLY_WITH_FOG: [&str; 3] = [
    "save_tactics_read",
    "save_finances_read",
    "save_facilities_read",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FogOfWar {
    Unset = 0,
    On = 1,
    Off = 2,
}

impl FogOfWar {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unset => "unset",
            Self::On => "on",
            Self::Off => "off",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "on" => Some(Self::On),
            "off" => Some(Self::Off),
            _ => None,
        }
    }

    #[cfg(not(test))]
    fn from_u8(raw: u8) -> Self {
        match raw {
            1 => Self::On,
            2 => Self::Off,
            _ => Self::Unset,
        }
    }
}

#[cfg(not(test))]
mod storage {
    use std::sync::atomic::{AtomicU8, Ordering};

    use super::FogOfWar;

    static MODE: AtomicU8 = AtomicU8::new(FogOfWar::Unset as u8);

    pub fn get() -> FogOfWar {
        FogOfWar::from_u8(MODE.load(Ordering::SeqCst))
    }

    pub fn set(mode: FogOfWar) {
        MODE.store(mode as u8, Ordering::SeqCst);
    }
}

pub fn get() -> FogOfWar {
    storage::get()
}

pub fn set(mode: FogOfWar) {
    storage::set(mode);
}

pub(crate) fn applies_to(tool_name: &str) -> bool {
    FULL_TRUTH_TOOLS.contains(&tool_name) || MANAGED_CLUB_ONLY_WITH_FOG.contains(&tool_name)
}

/// Check whether `tool_name` with `arguments` is allowed under the current session fog-of-war mode.
pub fn enforce(tool_name: &str, arguments: &Value) -> Result<(), ToolError> {
    enforce_mode(tool_name, arguments, get())
}

pub(crate) fn enforce_request(tool_name: &str, arguments: &Value) -> Result<(), ToolError> {
    let mode = arguments["fog_of_war"]
        .as_str()
        .and_then(FogOfWar::parse)
        .unwrap_or(FogOfWar::Unset);
    enforce_mode(tool_name, arguments, mode).map_err(|error| {
        error.next(
            "Ask the user about the fog of war. Pass fog_of_war \"off\" on this call only if the user agrees to use full save data. Otherwise, use a game_* read or omit club for the managed club where supported.",
        )
    })
}

fn enforce_mode(tool_name: &str, arguments: &Value, mode: FogOfWar) -> Result<(), ToolError> {
    if FULL_TRUTH_TOOLS.contains(&tool_name) {
        return match mode {
            FogOfWar::Off => Ok(()),
            FogOfWar::Unset => Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::None,
                format!(
                    "{tool_name} reads current and potential ability from the save, and fog_of_war is unset"
                ),
                "Ask the user whether the fog of war is on (only what the game shows) or off (full save data), then call server_fog_of_war_set with mode \"on\" or \"off\".",
            )
            .with_details(json!({
                "fog_of_war": "unset",
                "tool": tool_name,
            }))),
            FogOfWar::On => Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::None,
                format!(
                    "{tool_name} is blocked while fog_of_war is \"on\" because it returns or ranks by current and potential ability"
                ),
                "Use live game_* read tools (such as game_player_read, game_recruitment_read, game_scouting_read, game_squad_planner_read) instead, or call server_fog_of_war_set with mode \"off\" if the user wants full save data.",
            )
            .with_details(json!({
                "fog_of_war": "on",
                "tool": tool_name,
            }))),
        };
    }

    let targets_other_club = arguments
        .get("club")
        .and_then(Value::as_str)
        .is_some_and(|club| !club.trim().is_empty());
    if MANAGED_CLUB_ONLY_WITH_FOG.contains(&tool_name) && targets_other_club {
        return match mode {
            FogOfWar::Off => Ok(()),
            FogOfWar::Unset => Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::None,
                format!(
                    "{tool_name} with an explicit club reads another club's stored data, and fog_of_war is unset"
                ),
                "Omit club to read the managed club, or ask the user whether the fog of war is on or off and call server_fog_of_war_set.",
            )
            .with_details(json!({
                "fog_of_war": "unset",
                "tool": tool_name,
            }))),
            FogOfWar::On => Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::None,
                format!(
                    "{tool_name} with an explicit club is blocked while fog_of_war is \"on\" (only the managed club is allowed)"
                ),
                "Omit club to read the managed club, or call server_fog_of_war_set with mode \"off\" if the user wants full save data.",
            )
            .with_details(json!({
                "fog_of_war": "on",
                "tool": tool_name,
            }))),
        };
    }

    Ok(())
}

/// In tests, keep fog-of-war state thread-local so parallel unit tests never interfere with each
/// other.
#[cfg(test)]
mod storage {
    use std::cell::Cell;

    use super::FogOfWar;

    thread_local! {
        static MODE: Cell<FogOfWar> = const { Cell::new(FogOfWar::Unset) };
    }

    pub fn get() -> FogOfWar {
        MODE.with(Cell::get)
    }

    pub fn set(mode: FogOfWar) {
        MODE.with(|cell| cell.set(mode));
    }
}
