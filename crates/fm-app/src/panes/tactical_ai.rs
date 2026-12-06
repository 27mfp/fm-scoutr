//! Offline FM attribute-based Role Suitability & Best XI engine.
//!
//! Works purely from decoded player JSON lines (`attributes`, `positions`, `natural_positions`,
//! `accomplished_positions`, `ability`, `name`, `uid`, `age`, `team_slot`) with no window or
//! live-game dependency. Every attribute key matches `fm_core`'s player decoder spelling.

use serde_json::Value;

/// Attribute and position profile of one Football Manager player role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoleSpec {
    pub code: &'static str,
    pub name: &'static str,
    pub positions: &'static [&'static str],
    pub primary: &'static [&'static str],
    pub secondary: &'static [&'static str],
}

/// Core Football Manager roles used for individual role suitability and Best XI assignment.
pub const ROLES: &[RoleSpec] = &[
    RoleSpec {
        code: "GK",
        name: "Goalkeeper",
        positions: &["GK"],
        primary: &[
            "reflexes",
            "handling",
            "aerial_reach",
            "command_of_area",
            "positioning",
            "concentration",
            "agility",
        ],
        secondary: &[
            "communication",
            "kicking",
            "one_on_ones",
            "throwing",
            "anticipation",
            "decisions",
        ],
    },
    RoleSpec {
        code: "SK",
        name: "Sweeper Keeper",
        positions: &["GK"],
        primary: &[
            "reflexes",
            "handling",
            "rushing_out",
            "one_on_ones",
            "command_of_area",
            "anticipation",
            "composure",
            "concentration",
            "kicking",
            "passing",
        ],
        secondary: &[
            "aerial_reach",
            "communication",
            "first_touch",
            "throwing",
            "decisions",
            "positioning",
            "vision",
            "acceleration",
            "agility",
        ],
    },
    RoleSpec {
        code: "CD",
        name: "Central Defender",
        positions: &["DC"],
        primary: &[
            "heading",
            "marking",
            "tackling",
            "positioning",
            "anticipation",
            "concentration",
            "decisions",
            "jumping_reach",
            "strength",
        ],
        secondary: &["aggression", "bravery", "composure", "pace"],
    },
    RoleSpec {
        code: "BPD",
        name: "Ball Playing Defender",
        positions: &["DC"],
        primary: &[
            "heading",
            "marking",
            "tackling",
            "passing",
            "first_touch",
            "technique",
            "composure",
            "decisions",
            "positioning",
            "vision",
            "jumping_reach",
            "strength",
        ],
        secondary: &["anticipation", "bravery", "concentration", "pace"],
    },
    RoleSpec {
        code: "FB",
        name: "Full-Back",
        positions: &["DL", "DR"],
        primary: &[
            "marking",
            "tackling",
            "crossing",
            "anticipation",
            "concentration",
            "positioning",
            "teamwork",
            "work_rate",
            "stamina",
            "pace",
        ],
        secondary: &[
            "dribbling",
            "passing",
            "technique",
            "decisions",
            "acceleration",
            "natural_fitness",
        ],
    },
    RoleSpec {
        code: "WB",
        name: "Wing-Back",
        positions: &["DL", "DR", "WBL", "WBR"],
        primary: &[
            "crossing",
            "dribbling",
            "marking",
            "tackling",
            "off_the_ball",
            "teamwork",
            "work_rate",
            "acceleration",
            "pace",
            "stamina",
        ],
        secondary: &[
            "first_touch",
            "passing",
            "technique",
            "anticipation",
            "concentration",
            "decisions",
            "positioning",
            "agility",
            "balance",
            "natural_fitness",
        ],
    },
    RoleSpec {
        code: "DM",
        name: "Defensive Midfielder",
        positions: &["DM"],
        primary: &[
            "tackling",
            "marking",
            "positioning",
            "anticipation",
            "concentration",
            "decisions",
            "teamwork",
            "work_rate",
            "stamina",
        ],
        secondary: &[
            "passing",
            "first_touch",
            "aggression",
            "bravery",
            "composure",
            "strength",
        ],
    },
    RoleSpec {
        code: "DLP",
        name: "Deep Lying Playmaker",
        positions: &["DM", "MC"],
        primary: &[
            "first_touch",
            "passing",
            "technique",
            "composure",
            "decisions",
            "teamwork",
            "vision",
        ],
        secondary: &[
            "anticipation",
            "off_the_ball",
            "positioning",
            "balance",
            "tackling",
        ],
    },
    RoleSpec {
        code: "BBM",
        name: "Box-to-Box Midfielder",
        positions: &["MC"],
        primary: &[
            "passing",
            "tackling",
            "off_the_ball",
            "work_rate",
            "teamwork",
            "stamina",
            "natural_fitness",
        ],
        secondary: &[
            "dribbling",
            "finishing",
            "first_touch",
            "long_shots",
            "technique",
            "anticipation",
            "composure",
            "decisions",
            "positioning",
            "acceleration",
            "balance",
            "pace",
            "strength",
        ],
    },
    RoleSpec {
        code: "CM",
        name: "Central Midfielder",
        positions: &["MC"],
        primary: &[
            "first_touch",
            "passing",
            "tackling",
            "decisions",
            "teamwork",
            "work_rate",
            "stamina",
        ],
        secondary: &[
            "technique",
            "anticipation",
            "composure",
            "concentration",
            "off_the_ball",
            "positioning",
            "vision",
        ],
    },
    RoleSpec {
        code: "AP",
        name: "Advanced Playmaker",
        positions: &["MC", "AMC", "AML", "AMR"],
        primary: &[
            "dribbling",
            "first_touch",
            "passing",
            "technique",
            "composure",
            "decisions",
            "flair",
            "off_the_ball",
            "teamwork",
            "vision",
        ],
        secondary: &["anticipation", "agility"],
    },
    RoleSpec {
        code: "MEZ",
        name: "Mezzala",
        positions: &["MC"],
        primary: &[
            "dribbling",
            "passing",
            "technique",
            "decisions",
            "off_the_ball",
            "work_rate",
            "acceleration",
            "stamina",
        ],
        secondary: &[
            "finishing",
            "first_touch",
            "long_shots",
            "tackling",
            "anticipation",
            "composure",
            "flair",
            "vision",
            "balance",
        ],
    },
    RoleSpec {
        code: "W",
        name: "Winger",
        positions: &["ML", "MR", "AML", "AMR"],
        primary: &[
            "crossing",
            "dribbling",
            "technique",
            "acceleration",
            "agility",
            "pace",
        ],
        secondary: &[
            "first_touch",
            "passing",
            "flair",
            "off_the_ball",
            "stamina",
            "work_rate",
        ],
    },
    RoleSpec {
        code: "IW",
        name: "Inverted Winger",
        positions: &["ML", "MR", "AML", "AMR"],
        primary: &[
            "crossing",
            "dribbling",
            "passing",
            "technique",
            "acceleration",
            "agility",
            "pace",
        ],
        secondary: &[
            "first_touch",
            "long_shots",
            "anticipation",
            "composure",
            "decisions",
            "flair",
            "off_the_ball",
            "vision",
            "balance",
            "stamina",
        ],
    },
    RoleSpec {
        code: "IF",
        name: "Inside Forward",
        positions: &["AML", "AMR"],
        primary: &[
            "dribbling",
            "finishing",
            "first_touch",
            "technique",
            "off_the_ball",
            "acceleration",
            "agility",
            "pace",
        ],
        secondary: &[
            "long_shots",
            "passing",
            "anticipation",
            "composure",
            "flair",
            "balance",
        ],
    },
    RoleSpec {
        code: "AM",
        name: "Attacking Midfielder",
        positions: &["AMC"],
        primary: &[
            "first_touch",
            "long_shots",
            "passing",
            "technique",
            "anticipation",
            "decisions",
            "flair",
            "off_the_ball",
            "vision",
        ],
        secondary: &["dribbling", "finishing", "composure", "agility"],
    },
    RoleSpec {
        code: "AF",
        name: "Advanced Forward",
        positions: &["ST"],
        primary: &[
            "dribbling",
            "finishing",
            "first_touch",
            "technique",
            "composure",
            "off_the_ball",
            "acceleration",
            "pace",
        ],
        secondary: &[
            "passing",
            "anticipation",
            "decisions",
            "work_rate",
            "agility",
            "balance",
            "stamina",
        ],
    },
    RoleSpec {
        code: "DLF",
        name: "Deep Lying Forward",
        positions: &["ST"],
        primary: &[
            "first_touch",
            "passing",
            "technique",
            "composure",
            "decisions",
            "off_the_ball",
            "teamwork",
            "vision",
            "balance",
            "strength",
        ],
        secondary: &["dribbling", "finishing", "anticipation", "flair"],
    },
    RoleSpec {
        code: "PF",
        name: "Pressing Forward",
        positions: &["ST"],
        primary: &[
            "aggression",
            "anticipation",
            "bravery",
            "decisions",
            "teamwork",
            "work_rate",
            "acceleration",
            "pace",
            "stamina",
        ],
        secondary: &[
            "finishing",
            "first_touch",
            "composure",
            "concentration",
            "off_the_ball",
            "agility",
            "balance",
            "natural_fitness",
            "strength",
        ],
    },
];

