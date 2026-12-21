//! Offline FM attribute-based Role Suitability & Best XI engine.
//!
//! Flat stack-array deserialization, pre-indexed `OnceLock` role tables, and exact Hungarian assignment.

use serde::Deserialize;
use serde_json::Value;
use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoleSpec {
    pub code: &'static str,
    pub name: &'static str,
    pub positions: &'static str,
    pub primary: &'static str,
    pub secondary: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RoleRating {
    pub role_code: &'static str,
    pub role_name: &'static str,
    pub best_position: &'static str,
    pub score: f64,
    pub attribute_score: f64,
    pub position_familiarity: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormationSlot {
    pub label: &'static str,
    pub position_code: &'static str,
    pub default_role: &'static str,
    pub pitch_row: u8,
    pub pitch_col: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormationSpec {
    pub name: &'static str,
    pub slots: &'static [FormationSlot],
}

#[derive(Debug, Clone, PartialEq)]
pub struct AssignedSlot {
    pub slot: FormationSlot,
    pub player_uid: u64,
    pub unique_id: Option<i64>,
    pub player_name: String,
    pub age: Option<u32>,
    pub current_ability: Option<u32>,
    pub natural_position: String,
    pub role_code: &'static str,
    pub role_name: &'static str,
    pub score: f64,
    pub position_familiarity: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BenchPlayer {
    pub player_uid: u64,
    pub unique_id: Option<i64>,
    pub player_name: String,
    pub age: Option<u32>,
    pub current_ability: Option<u32>,
    pub natural_position: String,
    pub best_role_code: &'static str,
    pub best_role_name: &'static str,
    pub best_score: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BestXiResult {
    pub formation: &'static str,
    pub starters: Vec<AssignedSlot>,
    pub bench: Vec<BenchPlayer>,
    pub average_rating: f64,
    pub total_score: f64,
    pub considered_players: usize,
}

struct CompiledRole {
    code: &'static str,
    name: &'static str,
    positions: Vec<(usize, &'static str)>,
    primary: Vec<u8>,
    secondary: Vec<u8>,
}

struct FlatPlayer {
    uid: u64,
    unique_id: Option<i64>,
    name: String,
    age: Option<u32>,
    current_ability: Option<u32>,
    natural_position: String,
    team_slot: Option<u64>,
    attrs: [f32; ALL_ATTRS],
    fam: [u8; TOTAL_POS],
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawAbility {
    current: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawPlayerJson {
    uid: Option<u64>,
    unique_id: Option<i64>,
    name: Option<String>,
    age: Option<u64>,
    team_slot: Option<u64>,
    ability: Option<RawAbility>,
    positions: Option<RawPositions>,
    natural_positions: Option<Vec<Value>>,
    accomplished_positions: Option<Vec<Value>>,
    attributes: Option<RawAttrs>,
}

struct RawPositions {
    non_empty: bool,
    raw: [Option<u8>; TOTAL_POS],
}

macro_rules! roles_table {
    ($( ($c:literal, $n:literal, $p:literal, $pri:literal, $sec:literal) ),* $(,)?) => {
        pub const ROLES: &[RoleSpec] = &[$( RoleSpec { code: $c, name: $n, positions: $p, primary: $pri, secondary: $sec } ),*];
    };
}

roles_table! {
    ("GK", "Goalkeeper", "GK", "reflexes,handling,aerial_reach,command_of_area,positioning,concentration,agility", "communication,kicking,one_on_ones,throwing,anticipation,decisions"),
    ("SK", "Sweeper Keeper", "GK", "reflexes,handling,rushing_out,one_on_ones,command_of_area,anticipation,composure,concentration,kicking,passing", "aerial_reach,communication,first_touch,throwing,decisions,positioning,vision,acceleration,agility"),
    ("CD", "Central Defender", "DC", "heading,marking,tackling,positioning,anticipation,concentration,decisions,jumping_reach,strength", "aggression,bravery,composure,pace"),
    ("BPD", "Ball Playing Defender", "DC", "heading,marking,tackling,passing,first_touch,technique,composure,decisions,positioning,vision,jumping_reach,strength", "anticipation,bravery,concentration,pace"),
    ("FB", "Full-Back", "DL,DR", "marking,tackling,crossing,anticipation,concentration,positioning,teamwork,work_rate,stamina,pace", "dribbling,passing,technique,decisions,acceleration,natural_fitness"),
    ("WB", "Wing-Back", "DL,DR,WBL,WBR", "crossing,dribbling,marking,tackling,off_the_ball,teamwork,work_rate,acceleration,pace,stamina", "first_touch,passing,technique,anticipation,concentration,decisions,positioning,agility,balance,natural_fitness"),
    ("DM", "Defensive Midfielder", "DM", "tackling,marking,positioning,anticipation,concentration,decisions,teamwork,work_rate,stamina", "passing,first_touch,aggression,bravery,composure,strength"),
    ("DLP", "Deep Lying Playmaker", "DM,MC", "first_touch,passing,technique,composure,decisions,teamwork,vision", "anticipation,off_the_ball,positioning,balance,tackling"),
    ("BBM", "Box-to-Box Midfielder", "MC", "passing,tackling,off_the_ball,work_rate,teamwork,stamina,natural_fitness", "dribbling,finishing,first_touch,long_shots,technique,anticipation,composure,decisions,positioning,acceleration,balance,pace,strength"),
    ("CM", "Central Midfielder", "MC", "first_touch,passing,tackling,decisions,teamwork,work_rate,stamina", "technique,anticipation,composure,concentration,off_the_ball,positioning,vision"),
    ("AP", "Advanced Playmaker", "MC,AMC,AML,AMR", "dribbling,first_touch,passing,technique,composure,decisions,flair,off_the_ball,teamwork,vision", "anticipation,agility"),
    ("MEZ", "Mezzala", "MC", "dribbling,passing,technique,decisions,off_the_ball,work_rate,acceleration,stamina", "finishing,first_touch,long_shots,tackling,anticipation,composure,flair,vision,balance"),
    ("W", "Winger", "ML,MR,AML,AMR", "crossing,dribbling,technique,acceleration,agility,pace", "first_touch,passing,flair,off_the_ball,stamina,work_rate"),
    ("IW", "Inverted Winger", "ML,MR,AML,AMR", "crossing,dribbling,passing,technique,acceleration,agility,pace", "first_touch,long_shots,anticipation,composure,decisions,flair,off_the_ball,vision,balance,stamina"),
    ("IF", "Inside Forward", "AML,AMR", "dribbling,finishing,first_touch,technique,off_the_ball,acceleration,agility,pace", "long_shots,passing,anticipation,composure,flair,balance"),
    ("AM", "Attacking Midfielder", "AMC", "first_touch,long_shots,passing,technique,anticipation,decisions,flair,off_the_ball,vision", "dribbling,finishing,composure,agility"),
    ("AF", "Advanced Forward", "ST", "dribbling,finishing,first_touch,technique,composure,off_the_ball,acceleration,pace", "passing,anticipation,decisions,work_rate,agility,balance,stamina"),
    ("DLF", "Deep Lying Forward", "ST", "first_touch,passing,technique,composure,decisions,off_the_ball,teamwork,vision,balance,strength", "dribbling,finishing,anticipation,flair"),
    ("PF", "Pressing Forward", "ST", "aggression,anticipation,bravery,decisions,teamwork,work_rate,acceleration,pace,stamina", "finishing,first_touch,composure,concentration,off_the_ball,agility,balance,natural_fitness,strength"),
}

macro_rules! formations_table {
    ($( $name:literal => [ $( ($l:literal, $p:literal, $r:literal, $row:literal, $col:literal) ),* $(,)? ] ),* $(,)?) => {
        pub const FORMATIONS: &[FormationSpec] = &[$( FormationSpec { name: $name, slots: &[$( FormationSlot { label: $l, position_code: $p, default_role: $r, pitch_row: $row, pitch_col: $col } ),*] } ),*];
    };
}

formations_table! {
    "4-3-3" => [("GK","GK","SK",0,2), ("LB","DL","WB",1,0), ("LCB","DC","BPD",1,1), ("RCB","DC","CD",1,3), ("RB","DR","WB",1,4), ("DM","DM","DLP",2,2), ("LCM","MC","MEZ",2,1), ("RCM","MC","BBM",2,3), ("LW","AML","IF",3,0), ("RW","AMR","IW",3,4), ("ST","ST","AF",4,2)],
    "4-2-3-1" => [("GK","GK","SK",0,2), ("LB","DL","FB",1,0), ("LCB","DC","BPD",1,1), ("RCB","DC","CD",1,3), ("RB","DR","FB",1,4), ("LDM","DM","DLP",2,1), ("RDM","DM","DM",2,3), ("LW","AML","IF",3,0), ("AM","AMC","AP",3,2), ("RW","AMR","IW",3,4), ("ST","ST","AF",4,2)],
    "4-4-2" => [("GK","GK","GK",0,2), ("LB","DL","FB",1,0), ("LCB","DC","CD",1,1), ("RCB","DC","BPD",1,3), ("RB","DR","FB",1,4), ("LM","ML","W",2,0), ("LCM","MC","DLP",2,1), ("RCM","MC","BBM",2,3), ("RM","MR","W",2,4), ("LST","ST","DLF",4,1), ("RST","ST","AF",4,3)],
    "3-5-2" => [("GK","GK","SK",0,2), ("LCB","DC","BPD",1,1), ("CB","DC","CD",1,2), ("RCB","DC","BPD",1,3), ("LWB","DL","WB",2,0), ("DM","DM","DLP",2,2), ("RWB","DR","WB",2,4), ("LCM","MC","MEZ",3,1), ("RCM","MC","BBM",3,3), ("LST","ST","DLF",4,1), ("RST","ST","AF",4,3)],
    "5-3-2" => [("GK","GK","GK",0,2), ("LWB","DL","WB",1,0), ("LCB","DC","CD",1,1), ("CB","DC","BPD",1,2), ("RCB","DC","CD",1,3), ("RWB","DR","WB",1,4), ("LCM","MC","CM",2,1), ("DM","DM","DLP",2,2), ("RCM","MC","BBM",2,3), ("LST","ST","PF",4,1), ("RST","ST","AF",4,3)],
    "3-4-2-1" => [("GK","GK","SK",0,2), ("LCB","DC","BPD",1,1), ("CB","DC","CD",1,2), ("RCB","DC","BPD",1,3), ("LWB","DL","WB",2,0), ("LCM","MC","DLP",2,1), ("RCM","MC","BBM",2,3), ("RWB","DR","WB",2,4), ("LAM","AMC","AP",3,1), ("RAM","AMC","AM",3,3), ("ST","ST","PF",4,2)],
}

pub fn formation_by_name(name: &str) -> Option<&'static FormationSpec> {
    FORMATIONS
        .iter()
        .find(|f| f.name.eq_ignore_ascii_case(name.trim()))
}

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

const TOTAL_POS: usize = 14;
const ALL_POS_TAGS: [&str; TOTAL_POS] = [
    "GK", "DC", "DL", "DR", "WBL", "WBR", "DM", "MC", "ML", "MR", "AMC", "AML", "AMR", "ST",
];

#[inline]
fn pos_index(tag: &str) -> Option<usize> {
    if tag.eq_ignore_ascii_case("STC") {
        return Some(13);
    }
    ALL_POS_TAGS
        .iter()
        .position(|t| t.eq_ignore_ascii_case(tag))
}

const ALL_ATTRS: usize = 39;

macro_rules! attr_match {
    ($( $k:literal => $i:literal ),* $(,)?) => {
        #[inline]
        fn attr_slot(key: &str) -> Option<usize> { Some(match key { $( $k => $i, )* _ => return None }) }
    };
}

attr_match! {
    "reflexes" => 0, "handling" => 1, "aerial_reach" => 2, "command_of_area" => 3,
    "positioning" => 4, "concentration" => 5, "agility" => 6, "communication" => 7,
    "kicking" => 8, "one_on_ones" => 9, "throwing" => 10, "anticipation" => 11,
    "decisions" => 12, "rushing_out" => 13, "composure" => 14, "passing" => 15,
    "first_touch" => 16, "vision" => 17, "acceleration" => 18, "heading" => 19,
    "marking" => 20, "tackling" => 21, "jumping_reach" => 22, "strength" => 23,
    "aggression" => 24, "bravery" => 25, "pace" => 26, "technique" => 27,
    "crossing" => 28, "teamwork" => 29, "work_rate" => 30, "stamina" => 31,
    "dribbling" => 32, "natural_fitness" => 33, "off_the_ball" => 34, "balance" => 35,
    "finishing" => 36, "long_shots" => 37, "flair" => 38,
}

static COMPILED_ROLES: OnceLock<Vec<CompiledRole>> = OnceLock::new();

fn compiled_roles() -> &'static [CompiledRole] {
    COMPILED_ROLES.get_or_init(|| {
        let idx = |s: &str| {
            s.split(',')
                .filter_map(|k| attr_slot(k).map(|i| i as u8))
                .collect()
        };
        ROLES
            .iter()
            .map(|r| CompiledRole {
                code: r.code,
                name: r.name,
                positions: r
                    .positions
                    .split(',')
                    .filter_map(|p| pos_index(p).map(|i| (i, p)))
                    .collect(),
                primary: idx(r.primary),
                secondary: idx(r.secondary),
            })
            .collect()
    })
}

macro_rules! ignore_other_json {
    (@common $d:expr) => {
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str("any json") }
        fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> { Ok($d) }
        fn visit_str<E>(self, _: &str) -> Result<Self::Value, E> { Ok($d) }
        fn visit_unit<E>(self) -> Result<Self::Value, E> { Ok($d) }
        fn visit_none<E>(self) -> Result<Self::Value, E> { Ok($d) }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut s: A) -> Result<Self::Value, A::Error> {
            while s.next_element::<serde::de::IgnoredAny>()?.is_some() {} Ok($d)
        }
    };
    ($d:expr, skip_num) => { ignore_other_json!(@common $d); };
    ($d:expr) => {
        ignore_other_json!(@common $d);
        fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> { Ok($d) }
        fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> { Ok($d) }
        fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> { Ok($d) }
    };
}

macro_rules! json_visitor {
    ($ty:ty, $($body:tt)*) => {
        impl<'de> Deserialize<'de> for $ty {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                struct V;
                impl<'de> serde::de::Visitor<'de> for V { type Value = $ty; $($body)* }
                d.deserialize_any(V)
            }
        }
    };
}

struct OptNum(Option<f64>);
json_visitor! { OptNum,
    ignore_other_json!(OptNum(None), skip_num);
    fn visit_f64<E>(self, v: f64) -> Result<Self::Value, E> { Ok(OptNum(Some(v))) }
    fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E> { Ok(OptNum(Some(v as f64))) }
    fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E> { Ok(OptNum(Some(v as f64))) }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<Self::Value, A::Error> {
        while m.next_entry::<serde::de::IgnoredAny, serde::de::IgnoredAny>()?.is_some() {} Ok(OptNum(None))
    }
}

#[derive(Deserialize)]
struct JsonKey<'a>(#[serde(borrow)] Cow<'a, str>);

json_visitor! { RawPositions,
    ignore_other_json!(RawPositions { non_empty: false, raw: [None; TOTAL_POS] });
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let (mut non_empty, mut raw) = (false, [None; TOTAL_POS]);
        while let Some(JsonKey(key)) = map.next_key()? {
            non_empty = true;
            if let Some(n) = map.next_value::<Value>()?.as_u64() && let Some(idx) = pos_index(&key) {
                let c = n.min(20) as u8;
                raw[idx] = Some(raw[idx].map_or(c, |p: u8| p.max(c)));
            }
        }
        Ok(RawPositions { non_empty, raw })
    }
}

struct RawAttrs([f32; ALL_ATTRS]);
json_visitor! { RawAttrs,
    ignore_other_json!(RawAttrs([f32::NAN; ALL_ATTRS]));
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut out = [f32::NAN; ALL_ATTRS];
        while let Some(JsonKey(key)) = map.next_key()? {
            if let Some(slot) = attr_slot(&key) {
                if let OptNum(Some(n)) = map.next_value()? { out[slot] = (n.clamp(1.0, 20.0) / 20.0 * 100.0) as f32; }
            } else { let _: serde::de::IgnoredAny = map.next_value()?; }
        }
        Ok(RawAttrs(out))
    }
}

