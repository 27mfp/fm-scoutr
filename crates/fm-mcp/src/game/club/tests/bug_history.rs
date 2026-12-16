//! #205: column slots, visual direction and enumeration order are independent.
use super::{Element, el};
use crate::game::club::parse_standings_tables;
use serde_json::json;

#[test]
fn standings_preserve_stat_identity_across_column_and_traversal_permutations() {
    // All 5! orders of five confusable stats, in both languages and both header directions.
    for permutation in 0..120 {
        let mut order = [0, 1, 2, 3, 4];
        let mut rank = permutation;
        for i in (1..5).rev() {
            order.swap(i, rank % (i + 1));
            rank /= i + 1;
        }
        for (locale, labels) in [
            ("PT", ["J", "V", "E", "D", "GM"]),
            ("EN", ["Pld", "W", "D", "L", "For"]),
        ] {
            for reverse in [false, true] {
                let headers = ["Pos", if locale == "PT" { "Equipa" } else { "Team" }]
                    .into_iter()
                    .chain(order.iter().map(|&i| labels[i]))
                    .collect::<Vec<_>>();
                let mut tree: Vec<_> = (0..7)
                    .rev()
                    .map(|i| Element {
                        path: format!("0/header/{}/0", if reverse { 6 - i } else { i }),
                        ..el(None, headers[i], &["column-headers"])
                    })
                    .collect();
                tree.extend([
                    Element {
                        path: "0/rows/0/1/0".into(),
                        ..el(Some("Position"), "3", &[])
                    },
                    Element {
                        path: "0/rows/0/2/0".into(),
                        ..el(Some("primary-text"), "Test FC", &["ClubLink"])
                    },
                ]);
                for i in (0..5).rev() {
                    let stats = ["17", "11", "4", "2", "29"];
                    tree.push(Element {
                        path: format!("0/rows/0/{}/0", 3 + i),
                        ..el(None, stats[order[i]], &[])
                    });
                }
                let tables = parse_standings_tables(&tree, &[]);
                assert_eq!(
                    tables[0].2,
                    [
                        json!({"position":"3","team":"Test FC","played":"17","won":"11","drawn":"4","lost":"2","goals_for":"29","points":null,"goal_difference":null})
                    ],
                    "{locale}, reverse={reverse}, order={order:?}"
                );
            }
        }
    }
}

// #209: stale stage labels in tabs/tooltips cannot turn an empty league into a knockout.
#[test]
fn the_current_stage_is_independent_of_unselected_and_future_round_names() {
    use crate::game::club::knockout_stage_label;
    for label in ["Oitavos de final", "Knockout Phase Play-offs"] {
        for active in [true, false] {
            for rotation in 0..4 {
                let mut candidate = el(Some("CurrentStageName"), label, &[]);
                candidate.shown = active;
                let mut tree = [
                    el(Some("RoundName"), "Final", &["FutureFixture"]),
                    el(
                        Some("StageName"),
                        "Quarter-finals",
                        &["CompetitionStageTabs"],
                    ),
                    el(Some("CurrentStageName"), "Final", &["FloatingElement"]),
                    candidate,
                ];
                tree.rotate_left(rotation);
                assert_eq!(
                    knockout_stage_label(&tree).as_deref(),
                    active.then_some(label)
                );
            }
        }
    }
}