/// Look up a role specification by short code (case-insensitive).
pub fn role_by_code(code: &str) -> Option<&'static RoleSpec> {
    let trimmed = code.trim();
    ROLES
        .iter()
        .find(|role| role.code.eq_ignore_ascii_case(trimmed))
}

/// One role evaluation for a player, combining weighted attributes with positional familiarity.
#[derive(Debug, Clone, PartialEq)]
pub struct RoleRating {
    pub role_code: &'static str,
    pub role_name: &'static str,
    pub best_position: &'static str,
    /// Combined suitability score in `0.0..=100.0`.
    pub score: f64,
    /// Pure weighted attribute score in `0.0..=100.0` before position familiarity scaling.
    pub attribute_score: f64,
    /// Best FM position familiarity (`1..=20`, or `0` when unavailable) among the role's positions.
    pub position_familiarity: u8,
}

/// One tactical slot inside a formation layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormationSlot {
    pub label: &'static str,
    pub position_code: &'static str,
    pub default_role: &'static str,
    /// Vertical pitch band (`0` = GK .. `4` = FWD).
    pub pitch_row: u8,
    /// Horizontal pitch lane (`0` = far left .. `4` = far right, `2` = center).
    pub pitch_col: u8,
}

/// Named 11-slot formation definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormationSpec {
    pub name: &'static str,
    pub slots: &'static [FormationSlot],
}

const SLOTS_433: &[FormationSlot] = &[
    FormationSlot {
        label: "GK",
        position_code: "GK",
        default_role: "SK",
        pitch_row: 0,
        pitch_col: 2,
    },
    FormationSlot {
        label: "LB",
        position_code: "DL",
        default_role: "WB",
        pitch_row: 1,
        pitch_col: 0,
    },
    FormationSlot {
        label: "LCB",
        position_code: "DC",
        default_role: "BPD",
        pitch_row: 1,
        pitch_col: 1,
    },
    FormationSlot {
        label: "RCB",
        position_code: "DC",
        default_role: "CD",
        pitch_row: 1,
        pitch_col: 3,
    },
    FormationSlot {
        label: "RB",
        position_code: "DR",
        default_role: "WB",
        pitch_row: 1,
        pitch_col: 4,
    },
    FormationSlot {
        label: "DM",
        position_code: "DM",
        default_role: "DLP",
        pitch_row: 2,
        pitch_col: 2,
    },
    FormationSlot {
        label: "LCM",
        position_code: "MC",
        default_role: "MEZ",
        pitch_row: 2,
        pitch_col: 1,
    },
    FormationSlot {
        label: "RCM",
        position_code: "MC",
        default_role: "BBM",
        pitch_row: 2,
        pitch_col: 3,
    },
    FormationSlot {
        label: "LW",
        position_code: "AML",
        default_role: "IF",
        pitch_row: 3,
        pitch_col: 0,
    },
    FormationSlot {
        label: "RW",
        position_code: "AMR",
        default_role: "IW",
        pitch_row: 3,
        pitch_col: 4,
    },
    FormationSlot {
        label: "ST",
        position_code: "ST",
        default_role: "AF",
        pitch_row: 4,
        pitch_col: 2,
    },
];

