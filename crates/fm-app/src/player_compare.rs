//! The read-only player-to-player comparison model.
//!
//! Two archived player profiles are enough: identity comes from the lightweight catalog row that
//! opened the profile, ratings, contract and physical details come from the same JSON the profile
//! drawer already decodes. Nothing here reads the save file or adds a new field mapping.

use std::collections::BTreeMap;

use fm_store::PlayerRow;
use serde_json::{Map, Value};

use crate::app::player_profile_data::{ATTRIBUTE_GROUPS, attribute_label};

/// One player as the comparison shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComparePlayer {
    pub uid: i64,
    pub unique_id: Option<i64>,
    pub name: String,
    pub club_uid: Option<i64>,
    pub club: Option<String>,
    pub age: Option<i64>,
    pub current_ability: i64,
    pub potential_ability: Option<i64>,
    pub position: String,
    /// Attribute key -> FM's 1-20 rating.
    pub attributes: BTreeMap<String, u64>,
    pub wage: Option<u64>,
    pub contract_end: Option<String>,
    pub transfer_value: Option<u64>,
    pub height_cm: Option<u64>,
    pub preferred_foot: Option<&'static str>,
}

/// Two players side by side, in the order the pane draws them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerComparison {
    pub left: ComparePlayer,
    pub right: ComparePlayer,
}

/// One numeric attribute row, with either side missing when the snapshot does not carry it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareRow {
    pub label: String,
    pub left: Option<u64>,
    pub right: Option<u64>,
}

/// One named group of attribute rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareGroup {
    pub label: &'static str,
    pub rows: Vec<CompareRow>,
}

impl ComparePlayer {
    /// Build a comparison player from the catalog row and its archived JSON profile.
    ///
    /// A profile that is not a JSON object is refused; individual missing fields are not.
    pub fn from_profile(row: &PlayerRow, json: &str) -> Result<Self, String> {
        let object = serde_json::from_str::<Value>(json)
            .map_err(|error| format!("the archived profile is not valid JSON: {error}"))?
            .as_object()
            .cloned()
            .ok_or_else(|| String::from("the archived profile is not a JSON object"))?;
        let mut player = Self::from_object(&object);
        player.uid = row.uid;
        player.unique_id = row.unique_id;
        player.name = row.name.clone();
        player.club_uid = row.club_uid;
        player.club = row.club.clone();
        player.age = row.age;
        player.current_ability = row.current_ability;
        player.potential_ability = row.potential_ability;
        // Every position the player is rated for, as the drawer lists them.
        player.position = row.positions.join(", ");
        Ok(player)
    }

