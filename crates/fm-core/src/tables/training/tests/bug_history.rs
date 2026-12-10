//! #189: the little-endian trailer is an issued-number bound and does not consume the next block.
use super::*;
#[test]
fn next_counter_acceptance_depends_on_the_highest_remaining_group_not_count() {
    for number in [1u32, 2, 7, 31, 255, 256, 1024] {
        for next in [0, number - 1, number, number + 1, number + 2, 65536] {
            for empty in [true, false] {
                let groups = if empty {
                    vec![]
                } else {
                    vec![group(layout(), number, "Generated", &[7, 19])]
                };
                let blocks = [
                    with_next_group_number(block(layout(), 11, 0, &[], &groups), next),
                    block(layout(), 13, 0, &[], &[]),
                ];
                let data = section(layout(), &blocks, &[]);
                let got = walk_blocks(&data, &teams(&[11, 13]), layout());
                let valid = empty || number < next;
                assert_eq!(
                    got.is_ok(),
                    valid,
                    "number={number} next={next} empty={empty}"
                );
                if let Ok((rows, counts)) = got {
                    assert_eq!(counts.blocks, 2);
                    assert_eq!(rows[0].next_group_number, Some(next));
                    assert_eq!(rows[1].team_id, 13);
                    assert_eq!(rows[1].next_group_number, Some(0));
                }
            }
        }
    }
}