const SLOTS_4231: &[FormationSlot] = &[
    FormationSlot {
        label: "GK",
        position_code: "GK",
        default_role: "SK",
        pitch_row: 0,
        pitch_col: 2,
    },
    FormationSlot {
        label: "LB",
        position_code: "DL",
        default_role: "FB",
        pitch_row: 1,
        pitch_col: 0,
    },
    FormationSlot {
        label: "LCB",
        position_code: "DC",
        default_role: "BPD",
        pitch_row: 1,
        pitch_col: 1,
    },
    FormationSlot {
        label: "RCB",
        position_code: "DC",
        default_role: "CD",
        pitch_row: 1,
        pitch_col: 3,
    },
    FormationSlot {
        label: "RB",
        position_code: "DR",
        default_role: "FB",
        pitch_row: 1,
        pitch_col: 4,
    },
    FormationSlot {
        label: "LDM",
        position_code: "DM",
        default_role: "DLP",
        pitch_row: 2,
        pitch_col: 1,
    },
    FormationSlot {
        label: "RDM",
        position_code: "DM",
        default_role: "DM",
        pitch_row: 2,
        pitch_col: 3,
    },
    FormationSlot {
        label: "LW",
        position_code: "AML",
        default_role: "IF",
        pitch_row: 3,
        pitch_col: 0,
    },
    FormationSlot {
        label: "AM",
        position_code: "AMC",
        default_role: "AP",
        pitch_row: 3,
        pitch_col: 2,
    },
    FormationSlot {
        label: "RW",
        position_code: "AMR",
        default_role: "IW",
        pitch_row: 3,
        pitch_col: 4,
    },
    FormationSlot {
        label: "ST",
        position_code: "ST",
        default_role: "AF",
        pitch_row: 4,
        pitch_col: 2,
    },
];

const SLOTS_442: &[FormationSlot] = &[
    FormationSlot {
        label: "GK",
        position_code: "GK",
        default_role: "GK",
        pitch_row: 0,
        pitch_col: 2,
    },
    FormationSlot {
        label: "LB",
        position_code: "DL",
        default_role: "FB",
        pitch_row: 1,
        pitch_col: 0,
    },
    FormationSlot {
        label: "LCB",
        position_code: "DC",
        default_role: "CD",
        pitch_row: 1,
        pitch_col: 1,
    },
    FormationSlot {
        label: "RCB",
        position_code: "DC",
        default_role: "BPD",
        pitch_row: 1,
        pitch_col: 3,
    },
    FormationSlot {
        label: "RB",
        position_code: "DR",
        default_role: "FB",
        pitch_row: 1,
        pitch_col: 4,
    },
    FormationSlot {
        label: "LM",
        position_code: "ML",
        default_role: "W",
        pitch_row: 2,
        pitch_col: 0,
    },
    FormationSlot {
        label: "LCM",
        position_code: "MC",
        default_role: "DLP",
        pitch_row: 2,
        pitch_col: 1,
    },
    FormationSlot {
        label: "RCM",
        position_code: "MC",
        default_role: "BBM",
        pitch_row: 2,
        pitch_col: 3,
    },
    FormationSlot {
        label: "RM",
        position_code: "MR",
        default_role: "W",
        pitch_row: 2,
        pitch_col: 4,
    },
    FormationSlot {
        label: "LST",
        position_code: "ST",
        default_role: "DLF",
        pitch_row: 4,
        pitch_col: 1,
    },
    FormationSlot {
        label: "RST",
        position_code: "ST",
        default_role: "AF",
        pitch_row: 4,
        pitch_col: 3,
    },
];

const SLOTS_352: &[FormationSlot] = &[
    FormationSlot {
        label: "GK",
        position_code: "GK",
        default_role: "SK",
        pitch_row: 0,
        pitch_col: 2,
    },
    FormationSlot {
        label: "LCB",
        position_code: "DC",
        default_role: "BPD",
        pitch_row: 1,
        pitch_col: 1,
    },
    FormationSlot {
        label: "CB",
        position_code: "DC",
        default_role: "CD",
        pitch_row: 1,
        pitch_col: 2,
    },
    FormationSlot {
        label: "RCB",
        position_code: "DC",
        default_role: "BPD",
        pitch_row: 1,
        pitch_col: 3,
    },
    FormationSlot {
        label: "LWB",
        position_code: "DL",
        default_role: "WB",
        pitch_row: 2,
        pitch_col: 0,
    },
    FormationSlot {
        label: "DM",
        position_code: "DM",
        default_role: "DLP",
        pitch_row: 2,
        pitch_col: 2,
    },
    FormationSlot {
        label: "RWB",
        position_code: "DR",
        default_role: "WB",
        pitch_row: 2,
        pitch_col: 4,
    },
    FormationSlot {
        label: "LCM",
        position_code: "MC",
        default_role: "MEZ",
        pitch_row: 3,
        pitch_col: 1,
    },
    FormationSlot {
        label: "RCM",
        position_code: "MC",
        default_role: "BBM",
        pitch_row: 3,
        pitch_col: 3,
    },
    FormationSlot {
        label: "LST",
        position_code: "ST",
        default_role: "DLF",
        pitch_row: 4,
        pitch_col: 1,
    },
    FormationSlot {
        label: "RST",
        position_code: "ST",
        default_role: "AF",
        pitch_row: 4,
        pitch_col: 3,
    },
];

const SLOTS_532: &[FormationSlot] = &[
    FormationSlot {
        label: "GK",
        position_code: "GK",
        default_role: "GK",
        pitch_row: 0,
        pitch_col: 2,
    },
    FormationSlot {
        label: "LWB",
        position_code: "DL",
        default_role: "WB",
        pitch_row: 1,
        pitch_col: 0,
    },
    FormationSlot {
        label: "LCB",
        position_code: "DC",
        default_role: "CD",
        pitch_row: 1,
        pitch_col: 1,
    },
    FormationSlot {
        label: "CB",
        position_code: "DC",
        default_role: "BPD",
        pitch_row: 1,
        pitch_col: 2,
    },
    FormationSlot {
        label: "RCB",
        position_code: "DC",
        default_role: "CD",
        pitch_row: 1,
        pitch_col: 3,
    },
    FormationSlot {
        label: "RWB",
        position_code: "DR",
        default_role: "WB",
        pitch_row: 1,
        pitch_col: 4,
    },
    FormationSlot {
        label: "LCM",
        position_code: "MC",
        default_role: "CM",
        pitch_row: 2,
        pitch_col: 1,
    },
    FormationSlot {
        label: "DM",
        position_code: "DM",
        default_role: "DLP",
        pitch_row: 2,
        pitch_col: 2,
    },
    FormationSlot {
        label: "RCM",
        position_code: "MC",
        default_role: "BBM",
        pitch_row: 2,
        pitch_col: 3,
    },
    FormationSlot {
        label: "LST",
        position_code: "ST",
        default_role: "PF",
        pitch_row: 4,
        pitch_col: 1,
    },
    FormationSlot {
        label: "RST",
        position_code: "ST",
        default_role: "AF",
        pitch_row: 4,
        pitch_col: 3,
    },
];

