//! The column sort the tables share: three clicks a cycle, numbers as numbers.

use crate::panes::sort::{Sort, compare_cells};
use std::cmp::Ordering;

/// The sort state a click on `column` reaches after `clicks` clicks of it.
fn clicked(column: usize, clicks: usize) -> Sort {
    let mut sort = Sort::default();
    for _ in 0..clicks {
        sort = sort.cycle(column);
    }
    sort
}

fn keys(values: [&str; 4]) -> Vec<Option<String>> {
    values
        .iter()
        .map(|value| match *value {
            "" => None,
            value => Some(String::from(value)),
        })
        .collect()
}

#[test]
fn a_header_walks_from_the_tables_own_order_through_both_directions() {
    let sort = Sort::default();
    assert_eq!(sort.column(), None);
    assert_eq!(sort.heading(1, "Club"), "Club");

    let sort = sort.cycle(1);
    assert_eq!(sort.column(), Some(1));
    assert_eq!(sort.heading(1, "Club"), "Club ▲");

    let sort = sort.cycle(1);
    assert_eq!(sort.column(), Some(1));
    assert_eq!(sort.heading(1, "Club"), "Club ▼");

    let sort = sort.cycle(1);
    assert_eq!(
        sort.column(),
        None,
        "the third click left the column sorted"
    );
    assert_eq!(sort.heading(1, "Club"), "Club");
}

#[test]
fn a_click_on_another_column_starts_that_columns_ascending_sort() {
    let sort = clicked(3, 2).cycle(1);
    assert_eq!(sort.column(), Some(1));
    assert_eq!(
        sort.heading(3, "Age"),
        "Age",
        "the column that held the sort still carries an arrow"
    );
    assert_eq!(sort.heading(1, "Club"), "Club ▲");
}

#[test]
fn numbers_are_compared_as_numbers_in_both_directions() {
    let indices = [0, 1, 2, 3];
    let keys = keys(["9", "10", "100", "1"]);
    assert_eq!(clicked(0, 1).order(&indices, &keys), [3, 0, 1, 2]);
    assert_eq!(
        clicked(0, 2).order(&indices, &keys),
        [2, 1, 0, 3],
        "descending compared the cells as text"
    );
}

#[test]
fn a_row_with_no_value_comes_last_whichever_way_the_sort_runs() {
    let indices = [0, 1, 2, 3];
    let keys = keys(["10", "", "9", ""]);
    assert_eq!(
        clicked(0, 1).order(&indices, &keys),
        [2, 0, 1, 3],
        "an ascending sort put a row with no value before one with a value"
    );
    assert_eq!(
        clicked(0, 2).order(&indices, &keys),
        [0, 2, 1, 3],
        "a descending sort led with a row that has no value"
    );
}

#[test]
fn text_is_compared_case_and_accent_folded_and_ties_keep_the_tables_own_order() {
    let indices = [7, 3, 5, 1];
    let keys = keys(["Álvarez", "bo", "alvarez", "Zoe"]);
    assert_eq!(
        clicked(0, 1).order(&indices, &keys),
        [7, 5, 3, 1],
        "the fold or the stable order is wrong"
    );
    assert_eq!(
        clicked(0, 2).order(&indices, &keys),
        [1, 3, 7, 5],
        "reversing the sort reversed equal rows as well"
    );
}

#[test]
fn a_column_with_no_sort_leaves_the_rows_where_the_table_put_them() {
    let indices = [4, 0, 9, 2];
    let keys = keys(["b", "a", "c", ""]);
    assert_eq!(Sort::default().order(&indices, &keys), [4, 0, 9, 2]);
}

#[test]
fn a_value_that_is_not_entirely_a_number_is_compared_as_text() {
    assert_eq!(
        compare_cells(Some("12 cm"), Some("3 cm"), false),
        Ordering::Less
    );
    assert_eq!(
        compare_cells(Some(" 007 "), Some("7"), false),
        Ordering::Equal
    );
    assert_eq!(compare_cells(None, None, false), Ordering::Equal);
}