fn tag_matches(tag: &str, label: &str, exact: bool) -> bool {
    let t = label.trim();
    match (tag, exact) {
        ("ST" | "STC", true) => t.eq_ignore_ascii_case("ST") || t.eq_ignore_ascii_case("STC"),
        ("ST" | "STC", false) => ["ST", "STC", "STL", "STR"]
            .iter()
            .any(|k| t.eq_ignore_ascii_case(k)),
        ("DL" | "WBL", false) => t.eq_ignore_ascii_case("DL") || t.eq_ignore_ascii_case("WBL"),
        ("DR" | "WBR", false) => t.eq_ignore_ascii_case("DR") || t.eq_ignore_ascii_case("WBR"),
        (other, _) => t.eq_ignore_ascii_case(other),
    }
}

fn resolve_fam_table(
    positions: Option<&RawPositions>,
    natural: Option<&[Value]>,
    accomplished: Option<&[Value]>,
) -> [u8; TOTAL_POS] {
    let has = |list: Option<&[Value]>, tag: &str, exact: bool| {
        list.is_some_and(|l| {
            l.iter()
                .filter_map(Value::as_str)
                .any(|p| tag_matches(tag, p, exact))
        })
    };
    let mut fam = [0u8; TOTAL_POS];
    for (idx, &tag) in ALL_POS_TAGS.iter().enumerate() {
        if let Some(pos) = positions {
            let alias = match idx {
                2 => pos.raw[4],
                3 => pos.raw[5],
                4 => pos.raw[2],
                5 => pos.raw[3],
                _ => None,
            }
            .map(|v| v.saturating_sub(1));
            if let Some(best) = match (pos.raw[idx], alias) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            } {
                fam[idx] = best;
                continue;
            }
            if pos.non_empty {
                fam[idx] = 1;
                continue;
            }
        }
        fam[idx] = if has(natural, tag, true) {
            20
        } else if has(natural, tag, false) {
            18
        } else if has(accomplished, tag, false) {
            16
        } else if natural.is_none() && accomplished.is_none() {
            12
        } else {
            2
        };
    }
    fam
}