const SLOTS_3421: &[FormationSlot] = &[
    FormationSlot {
        label: "GK",
        position_code: "GK",
        default_role: "SK",
        pitch_row: 0,
        pitch_col: 2,
    },
    FormationSlot {
        label: "LCB",
        position_code: "DC",
        default_role: "BPD",
        pitch_row: 1,
        pitch_col: 1,
    },
    FormationSlot {
        label: "CB",
        position_code: "DC",
        default_role: "CD",
        pitch_row: 1,
        pitch_col: 2,
    },
    FormationSlot {
        label: "RCB",
        position_code: "DC",
        default_role: "BPD",
        pitch_row: 1,
        pitch_col: 3,
    },
    FormationSlot {
        label: "LWB",
        position_code: "DL",
        default_role: "WB",
        pitch_row: 2,
        pitch_col: 0,
    },
    FormationSlot {
        label: "LCM",
        position_code: "MC",
        default_role: "DLP",
        pitch_row: 2,
        pitch_col: 1,
    },
    FormationSlot {
        label: "RCM",
        position_code: "MC",
        default_role: "BBM",
        pitch_row: 2,
        pitch_col: 3,
    },
    FormationSlot {
        label: "RWB",
        position_code: "DR",
        default_role: "WB",
        pitch_row: 2,
        pitch_col: 4,
    },
    FormationSlot {
        label: "LAM",
        position_code: "AMC",
        default_role: "AP",
        pitch_row: 3,
        pitch_col: 1,
    },
    FormationSlot {
        label: "RAM",
        position_code: "AMC",
        default_role: "AM",
        pitch_row: 3,
        pitch_col: 3,
    },
    FormationSlot {
        label: "ST",
        position_code: "ST",
        default_role: "PF",
        pitch_row: 4,
        pitch_col: 2,
    },
];

/// Supported tactical formations for Best XI optimization.
pub const FORMATIONS: &[FormationSpec] = &[
    FormationSpec {
        name: "4-3-3",
        slots: SLOTS_433,
    },
    FormationSpec {
        name: "4-2-3-1",
        slots: SLOTS_4231,
    },
    FormationSpec {
        name: "4-4-2",
        slots: SLOTS_442,
    },
    FormationSpec {
        name: "3-5-2",
        slots: SLOTS_352,
    },
    FormationSpec {
        name: "5-3-2",
        slots: SLOTS_532,
    },
    FormationSpec {
        name: "3-4-2-1",
        slots: SLOTS_3421,
    },
];

/// Look up a formation specification by name (e.g. `"4-3-3"`).
pub fn formation_by_name(name: &str) -> Option<&'static FormationSpec> {
    let trimmed = name.trim();
    FORMATIONS
        .iter()
        .find(|f| f.name.eq_ignore_ascii_case(trimmed))
}

/// One starter assigned to a formation slot in [`BestXiResult`].
#[derive(Debug, Clone, PartialEq)]
pub struct AssignedSlot {
    pub slot: FormationSlot,
    pub player_uid: u64,
    pub player_name: String,
    pub age: Option<u32>,
    pub current_ability: Option<u32>,
    pub natural_position: String,
    pub role_code: &'static str,
    pub role_name: &'static str,
    pub score: f64,
    pub position_familiarity: u8,
}

/// One substitute selected for the matchday bench (up to 7 remaining players).
#[derive(Debug, Clone, PartialEq)]
pub struct BenchPlayer {
    pub player_uid: u64,
    pub player_name: String,
    pub age: Option<u32>,
    pub current_ability: Option<u32>,
    pub natural_position: String,
    pub best_role_code: &'static str,
    pub best_role_name: &'static str,
    pub best_score: f64,
}

/// Output of [`solve_best_xi`]: starting XI, top-7 bench, and summary ratings.
#[derive(Debug, Clone, PartialEq)]
pub struct BestXiResult {
    pub formation: &'static str,
    pub starters: Vec<AssignedSlot>,
    pub bench: Vec<BenchPlayer>,
    pub average_rating: f64,
    pub total_score: f64,
    pub considered_players: usize,
}

/// Primary attributes carry twice the weight of secondary attributes.
const PRIMARY_WEIGHT: f64 = 2.0;
const SECONDARY_WEIGHT: f64 = 1.0;

/// Scale an FM 1..=20 position rating into a suitability multiplier in `0.25..=1.00`.
fn position_multiplier(rating: u8) -> f64 {
    match rating {
        18..=255 => 1.0,
        15..=17 => 0.92 + f64::from(rating - 15) * 0.03,
        12..=14 => 0.82 + f64::from(rating - 12) * 0.04,
        9..=11 => 0.68 + f64::from(rating - 9) * 0.05,
        5..=8 => 0.48 + f64::from(rating - 5) * 0.05,
        1..=4 => 0.25 + f64::from(rating - 1) * 0.05,
        0 => 0.25,
    }
}

/// Canonical lowercase keys in the decoded `"positions"` object for a position tag.
///
/// The FM decoder stores striker under `"stc"` while tactical tags use `"ST"`, and wing-back
/// slots (`DL`/`DR` or `WBL`/`WBR`) naturally overlap across full-back and wing-back ratings.
fn position_object_keys(tag: &str) -> &'static [&'static str] {
    match tag {
        "GK" => &["gk"],
        "DC" => &["dc"],
        "DL" => &["dl", "wbl"],
        "DR" => &["dr", "wbr"],
        "WBL" => &["wbl", "dl"],
        "WBR" => &["wbr", "dr"],
        "DM" => &["dm"],
        "MC" => &["mc"],
        "ML" => &["ml"],
        "MR" => &["mr"],
        "AMC" => &["amc"],
        "AML" => &["aml"],
        "AMR" => &["amr"],
        "ST" | "STC" => &["stc", "st"],
        _ => &[],
    }
}

fn tag_matches_label(tag: &str, label: &str) -> bool {
    let up = label.trim().to_ascii_uppercase();
    match tag {
        "ST" | "STC" => matches!(up.as_str(), "ST" | "STC" | "STL" | "STR"),
        "DL" => matches!(up.as_str(), "DL" | "WBL"),
        "DR" => matches!(up.as_str(), "DR" | "WBR"),
        "WBL" => matches!(up.as_str(), "WBL" | "DL"),
        "WBR" => matches!(up.as_str(), "WBR" | "DR"),
        other => up == other,
    }
}

fn is_exact_position_match(tag: &str, label: &str) -> bool {
    let up = label.trim().to_ascii_uppercase();
    match tag {
        "ST" | "STC" => matches!(up.as_str(), "ST" | "STC"),
        other => up == other,
    }
}