    fn from_object(object: &Map<String, Value>) -> Self {
        let attributes = object
            .get("attributes")
            .and_then(Value::as_object)
            .map(|attributes| {
                attributes
                    .iter()
                    .filter_map(|(key, value)| value.as_u64().map(|rating| (key.clone(), rating)))
                    .collect()
            })
            .unwrap_or_default();
        let contract = object.get("contract").and_then(Value::as_object);
        let contract_end = contract
            .and_then(|contract| contract.get("end"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let left = object
            .get("left_foot")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        let right = object
            .get("right_foot")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        let preferred_foot = match (left, right) {
            (0, 0) => None,
            (left, right) if left > right => Some("Left"),
            (left, right) if right > left => Some("Right"),
            _ => Some("Either"),
        };
        Self {
            uid: 0,
            unique_id: None,
            name: String::new(),
            club_uid: None,
            club: None,
            age: None,
            current_ability: 0,
            potential_ability: None,
            position: String::new(),
            attributes,
            wage: contract
                .and_then(|contract| contract.get("wage"))
                .and_then(Value::as_u64),
            contract_end,
            transfer_value: object.get("transfer_value").and_then(Value::as_u64),
            height_cm: object.get("height_cm").and_then(Value::as_u64),
            preferred_foot,
        }
    }

    /// The rating for one attribute key, if this snapshot carries it.
    pub fn rating(&self, key: &str) -> Option<u64> {
        self.attributes.get(key).copied()
    }
}

impl PlayerComparison {
    pub fn new(left: ComparePlayer, right: ComparePlayer) -> Self {
        Self { left, right }
    }

    /// Exchange the two columns.
    pub fn swap(&mut self) {
        std::mem::swap(&mut self.left, &mut self.right);
    }

    /// Every visible attribute group in FM's taxonomy, with both players' values.
    ///
    /// Rows are kept even when neither player has the value, so the two columns stay aligned
    /// and a missing rating is visibly unavailable rather than silently shrinking the table.
    pub fn groups(&self) -> Vec<CompareGroup> {
        ATTRIBUTE_GROUPS
            .iter()
            .map(|group| CompareGroup {
                label: group.label,
                rows: group
                    .keys
                    .iter()
                    .map(|&key| CompareRow {
                        label: attribute_label(key),
                        left: self.left.rating(key),
                        right: self.right.rating(key),
                    })
                    .collect(),
            })
            .collect()
    }
}

/// What choosing a player for comparison does next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionOutcome {
    /// A first player was chosen.
    Candidate(ComparePlayer),
    /// The second player completed the pair.
    Comparison(PlayerComparison),
    /// The chosen player was already selected, so the selection is cleared.
    Cleared,
}

/// Advance the comparison selection by one player.
///
/// A player chosen twice clears the selection; a different player completes it. This is a pure
/// state transition so the drawer's button can be tested without a window.
pub fn choose(candidate: Option<ComparePlayer>, player: ComparePlayer) -> SelectionOutcome {
    match candidate {
        None => SelectionOutcome::Candidate(player),
        Some(candidate) if candidate.uid == player.uid => SelectionOutcome::Cleared,
        Some(candidate) => SelectionOutcome::Comparison(PlayerComparison::new(candidate, player)),
    }
}

/// The drawer's Compare button: its label and a tooltip that says what a click will do in the
/// current selection state. `candidate` is the player already chosen, if any, as (uid, name).
pub fn compare_button_text(candidate: Option<(i64, &str)>, uid: i64) -> (String, String) {
    match candidate {
        Some((chosen, _)) if chosen == uid => (
            String::from("Selected · Compare"),
            String::from("Selected for comparison; click to clear the selection"),
        ),
        Some((_, name)) => (
            format!("Compare with {name}"),
            format!("Open a side-by-side comparison of {name} and this player"),
        ),
        None => (
            String::from("Compare"),
            String::from("Select this player for a side-by-side comparison"),
        ),
    }
}

/// Which side holds the higher value, for the renderer's emphasis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Higher {
    Left,
    Right,
    Equal,
    Neither,
}