impl FlatPlayer {
    fn from_json_str(raw: &str) -> Option<Self> {
        if !raw.trim_start().starts_with('{') {
            return None;
        }
        let p: RawPlayerJson = serde_json::from_str(raw).ok()?;
        let uid = p.uid.unwrap_or(0);
        let fam = resolve_fam_table(
            p.positions.as_ref(),
            p.natural_positions.as_deref(),
            p.accomplished_positions.as_deref(),
        );
        Some(Self {
            uid,
            unique_id: p.unique_id,
            name: p
                .name
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| format!("Player #{uid}")),
            age: p.age.and_then(|v| u32::try_from(v).ok()),
            current_ability: p
                .ability
                .and_then(|a| a.current)
                .and_then(|v| u32::try_from(v).ok()),
            natural_position: p
                .natural_positions
                .as_deref()
                .and_then(|a| a.first()?.as_str())
                .unwrap_or("-")
                .into(),
            team_slot: p.team_slot,
            attrs: p.attributes.map_or([f32::NAN; ALL_ATTRS], |a| a.0),
            fam,
        })
    }

    fn from_value(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        let mut attrs = [f32::NAN; ALL_ATTRS];
        if let Some(amap) = obj.get("attributes").and_then(Value::as_object) {
            for (k, v) in amap {
                if let (Some(slot), Some(n)) = (attr_slot(k), v.as_f64()) {
                    attrs[slot] = (n.clamp(1.0, 20.0) / 20.0 * 100.0) as f32;
                }
            }
        }
        let positions = obj.get("positions").and_then(Value::as_object).map(|pmap| {
            let mut raw = [None; TOTAL_POS];
            for (k, v) in pmap {
                if let (Some(n), Some(idx)) = (v.as_u64(), pos_index(k)) {
                    let c = n.min(20) as u8;
                    raw[idx] = Some(raw[idx].map_or(c, |p: u8| p.max(c)));
                }
            }
            RawPositions {
                non_empty: !pmap.is_empty(),
                raw,
            }
        });
        let fam = resolve_fam_table(
            positions.as_ref(),
            obj.get("natural_positions")
                .and_then(Value::as_array)
                .map(Vec::as_slice),
            obj.get("accomplished_positions")
                .and_then(Value::as_array)
                .map(Vec::as_slice),
        );
        Some(Self {
            uid: obj.get("uid").and_then(Value::as_u64).unwrap_or(0),
            unique_id: obj.get("unique_id").and_then(Value::as_i64),
            name: String::new(),
            age: None,
            current_ability: None,
            natural_position: String::new(),
            team_slot: None,
            attrs,
            fam,
        })
    }

    #[inline]
    fn attr_score(&self, role: &CompiledRole) -> f64 {
        let (mut sum, mut wt) = (0.0, 0.0);
        for (slots, w) in [(&role.primary, 2.0), (&role.secondary, 1.0)] {
            for &s in slots {
                let v = self.attrs[s as usize];
                if !v.is_nan() {
                    sum += f64::from(v) * w;
                    wt += w;
                }
            }
        }
        if wt <= 0.0 {
            0.0
        } else {
            (sum / wt).clamp(0.0, 100.0)
        }
    }

    fn evaluate_roles(&self) -> Vec<RoleRating> {
        let mut ratings: Vec<_> = compiled_roles()
            .iter()
            .map(|r| {
                let attr_score = self.attr_score(r);
                let (best_position, position_familiarity) =
                    r.positions
                        .iter()
                        .fold((r.positions[0].1, 0u8), |(bp, bf), &(i, tag)| {
                            if self.fam[i] > bf {
                                (tag, self.fam[i])
                            } else {
                                (bp, bf)
                            }
                        });
                RoleRating {
                    role_code: r.code,
                    role_name: r.name,
                    best_position,
                    score: (attr_score * position_multiplier(position_familiarity))
                        .clamp(0.0, 100.0),
                    attribute_score: attr_score,
                    position_familiarity,
                }
            })
            .collect();
        ratings.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then(b.position_familiarity.cmp(&a.position_familiarity))
                .then(a.role_code.cmp(b.role_code))
        });
        ratings
    }

    fn best_role(&self) -> (&'static str, &'static str, f64) {
        let mut best: Option<(&'static str, &'static str, f64, u8)> = None;
        for r in compiled_roles() {
            let bf = r
                .positions
                .iter()
                .map(|&(i, _)| self.fam[i])
                .max()
                .unwrap_or(0);
            let score = (self.attr_score(r) * position_multiplier(bf)).clamp(0.0, 100.0);
            if best.is_none_or(|(bc, _, bs, bbf)| {
                score.total_cmp(&bs).then(bf.cmp(&bbf)).then(bc.cmp(r.code))
                    == std::cmp::Ordering::Greater
            }) {
                best = Some((r.code, r.name, score, bf));
            }
        }
        best.map_or(("CM", "Central Midfielder", 0.0), |(c, n, s, _)| (c, n, s))
    }
}