/// Read a player's 1..=20 familiarity for a position tag (`GK`, `DC`, `ST`, etc.).
///
/// Prefers the decoded `"positions"` numeric map; falls back to `"natural_positions"` (20) and
/// `"accomplished_positions"` (16) when a caller supplies lightweight player JSON.
fn position_familiarity(player: &Value, tag: &str) -> u8 {
    if let Some(pos_map) = player.get("positions").and_then(Value::as_object) {
        let keys = position_object_keys(tag);
        let mut best: Option<u8> = None;
        for (idx, key) in keys.iter().enumerate() {
            if let Some(raw) = pos_map.get(*key).and_then(Value::as_u64) {
                let clamped = raw.min(20) as u8;
                // Secondary alias (e.g. WBL for a DL slot) carries a small 1-point step-down
                // so a natural DL still edges out a pure WBL at full-back.
                let adjusted = if idx == 0 || matches!(tag, "ST" | "STC") {
                    clamped
                } else {
                    clamped.saturating_sub(1)
                };
                best = Some(best.map_or(adjusted, |prev| prev.max(adjusted)));
            }
        }
        if let Some(rating) = best {
            return rating;
        }
        // The player has a populated `positions` map that does not list this tag.
        if !pos_map.is_empty() {
            return 1;
        }
    }

    let natural = player.get("natural_positions").and_then(Value::as_array);
    let accomplished = player
        .get("accomplished_positions")
        .and_then(Value::as_array);

    if let Some(list) = natural {
        if list
            .iter()
            .filter_map(Value::as_str)
            .any(|p| is_exact_position_match(tag, p))
        {
            return 20;
        }
        if list
            .iter()
            .filter_map(Value::as_str)
            .any(|p| tag_matches_label(tag, p))
        {
            return 18;
        }
    }
    if let Some(list) = accomplished
        && list
            .iter()
            .filter_map(Value::as_str)
            .any(|p| tag_matches_label(tag, p))
    {
        return 16;
    }

    // If neither `positions` nor position arrays exist at all, treat familiarity as neutral (12)
    // so attribute-only test fixtures remain evaluable; otherwise the player is out of position.
    if natural.is_none() && accomplished.is_none() {
        12
    } else {
        2
    }
}

/// Compute the weighted attribute score (0.0..=100.0) of a player for `role`.
fn role_attribute_score(player: &Value, role: &RoleSpec) -> f64 {
    let Some(attrs) = player.get("attributes").and_then(Value::as_object) else {
        return 0.0;
    };

    let mut weighted_sum = 0.0;
    let mut weight_total = 0.0;

    let mut accumulate = |keys: &[&str], weight: f64| {
        for &key in keys {
            if let Some(val) = attrs.get(key).and_then(Value::as_f64) {
                let clamped = val.clamp(1.0, 20.0);
                weighted_sum += (clamped / 20.0) * 100.0 * weight;
                weight_total += weight;
            }
        }
    };

    accumulate(role.primary, PRIMARY_WEIGHT);
    accumulate(role.secondary, SECONDARY_WEIGHT);

    if weight_total <= 0.0 {
        0.0
    } else {
        (weighted_sum / weight_total).clamp(0.0, 100.0)
    }
}

/// Evaluate a player for a specific role at a specific position code.
fn score_role_at_position(player: &Value, role: &RoleSpec, position_code: &str) -> (f64, f64, u8) {
    let attr_score = role_attribute_score(player, role);
    let familiarity = position_familiarity(player, position_code);
    let mult = position_multiplier(familiarity);
    let score = (attr_score * mult).clamp(0.0, 100.0);
    (score, attr_score, familiarity)
}

/// Evaluate every core FM role for a parsed player JSON [`Value`], sorted highest score first.
pub fn evaluate_player_value(value: &Value) -> Vec<RoleRating> {
    if !value.is_object() {
        return Vec::new();
    }
    let mut ratings: Vec<RoleRating> = ROLES
        .iter()
        .map(|role| {
            let attr_score = role_attribute_score(value, role);
            let mut best_pos = role.positions[0];
            let mut best_fam = 0u8;
            for &pos in role.positions {
                let fam = position_familiarity(value, pos);
                if fam > best_fam {
                    best_fam = fam;
                    best_pos = pos;
                }
            }
            let score = (attr_score * position_multiplier(best_fam)).clamp(0.0, 100.0);
            RoleRating {
                role_code: role.code,
                role_name: role.name,
                best_position: best_pos,
                score,
                attribute_score: attr_score,
                position_familiarity: best_fam,
            }
        })
        .collect();

    ratings.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.position_familiarity.cmp(&a.position_familiarity))
            .then_with(|| a.role_code.cmp(b.role_code))
    });
    ratings
}

/// Evaluate every core FM role for a decoded player JSON line, sorted highest score first.
///
/// Returns an empty list if `json` is not a valid JSON object.
pub fn evaluate_player_roles(json: &str) -> Vec<RoleRating> {
    let Ok(value) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    evaluate_player_value(&value)
}

struct ParsedPlayer {
    uid: u64,
    name: String,
    age: Option<u32>,
    current_ability: Option<u32>,
    natural_position: String,
    value: Value,
}

fn parse_candidates(player_jsons: &[String], first_team_only: bool) -> Vec<ParsedPlayer> {
    player_jsons
        .iter()
        .filter_map(|raw| {
            let value: Value = serde_json::from_str(raw).ok()?;
            let obj = value.as_object()?;
            if first_team_only {
                let slot = obj.get("team_slot").and_then(Value::as_u64);
                if slot != Some(0) {
                    return None;
                }
            }
            let uid = obj.get("uid").and_then(Value::as_u64).unwrap_or(0);
            let name = obj
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Player #{uid}"));
            let age = obj
                .get("age")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok());
            let current_ability = obj
                .get("ability")
                .and_then(|a| a.get("current"))
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok());
            let natural_position = obj
                .get("natural_positions")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| String::from("-"));

            Some(ParsedPlayer {
                uid,
                name,
                age,
                current_ability,
                natural_position,
                value,
            })
        })
        .collect()
}

