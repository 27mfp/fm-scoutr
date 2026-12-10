//! #188: previously opened contract submenus must not leak into newly hovered choices.
use super::*;
#[test]
fn a_new_submenu_owns_its_choices_even_with_multiple_stale_levels() {
    for stale in 0..6 {
        for width in 1..=4 {
            let mk = |depth: usize, c: usize| {
                text(
                    &format!("0/menu/{depth}/{c}/t"),
                    Some("text"),
                    &format!("option {depth}:{c}"),
                    &[],
                )
            };
            let mut elements = Vec::new();
            let mut old = Vec::new();
            for d in 0..=stale {
                let entries: Vec<_> = (0..width).map(|c| mk(d, c)).collect();
                old.push((
                    format!("0/menu/{d}"),
                    entries.iter().filter_map(plain).collect(),
                ));
                elements.extend(entries);
            }
            let own = "0/menu/0";
            let unchanged = offer_terms::levels_of("0/menu", elements.clone());
            assert!(offer_terms::opened_level(&unchanged, own, &old).is_none());
            let added = stale + 1;
            elements.extend((0..width).map(|c| mk(added, c)));
            let levels = offer_terms::levels_of("0/menu", elements);
            let selected = offer_terms::opened_level(&levels, own, &old).expect("a new submenu");
            assert_eq!(
                selected.iter().filter_map(plain).collect::<Vec<_>>(),
                (0..width)
                    .map(|c| format!("option {added}:{c}"))
                    .collect::<Vec<_>>()
            );
        }
    }
}