pub fn evaluate_player_value(value: &Value) -> Vec<RoleRating> {
    FlatPlayer::from_value(value).map_or_else(Vec::new, |f| f.evaluate_roles())
}

pub fn score_role_for_json(json: &str, role_code: &str) -> Option<f64> {
    let fp = FlatPlayer::from_json_str(json)?;
    let role = compiled_roles()
        .iter()
        .find(|r| r.code.eq_ignore_ascii_case(role_code.trim()))?;
    let bf = role
        .positions
        .iter()
        .map(|&(i, _)| fp.fam[i])
        .max()
        .unwrap_or(0);
    Some((fp.attr_score(role) * position_multiplier(bf)).clamp(0.0, 100.0))
}

fn hungarian_max(weights: &[Vec<f64>]) -> Vec<usize> {
    let rows = weights.len();
    if rows == 0 {
        return Vec::new();
    }
    let cols = weights[0].len();
    debug_assert!(rows <= cols);
    let max_w = weights.iter().flatten().copied().fold(0.0_f64, f64::max);
    let (mut u, mut v) = (vec![0.0_f64; rows + 1], vec![0.0_f64; cols + 1]);
    let (mut p, mut way) = (vec![0usize; cols + 1], vec![0usize; cols + 1]);
    for i in 1..=rows {
        p[0] = i;
        let mut j0 = 0usize;
        let (mut minv, mut used) = (vec![f64::INFINITY; cols + 1], vec![false; cols + 1]);
        loop {
            used[j0] = true;
            let i0 = p[j0];
            let (mut delta, mut j1) = (f64::INFINITY, 0usize);
            for j in 1..=cols {
                if !used[j] {
                    let cur = (max_w - weights[i0 - 1][j - 1]) - u[i0] - v[j];
                    if cur < minv[j] {
                        minv[j] = cur;
                        way[j] = j0;
                    }
                    if minv[j] < delta {
                        delta = minv[j];
                        j1 = j;
                    }
                }
            }
            for j in 0..=cols {
                if used[j] {
                    u[p[j]] += delta;
                    v[j] -= delta;
                } else {
                    minv[j] -= delta;
                }
            }
            j0 = j1;
            if p[j0] == 0 {
                break;
            }
        }
        while j0 != 0 {
            let j1 = way[j0];
            p[j0] = p[j1];
            j0 = j1;
        }
    }
    let mut result = vec![0usize; rows];
    for j in 1..=cols {
        if p[j] != 0 {
            result[p[j] - 1] = j - 1;
        }
    }
    result
}

