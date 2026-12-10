//! #206/#222: preserve grade types across whole preview rows and ignore country links.
use super::*;
#[test]
fn every_preview_row_keeps_its_own_grade_scale() {
    let grades: Vec<_> = (1..=20)
        .map(|n| (n.to_string(), json!(n)))
        .chain(('A'..='F').flat_map(|letter| {
            ["", "+", "-"].map(|suffix| {
                let s = format!("{letter}{suffix}");
                (s.clone(), json!(s))
            })
        }))
        .collect();
    for offset in 0..grades.len() {
        let mut cells = Vec::new();
        let mut expected = Vec::new();
        for (i, (grade, value)) in grades
            .iter()
            .cycle()
            .skip(offset)
            .take(grades.len())
            .enumerate()
        {
            let pos = format!("Position {i}");
            cells.extend([
                text(Some("text"), &pos, &["position", "View"]),
                text(Some("grade-text"), grade, &["View"]),
            ]);
            expected.push(json!({"position":pos,"grade":value}));
        }
        assert_eq!(
            parse_candidates(&cells)["preview"],
            json!(expected),
            "rotation {offset}"
        );
    }
}
#[test]
fn candidate_identity_and_order_are_invariant_to_nation_link_insertions() {
    let names = ["Jordan", "Alex", "Rui", "René"];
    for mask in 0u8..16 {
        let mut cells = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let make = |value: &str, role| {
                text(
                    Some("primary-text"),
                    &format!("<link=\"0\">{value}</link>"),
                    &[role, "View"],
                )
            };
            // Both a homonym and a country with no matching player, before or after.
            let noise = [make(name, "NationLink"), make("Wales", "NationLink")];
            let p = make(name, "player-name-button-template");
            if mask & (1 << i) == 0 {
                cells.extend(noise);
                cells.push(p)
            } else {
                cells.push(p);
                cells.extend(noise)
            }
        }
        let result = parse_candidates(&cells);
        assert_eq!(result["stage"], "candidates");
        assert_eq!(result["candidates"], json!(names), "mask={mask:04b}");
    }
}