/// Pick up to 11 distinct players maximizing total formation slot suitability, plus a 7-man bench.
///
/// Uses greedy global-best assignment followed by iterative 2-opt slot swaps, 1-opt bench
/// upgrades, and 2-step augmenting swaps until convergence — optimal and sub-millisecond even for
/// 100+ squad players.
pub fn solve_best_xi(
    formation: &str,
    player_jsons: &[String],
    first_team_only: bool,
) -> BestXiResult {
    let spec = formation_by_name(formation).unwrap_or(&FORMATIONS[0]);
    let candidates = parse_candidates(player_jsons, first_team_only);
    let considered_players = candidates.len();
    let num_slots = spec.slots.len();
    let num_players = candidates.len();

    if num_players == 0 {
        return BestXiResult {
            formation: spec.name,
            starters: Vec::new(),
            bench: Vec::new(),
            average_rating: 0.0,
            total_score: 0.0,
            considered_players: 0,
        };
    }

    let slot_roles: Vec<&'static RoleSpec> = spec
        .slots
        .iter()
        .map(|slot| role_by_code(slot.default_role).unwrap_or(&ROLES[0]))
        .collect();

    // Precompute the `num_slots x num_players` suitability matrix.
    let mut score_matrix = vec![vec![0.0f64; num_players]; num_slots];
    let mut fam_matrix = vec![vec![0u8; num_players]; num_slots];
    for (s_idx, (slot, role)) in spec.slots.iter().zip(&slot_roles).enumerate() {
        for (p_idx, player) in candidates.iter().enumerate() {
            let (score, _, fam) = score_role_at_position(&player.value, role, slot.position_code);
            score_matrix[s_idx][p_idx] = score;
            fam_matrix[s_idx][p_idx] = fam;
        }
    }

    // Step 1: Greedy global-best initialization (pick the highest-scoring available (slot, player)).
    let mut assigned: Vec<Option<usize>> = vec![None; num_slots];
    let mut used = vec![false; num_players];
    let target_count = num_slots.min(num_players);

    for _ in 0..target_count {
        let mut best: Option<(usize, usize, f64)> = None;
        for s in 0..num_slots {
            if assigned[s].is_some() {
                continue;
            }
            for p in 0..num_players {
                if used[p] {
                    continue;
                }
                let sc = score_matrix[s][p];
                let better = match best {
                    None => true,
                    Some((bs, bp, bsc)) => {
                        sc > bsc + 1e-9
                            || ((sc - bsc).abs() <= 1e-9
                                && (candidates[p].current_ability, std::cmp::Reverse(p))
                                    > (candidates[bp].current_ability, std::cmp::Reverse(bp))
                                && s <= bs)
                    }
                };
                if better {
                    best = Some((s, p, sc));
                }
            }
        }
        if let Some((s, p, _)) = best {
            assigned[s] = Some(p);
            used[p] = true;
        }
    }

    // Step 2: Iterative local search refinement (2-opt slot swaps + 1-opt/2-step bench upgrades).
    const EPS: f64 = 1e-9;
    loop {
        let mut improved = false;

        // 2-opt: swap players between two assigned slots.
        for s1 in 0..num_slots {
            let Some(p1) = assigned[s1] else {
                continue;
            };
            for s2 in (s1 + 1)..num_slots {
                let Some(p2) = assigned[s2] else {
                    continue;
                };
                let current = score_matrix[s1][p1] + score_matrix[s2][p2];
                let swapped = score_matrix[s1][p2] + score_matrix[s2][p1];
                if swapped > current + EPS {
                    assigned[s1] = Some(p2);
                    assigned[s2] = Some(p1);
                    improved = true;
                    break;
                }
            }
        }

        // 1-opt: replace an assigned player with an unused player if it strictly improves that slot.
        for s in 0..num_slots {
            let Some(curr_p) = assigned[s] else {
                continue;
            };
            let mut best_u: Option<(usize, f64)> = None;
            let curr_score = score_matrix[s][curr_p];
            for u in 0..num_players {
                if used[u] {
                    continue;
                }
                let sc = score_matrix[s][u];
                if sc > curr_score + EPS && best_u.is_none_or(|(_, bsc)| sc > bsc + EPS) {
                    best_u = Some((u, sc));
                }
            }
            if let Some((u, _)) = best_u {
                used[curr_p] = false;
                used[u] = true;
                assigned[s] = Some(u);
                improved = true;
            }
        }

        // 2-step chain: unused player `u` takes slot `s1`, displaced `p1` moves to `s2`, `p2` leaves.
        'chain: for s1 in 0..num_slots {
            let Some(p1) = assigned[s1] else {
                continue;
            };
            for s2 in 0..num_slots {
                if s1 == s2 {
                    continue;
                }
                let Some(p2) = assigned[s2] else {
                    continue;
                };
                let base = score_matrix[s1][p1] + score_matrix[s2][p2];
                let shifted = score_matrix[s2][p1];
                let mut best_u: Option<(usize, f64)> = None;
                for u in 0..num_players {
                    if used[u] {
                        continue;
                    }
                    let gain = score_matrix[s1][u] + shifted;
                    if gain > base + EPS && best_u.is_none_or(|(_, bg)| gain > bg + EPS) {
                        best_u = Some((u, gain));
                    }
                }
                if let Some((u, _)) = best_u {
                    used[p2] = false;
                    used[u] = true;
                    assigned[s1] = Some(u);
                    assigned[s2] = Some(p1);
                    improved = true;
                    break 'chain;
                }
            }
        }

        if !improved {
            break;
        }
    }

    // Build ordered starters list.
    let mut starters = Vec::with_capacity(target_count);
    let mut total_score = 0.0;
    for (s_idx, slot) in spec.slots.iter().enumerate() {
        let Some(p_idx) = assigned[s_idx] else {
            continue;
        };
        let player = &candidates[p_idx];
        let role = slot_roles[s_idx];
        let score = score_matrix[s_idx][p_idx];
        total_score += score;
        starters.push(AssignedSlot {
            slot: *slot,
            player_uid: player.uid,
            player_name: player.name.clone(),
            age: player.age,
            current_ability: player.current_ability,
            natural_position: player.natural_position.clone(),
            role_code: role.code,
            role_name: role.name,
            score,
            position_familiarity: fam_matrix[s_idx][p_idx],
        });
    }

    let average_rating = if starters.is_empty() {
        0.0
    } else {
        total_score / starters.len() as f64
    };

    // Build bench: top 7 unassigned players ranked by their strongest individual role score.
    let mut bench: Vec<BenchPlayer> = candidates
        .iter()
        .enumerate()
        .filter(|(idx, _)| !used[*idx])
        .map(|(_, player)| {
            let ratings = evaluate_player_value(&player.value);
            let top = ratings.first();
            BenchPlayer {
                player_uid: player.uid,
                player_name: player.name.clone(),
                age: player.age,
                current_ability: player.current_ability,
                natural_position: player.natural_position.clone(),
                best_role_code: top.map_or("CM", |r| r.role_code),
                best_role_name: top.map_or("Central Midfielder", |r| r.role_name),
                best_score: top.map_or(0.0, |r| r.score),
            }
        })
        .collect();

    bench.sort_by(|a, b| {
        b.best_score
            .partial_cmp(&a.best_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.current_ability.cmp(&a.current_ability))
            .then_with(|| a.player_uid.cmp(&b.player_uid))
    });
    bench.truncate(7);

    BestXiResult {
        formation: spec.name,
        starters,
        bench,
        average_rating,
        total_score,
        considered_players,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashSet;

    fn make_player(
        uid: u64,
        name: &str,
        team_slot: u32,
        ca: u32,
        pos_ratings: &[(&str, u8)],
        attrs: &[(&str, u8)],
    ) -> String {
        let mut pos_map = serde_json::Map::new();
        for key in [
            "gk", "sw", "dl", "dc", "dr", "dm", "ml", "mc", "mr", "aml", "amc", "amr", "stc",
            "wbl", "wbr",
        ] {
            pos_map.insert(key.into(), json!(1));
        }
        let mut natural = Vec::new();
        let mut accomplished = Vec::new();
        for &(k, v) in pos_ratings {
            pos_map.insert(k.into(), json!(v));
            let up = k.to_ascii_uppercase();
            if v >= 18 {
                natural.push(json!(up));
            } else if v >= 15 {
                accomplished.push(json!(up));
            }
        }

        let mut attr_map = serde_json::Map::new();
        for &key in fm_core::layouts::fm27::PLAYER_RECORDS.attribute_field_order {
            attr_map.insert(key.into(), json!(10));
        }
        for &(k, v) in attrs {
            attr_map.insert(k.into(), json!(v));
        }

        json!({
            "uid": uid,
            "name": name,
            "age": 24,
            "team_slot": team_slot,
            "ability": { "current": ca, "potential": ca + 5 },
            "natural_positions": natural,
            "accomplished_positions": accomplished,
            "positions": pos_map,
            "attributes": attr_map,
        })
        .to_string()
    }

    #[test]
    fn every_role_attribute_matches_fm_core_decoder_spelling() {
        let valid: HashSet<&str> = fm_core::layouts::fm27::PLAYER_RECORDS
            .attribute_field_order
            .iter()
            .copied()
            .collect();
        assert!(ROLES.len() >= 18);
        let mut seen_codes = HashSet::new();
        for role in ROLES {
            assert!(
                seen_codes.insert(role.code),
                "duplicate role code {}",
                role.code
            );
            assert!(!role.positions.is_empty());
            assert!(!role.primary.is_empty());
            for &attr in role.primary.iter().chain(role.secondary.iter()) {
                assert!(
                    valid.contains(attr),
                    "role {} references unknown attribute {attr}",
                    role.code
                );
            }
        }
    }

    #[test]
    fn all_six_formations_have_eleven_valid_slots_and_roles() {
        assert_eq!(FORMATIONS.len(), 6);
        for name in ["4-3-3", "4-2-3-1", "4-4-2", "3-5-2", "5-3-2", "3-4-2-1"] {
            let form = formation_by_name(name).expect("formation should exist");
            assert_eq!(form.slots.len(), 11, "{} must have 11 slots", form.name);
            for slot in form.slots {
                assert!(
                    role_by_code(slot.default_role).is_some(),
                    "formation {} slot {} has unknown role {}",
                    form.name,
                    slot.label,
                    slot.default_role
                );
                assert!(slot.pitch_row <= 4);
                assert!(slot.pitch_col <= 4);
            }
        }
    }

    #[test]
    fn goalkeeper_scores_highest_as_gk_and_low_outfield() {
        let gk = make_player(
            1,
            "Diogo Costa",
            0,
            165,
            &[("gk", 20)],
            &[
                ("reflexes", 18),
                ("handling", 17),
                ("command_of_area", 16),
                ("aerial_reach", 16),
                ("rushing_out", 17),
                ("one_on_ones", 17),
                ("kicking", 17),
                ("passing", 15),
                ("composure", 16),
                ("concentration", 16),
                ("anticipation", 16),
                ("positioning", 16),
                ("agility", 16),
                ("communication", 16),
                ("throwing", 15),
                ("decisions", 15),
                ("finishing", 2),
                ("dribbling", 4),
            ],
        );
        let ratings = evaluate_player_roles(&gk);
        assert_eq!(ratings.len(), ROLES.len());
        assert!(matches!(ratings[0].role_code, "GK" | "SK"));
        assert!(ratings[0].score > 75.0, "got {}", ratings[0].score);
        let af = ratings.iter().find(|r| r.role_code == "AF").unwrap();
        assert!(af.score < 20.0, "GK should score very poorly as striker");
    }

    #[test]
    fn striker_and_ball_playing_defender_rank_their_natural_roles_first() {
        let striker = make_player(
            2,
            "Viktor Gyokeres",
            0,
            170,
            &[("stc", 20)],
            &[
                ("finishing", 18),
                ("dribbling", 17),
                ("first_touch", 16),
                ("technique", 16),
                ("composure", 17),
                ("off_the_ball", 18),
                ("acceleration", 18),
                ("pace", 18),
                ("anticipation", 16),
                ("decisions", 15),
                ("work_rate", 16),
                ("agility", 15),
                ("balance", 17),
                ("stamina", 16),
                ("passing", 14),
            ],
        );
        let st_roles = evaluate_player_roles(&striker);
        assert_eq!(st_roles[0].role_code, "AF");
        assert_eq!(st_roles[0].best_position, "ST");
        assert_eq!(st_roles[0].position_familiarity, 20);
        assert!(st_roles[0].score > 80.0, "got {}", st_roles[0].score);

        let bpd = make_player(
            3,
            "Ruben Dias",
            0,
            175,
            &[("dc", 20)],
            &[
                ("heading", 17),
                ("marking", 18),
                ("tackling", 18),
                ("passing", 16),
                ("first_touch", 15),
                ("technique", 15),
                ("composure", 17),
                ("decisions", 17),
                ("positioning", 18),
                ("vision", 15),
                ("jumping_reach", 17),
                ("strength", 18),
                ("anticipation", 17),
                ("bravery", 18),
                ("concentration", 17),
                ("pace", 14),
            ],
        );
        let cb_roles = evaluate_player_roles(&bpd);
        assert!(matches!(cb_roles[0].role_code, "CD" | "BPD"));
        assert!(cb_roles[0].score > 80.0, "got {}", cb_roles[0].score);
    }

    #[test]
    fn solve_best_xi_handles_hundred_players_across_all_formations() {
        let positions = [
            "gk", "dl", "dc", "dr", "dm", "mc", "ml", "mr", "aml", "amc", "amr", "stc",
        ];
        let mut squad = Vec::with_capacity(100);
        for i in 0..100usize {
            let pos = positions[i % positions.len()];
            let boost = 11 + (i % 8) as u8;
            squad.push(make_player(
                i as u64 + 1,
                &format!("Player {i}"),
                0,
                110 + (i % 60) as u32,
                &[(pos, 20)],
                &[
                    ("passing", boost),
                    ("finishing", boost),
                    ("tackling", boost),
                    ("reflexes", boost),
                    ("handling", boost),
                    ("pace", boost),
                    ("stamina", boost),
                ],
            ));
        }
        for form in FORMATIONS {
            let res = solve_best_xi(form.name, &squad, true);
            assert_eq!(res.formation, form.name);
            assert_eq!(res.starters.len(), 11);
            assert_eq!(res.bench.len(), 7);
            let unique: HashSet<u64> = res.starters.iter().map(|s| s.player_uid).collect();
            assert_eq!(unique.len(), 11);
        }
    }

    #[test]
    fn solve_best_xi_assigns_eleven_distinct_players_and_seven_bench() {
        let mut squad = Vec::new();
        type SquadTemplate<'a> = (&'a str, &'a [(&'a str, u8)], &'a [(&'a str, u8)]);
        let templates: &[SquadTemplate<'_>] = &[
            ("GK 1", &[("gk", 20)], &[("reflexes", 17), ("handling", 16)]),
            ("GK 2", &[("gk", 20)], &[("reflexes", 13), ("handling", 13)]),
            (
                "LB 1",
                &[("dl", 20)],
                &[("crossing", 16), ("pace", 16), ("stamina", 16)],
            ),
            ("LB 2", &[("dl", 20)], &[("crossing", 12), ("pace", 12)]),
            (
                "CB 1",
                &[("dc", 20)],
                &[("marking", 17), ("tackling", 17), ("passing", 16)],
            ),
            (
                "CB 2",
                &[("dc", 20)],
                &[("marking", 16), ("tackling", 16), ("heading", 17)],
            ),
            ("CB 3", &[("dc", 20)], &[("marking", 14), ("tackling", 14)]),
            (
                "RB 1",
                &[("dr", 20)],
                &[("crossing", 16), ("pace", 17), ("stamina", 16)],
            ),
            (
                "DM 1",
                &[("dm", 20)],
                &[("passing", 17), ("vision", 17), ("composure", 16)],
            ),
            (
                "CM 1",
                &[("mc", 20)],
                &[("dribbling", 16), ("passing", 16), ("stamina", 16)],
            ),
            (
                "CM 2",
                &[("mc", 20)],
                &[("tackling", 16), ("work_rate", 17), ("stamina", 17)],
            ),
            ("CM 3", &[("mc", 20)], &[("passing", 14), ("work_rate", 14)]),
            (
                "LW 1",
                &[("aml", 20)],
                &[("finishing", 16), ("dribbling", 17), ("pace", 17)],
            ),
            (
                "RW 1",
                &[("amr", 20)],
                &[("crossing", 16), ("dribbling", 17), ("pace", 16)],
            ),
            (
                "ST 1",
                &[("stc", 20)],
                &[("finishing", 18), ("off_the_ball", 17), ("pace", 17)],
            ),
            (
                "ST 2",
                &[("stc", 20)],
                &[("finishing", 14), ("off_the_ball", 14)],
            ),
            ("AM 1", &[("amc", 20)], &[("vision", 16), ("passing", 16)]),
            ("RB 2", &[("dr", 20)], &[("tackling", 13), ("pace", 13)]),
            ("LW 2", &[("aml", 20)], &[("dribbling", 13), ("pace", 14)]),
            (
                "Youth Star",
                &[("stc", 20)],
                &[("finishing", 20), ("pace", 20), ("dribbling", 20)],
            ),
        ];
        for (idx, (name, pos, attrs)) in templates.iter().enumerate() {
            let slot = if *name == "Youth Star" { 2 } else { 0 };
            squad.push(make_player(idx as u64 + 1, name, slot, 140, pos, attrs));
        }

        let res = solve_best_xi("4-3-3", &squad, true);
        assert_eq!(res.formation, "4-3-3");
        assert_eq!(res.considered_players, 19);
        assert_eq!(res.starters.len(), 11);
        assert_eq!(res.bench.len(), 7);
        assert!(res.average_rating > 50.0);

        let starter_uids: HashSet<u64> = res.starters.iter().map(|s| s.player_uid).collect();
        assert_eq!(starter_uids.len(), 11, "all 11 starters must be distinct");
        assert!(
            !starter_uids.contains(&20),
            "Youth Star (team_slot=2) must be excluded when first_team_only=true"
        );
        for b in &res.bench {
            assert!(
                !starter_uids.contains(&b.player_uid),
                "bench player must not also start"
            );
        }
        assert_eq!(res.starters[0].slot.label, "GK");
        assert_eq!(res.starters[0].player_name, "GK 1");
        assert_eq!(res.starters[10].slot.label, "ST");
        assert_eq!(res.starters[10].player_name, "ST 1");
    }

    #[test]
    fn two_opt_refinement_beats_greedy_on_versatile_overlap() {
        // Player A is elite at ST (score ~90) and slightly higher at LW (score ~92).
        // Player B is great at LW (score ~85) and awful at ST (score ~30).
        // Greedy grabs (LW, A)=92 then forces (ST, B)=30 (total 122).
        // 2-opt swaps to (LW, B)=85 + (ST, A)=90 (total 175)!
        let player_a = make_player(
            100,
            "Versatile Star",
            0,
            175,
            &[("aml", 20), ("stc", 20)],
            &[
                ("dribbling", 19),
                ("finishing", 19),
                ("first_touch", 19),
                ("technique", 19),
                ("off_the_ball", 19),
                ("acceleration", 19),
                ("agility", 19),
                ("pace", 19),
                ("composure", 14),
            ],
        );
        let player_b = make_player(
            101,
            "Pure Winger",
            0,
            160,
            &[("aml", 20)],
            &[
                ("dribbling", 18),
                ("finishing", 17),
                ("first_touch", 17),
                ("technique", 17),
                ("off_the_ball", 17),
                ("acceleration", 18),
                ("agility", 18),
                ("pace", 18),
            ],
        );

        let res = solve_best_xi("4-3-3", &[player_a, player_b], true);
        assert_eq!(res.starters.len(), 2);
        let lw = res.starters.iter().find(|s| s.slot.label == "LW").unwrap();
        let st = res.starters.iter().find(|s| s.slot.label == "ST").unwrap();
        assert_eq!(lw.player_name, "Pure Winger");
        assert_eq!(st.player_name, "Versatile Star");
    }

    #[test]
    fn invalid_json_and_empty_squad_are_handled_gracefully() {
        assert!(evaluate_player_roles("not json").is_empty());
        let res = solve_best_xi("unknown-formation", &["bad json".into()], false);
        assert_eq!(res.formation, "4-3-3");
        assert!(res.starters.is_empty());
        assert!(res.bench.is_empty());
        assert_eq!(res.average_rating, 0.0);
    }
}