pub fn solve_best_xi(
    formation: &str,
    player_jsons: &[String],
    first_team_only: bool,
) -> BestXiResult {
    let spec = formation_by_name(formation).unwrap_or(&FORMATIONS[0]);
    let mut seen = HashSet::new();
    let cands: Vec<FlatPlayer> = player_jsons
        .iter()
        .filter_map(|raw| FlatPlayer::from_json_str(raw))
        .filter(|player| !first_team_only || player.team_slot == Some(0))
        .filter(|player| seen.insert(player.uid))
        .collect();
    let (ns, np) = (spec.slots.len(), cands.len());
    if np == 0 {
        return BestXiResult {
            formation: spec.name,
            starters: vec![],
            bench: vec![],
            average_rating: 0.0,
            total_score: 0.0,
            considered_players: 0,
        };
    }
    let roles = compiled_roles();
    let sroles: Vec<&CompiledRole> = spec
        .slots
        .iter()
        .map(|s| {
            roles
                .iter()
                .find(|r| r.code.eq_ignore_ascii_case(s.default_role))
                .unwrap_or(&roles[0])
        })
        .collect();
    let (mut smat, mut fmat) = (vec![vec![0.0f64; np]; ns], vec![vec![0u8; np]; ns]);
    for (si, (sl, r)) in spec.slots.iter().zip(&sroles).enumerate() {
        let pi = pos_index(sl.position_code);
        for (p_i, pl) in cands.iter().enumerate() {
            let fam = pi.map_or(2, |i| pl.fam[i]);
            (smat[si][p_i], fmat[si][p_i]) = (
                (pl.attr_score(r) * position_multiplier(fam)).clamp(0.0, 100.0),
                fam,
            );
        }
    }
    let (mut assigned, mut used) = (vec![None; ns], vec![false; np]);
    if ns <= np {
        let w: Vec<Vec<f64>> = (0..ns)
            .map(|s| {
                (0..np)
                    .map(|p| {
                        smat[s][p]
                            + f64::from(cands[p].current_ability.unwrap_or(0)) * 1e-10
                            + (np - p) as f64 * 1e-14
                    })
                    .collect()
            })
            .collect();
        for (s, p) in hungarian_max(&w).into_iter().enumerate() {
            (assigned[s], used[p]) = (Some(p), true);
        }
    } else {
        let t: Vec<Vec<f64>> = (0..np)
            .map(|p| (0..ns).map(|s| smat[s][p]).collect())
            .collect();
        for (p, s) in hungarian_max(&t).into_iter().enumerate() {
            (assigned[s], used[p]) = (Some(p), true);
        }
    }
    let (mut starters, mut total_score) = (Vec::with_capacity(ns.min(np)), 0.0);
    for (si, &sl) in spec.slots.iter().enumerate() {
        let Some(pi) = assigned[si] else { continue };
        let (pl, r, score) = (&cands[pi], sroles[si], smat[si][pi]);
        total_score += score;
        starters.push(AssignedSlot {
            slot: sl,
            player_uid: pl.uid,
            unique_id: pl.unique_id,
            player_name: pl.name.clone(),
            age: pl.age,
            current_ability: pl.current_ability,
            natural_position: pl.natural_position.clone(),
            role_code: r.code,
            role_name: r.name,
            score,
            position_familiarity: fmat[si][pi],
        });
    }
    let mut bench: Vec<_> = cands
        .iter()
        .enumerate()
        .filter(|(i, _)| !used[*i])
        .map(|(_, p)| {
            let (best_role_code, best_role_name, best_score) = p.best_role();
            BenchPlayer {
                player_uid: p.uid,
                unique_id: p.unique_id,
                player_name: p.name.clone(),
                age: p.age,
                current_ability: p.current_ability,
                natural_position: p.natural_position.clone(),
                best_role_code,
                best_role_name,
                best_score,
            }
        })
        .collect();
    bench.sort_by(|a, b| {
        b.best_score
            .total_cmp(&a.best_score)
            .then(b.current_ability.cmp(&a.current_ability))
            .then(a.player_uid.cmp(&b.player_uid))
    });
    bench.truncate(7);
    let average_rating = if starters.is_empty() {
        0.0
    } else {
        total_score / starters.len() as f64
    };
    BestXiResult {
        formation: spec.name,
        starters,
        bench,
        average_rating,
        total_score,
        considered_players: np,
    }
}
