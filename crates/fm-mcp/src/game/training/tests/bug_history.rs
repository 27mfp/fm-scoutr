//! #174/#237: every coach/category intersection must survive the UI snapshot.
use super::*;
#[test]
fn every_one_hot_and_one_cold_assignment_stays_in_its_own_cell() {
    use coaches_manage::merge_coaches_and_categories;
    let labels = [
        "Tactical A",
        "Technical A",
        "Tactical B",
        "Technical B",
        "Possession A",
        "Possession B",
        "Goalkeeping",
        "Fitness",
        "Set Pieces",
    ];
    for special in 0..72 {
        for invert in [false, true] {
            let mut texts: Vec<_> = labels
                .iter()
                .enumerate()
                .map(|(c, l)| {
                    element(
                        &format!("0/h/grid/{c}/text"),
                        None,
                        l,
                        None,
                        &["ColumnHeader"],
                    )
                })
                .collect();
            texts.push(element(
                "0/h/pinned/0/text",
                None,
                if invert { "Preparador" } else { "Coach" },
                None,
                &["ColumnHeader"],
            ));
            let mut buttons = Vec::new();
            for (r, coach) in COACH_NAMES.iter().enumerate() {
                texts.push(coach_name(&format!("0/table/{r}/name/text"), coach));
                for c in 0..9 {
                    let on = (r * 9 + c == special) ^ invert;
                    buttons.push(element(
                        &format!("0/table/{r}/cells/{c}/t"),
                        None,
                        "",
                        Some(if on { "true" } else { "false" }),
                        &[],
                    ));
                }
            }
            buttons.rotate_left(special);
            if invert {
                buttons.reverse();
            }
            let (rows, cats) =
                merge_coaches_and_categories(&texts, &buttons, &[], &[], vec![], vec![]);
            assert_eq!(
                cats.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
                labels
            );
            assert_eq!(rows.len(), 8);
            for (r, row) in rows.iter().enumerate() {
                assert_eq!(row.name, COACH_NAMES[r]);
                assert_eq!(row.cells.len(), 9);
                for (c, cell) in row.cells.iter().enumerate() {
                    assert_eq!(
                        (cell.category_index, cell.category.as_str(), cell.assigned),
                        (c, labels[c], (r * 9 + c == special) ^ invert),
                        "r={r} c={c} special={special} invert={invert}"
                    );
                }
            }
        }
    }
}

// #173: remove rendered weeks, not dates. Neighbouring months' days must never alias July.
#[test]
fn calendar_day_keeps_its_date_after_trimming_leading_complete_weeks() {
    let full: Vec<u32> = (29..=30).chain(1..=31).chain(1..=9).collect();
    for omitted in 0..=3 {
        let start = omitted * 7;
        let (weeks, buttons) = grid(&full[start..], &[]);
        let days = calendar_days(&weeks, &buttons);
        for label in ["Julho de 2026", "July 2026"] {
            assert_eq!(calendar_month(Some(label), &days), Some((2026, 7)));
        }
        for d in 1..=31u32 {
            let original = d as usize + 1;
            let found = month_day(&days, (2026, 7), d);
            if original < start {
                assert!(found.is_none());
            } else {
                let local = original - start;
                assert_eq!(
                    found.map(|d| d.header.clone()),
                    Some(format!("G/{}/1/{}/0/0", local / 7, local % 7))
                );
            }
        }
    }
}
