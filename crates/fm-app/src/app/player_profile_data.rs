//! The Football Manager player-profile taxonomy. Keep these names explicit: attributes that
//! happen to be adjacent in the save's byte layout do not belong to the same UI category.
//! The five hidden ratings are intentionally not counted as visible Mental/Physical ratings.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ProfileSection {
    #[default]
    Attributes,
    Info,
    Traits,
    Contract,
}

impl ProfileSection {
    pub const ALL: [Self; 4] = [Self::Attributes, Self::Info, Self::Traits, Self::Contract];

    pub fn label(self) -> &'static str {
        match self {
            Self::Attributes => "Attributes",
            Self::Info => "Info",
            Self::Traits => "Traits",
            Self::Contract => "Contract",
        }
    }

    pub fn scroller_id(self, raw: bool) -> &'static str {
        if raw {
            return "player-profile-raw";
        }
        match self {
            Self::Attributes => "player-profile-attributes-scroll",
            Self::Info => "player-profile-info-scroll",
            Self::Traits => "player-profile-traits-scroll",
            Self::Contract => "player-profile-contract-scroll",
        }
    }
}

pub(crate) struct AttributeGroup {
    pub label: &'static str,
    pub keys: &'static [&'static str],
}

pub(crate) const ATTRIBUTE_GROUPS: [AttributeGroup; 5] = [
    AttributeGroup {
        label: "Technical",
        keys: &[
            "crossing",
            "dribbling",
            "finishing",
            "first_touch",
            "heading",
            "long_shots",
            "marking",
            "passing",
            "tackling",
            "technique",
        ],
    },
    AttributeGroup {
        label: "Mental",
        keys: &[
            "aggression",
            "anticipation",
            "bravery",
            "composure",
            "concentration",
            "decisions",
            "determination",
            "flair",
            "leadership",
            "off_the_ball",
            "positioning",
            "teamwork",
            "vision",
            "work_rate",
        ],
    },
    AttributeGroup {
        label: "Physical",
        keys: &[
            "acceleration",
            "agility",
            "balance",
            "jumping_reach",
            "natural_fitness",
            "pace",
            "stamina",
            "strength",
        ],
    },
    AttributeGroup {
        label: "Goalkeeping",
        keys: &[
            "aerial_reach",
            "command_of_area",
            "communication",
            "eccentricity",
            "handling",
            "kicking",
            "one_on_ones",
            "punching",
            "reflexes",
            "rushing_out",
            "throwing",
        ],
    },
    AttributeGroup {
        label: "Set Pieces",
        keys: &[
            "corners",
            "free_kick_taking",
            "long_throws",
            "penalty_taking",
        ],
    },
];

pub(crate) const HIDDEN_ATTRIBUTES: [&str; 5] = [
    "consistency",
    "dirtiness",
    "important_matches",
    "injury_proneness",
    "versatility",
];

/// FM uses 'Long Shots' and 'Penalty Taking' in its archive; present these as named in the
/// game's newer attribute groups, without changing the stored identifiers.
pub(crate) fn attribute_label(key: &str) -> String {
    match key {
        "long_shots" => "Long Shots".into(),
        "penalty_taking" => "Penalty Taking".into(),
        "one_on_ones" => "One on Ones".into(),
        "rushing_out" => "Rushing Out".into(),
        _ => crate::labels::label(key),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_52_reader_attributes_belong_to_one_correct_group() {
        // Audit against the real FM27 decoder rather than an invented test attribute set.
        let reader = fm_core::layouts::fm27::PLAYER_RECORDS.attribute_field_order;
        let mut grouped = HashSet::new();
        for group in &ATTRIBUTE_GROUPS {
            for &key in group.keys {
                assert!(
                    grouped.insert(key),
                    "attribute {key} was assigned more than once"
                );
            }
        }
        assert_eq!(
            ATTRIBUTE_GROUPS
                .iter()
                .map(|group| group.keys.len())
                .sum::<usize>(),
            47
        );
        for &key in &HIDDEN_ATTRIBUTES {
            assert!(
                grouped.insert(key),
                "hidden attribute {key} is in a visible group"
            );
        }
        assert_eq!(grouped.len(), 52);
        assert_eq!(reader.len(), grouped.len());
        for &key in reader {
            assert!(
                grouped.contains(key),
                "reader field {key} is missing a category"
            );
        }
    }

    #[test]
    fn tabs_have_independent_scroll_ids_and_legible_labels() {
        let mut unique = HashSet::new();
        for tab in ProfileSection::ALL {
            assert!(!tab.label().is_empty());
            assert!(unique.insert(tab.scroller_id(false)));
        }
        assert_ne!(
            ProfileSection::Attributes.scroller_id(true),
            ProfileSection::Attributes.scroller_id(false)
        );
        assert_eq!(attribute_label("one_on_ones"), "One on Ones");
    }
}