/// Compare two optional ratings without treating a missing value as zero.
pub fn higher(left: Option<u64>, right: Option<u64>) -> Higher {
    match (left, right) {
        (Some(left), Some(right)) if left > right => Higher::Left,
        (Some(left), Some(right)) if right > left => Higher::Right,
        (Some(_), Some(_)) => Higher::Equal,
        (Some(_), None) => Higher::Left,
        (None, Some(_)) => Higher::Right,
        (None, None) => Higher::Neither,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(right_wing: bool) -> ComparePlayer {
        let json = format!(
            r#"{{
                "attributes": {{
                    "finishing": 14,
                    "passing": 17,
                    "pace": 16,
                    "one_on_ones": 4,
                    "consistency": 15,
                    "injury_proneness": null
                }},
                "height_cm": 181,
                "left_foot": 3,
                "right_foot": 18,
                "transfer_value": 42000000,
                "contract": {{"wage": 95000, "end": "2029-06-30"}}
            }}"#
        );
        let object = serde_json::from_str::<Value>(&json)
            .unwrap()
            .as_object()
            .unwrap()
            .clone();
        let mut player = ComparePlayer::from_object(&object);
        player.uid = if right_wing { 2 } else { 1 };
        player.name = if right_wing { "Right" } else { "Left" }.into();
        player
    }

    #[test]
    fn the_compare_tooltip_follows_the_selection_state() {
        let (label, tooltip) = compare_button_text(None, 1);
        assert_eq!(label, "Compare");
        assert!(tooltip.starts_with("Select this player"));
        let (label, tooltip) = compare_button_text(Some((1, "Left")), 1);
        assert_eq!(label, "Selected · Compare");
        assert!(tooltip.contains("clear"), "{tooltip}");
        assert!(!tooltip.starts_with("Select this player"));
        let (label, tooltip) = compare_button_text(Some((1, "Left")), 2);
        assert_eq!(label, "Compare with Left");
        assert!(tooltip.contains("Left"), "{tooltip}");
    }

    #[test]
    fn a_profile_extracts_attributes_contract_and_physical_details() {
        let player = sample(false);
        assert_eq!(player.rating("passing"), Some(17));
        assert_eq!(player.rating("consistency"), Some(15));
        assert_eq!(player.rating("injury_proneness"), None);
        assert_eq!(player.wage, Some(95_000));
        assert_eq!(player.contract_end.as_deref(), Some("2029-06-30"));
        assert_eq!(player.transfer_value, Some(42_000_000));
        assert_eq!(player.height_cm, Some(181));
        assert_eq!(player.preferred_foot, Some("Right"));
    }

    #[test]
    fn choosing_advances_from_candidate_to_pair_and_back() {
        let first = sample(false);
        let second = sample(true);
        let outcome = choose(None, first.clone());
        assert_eq!(outcome, SelectionOutcome::Candidate(first.clone()));
        let outcome = choose(Some(first.clone()), second.clone());
        assert!(matches!(outcome, SelectionOutcome::Comparison(_)));
        if let SelectionOutcome::Comparison(pair) = outcome {
            assert_eq!(pair.left.uid, 1);
            assert_eq!(pair.right.uid, 2);
        }
        assert_eq!(
            choose(Some(first), sample(false)),
            SelectionOutcome::Cleared
        );
    }

    #[test]
    fn missing_sections_and_null_values_do_not_panic() {
        let object = serde_json::from_str::<Value>(r#"{"contract":null,"attributes":null}"#)
            .unwrap()
            .as_object()
            .unwrap()
            .clone();
        let player = ComparePlayer::from_object(&object);
        assert!(player.attributes.is_empty());
        assert_eq!(player.wage, None);
        assert_eq!(player.contract_end, None);
        assert_eq!(player.preferred_foot, None);
        assert_eq!(player.rating("passing"), None);
    }

    #[test]
    fn every_visible_attribute_is_grouped_once() {
        let player = sample(false);
        let comparison = PlayerComparison::new(player.clone(), player);
        let groups = comparison.groups();
        assert_eq!(groups.len(), ATTRIBUTE_GROUPS.len());
        let rows: usize = groups.iter().map(|group| group.rows.len()).sum();
        assert_eq!(rows, 47);
        for group in &groups {
            for row in &group.rows {
                assert!(!row.label.is_empty());
            }
        }
    }

    #[test]
    fn swapping_exchanges_the_columns() {
        let mut comparison = PlayerComparison::new(sample(false), sample(true));
        assert_eq!(comparison.left.uid, 1);
        comparison.swap();
        assert_eq!(comparison.left.uid, 2);
        assert_eq!(comparison.right.uid, 1);
    }

    #[test]
    fn missing_ratings_are_not_treated_as_zero() {
        assert_eq!(higher(Some(10), None), Higher::Left);
        assert_eq!(higher(None, Some(10)), Higher::Right);
        assert_eq!(higher(Some(10), Some(10)), Higher::Equal);
        assert_eq!(higher(None, None), Higher::Neither);
        assert_eq!(higher(Some(9), Some(10)), Higher::Right);
    }

    #[test]
    fn equal_feet_are_shown_as_either() {
        let object = serde_json::from_str::<Value>(r#"{"left_foot":12,"right_foot":12}"#)
            .unwrap()
            .as_object()
            .unwrap()
            .clone();
        assert_eq!(
            ComparePlayer::from_object(&object).preferred_foot,
            Some("Either")
        );
    }
}
