//! #204/#218: the unique corroborated walk wins regardless of candidate discovery order.
use super::*;
#[test]
fn club_frame_selection_is_order_independent_and_rejects_ties() {
    for delta in [1, 2, 5, 11] {
        for uid_delta in [1, 13, 257] {
            for ties in [false, true] {
                for shift in 0..4 {
                    for rev in [false, true] {
                        let alternative = if ties {
                            (80, 200)
                        } else {
                            (80 + delta, 200 + uid_delta)
                        };
                        let mut candidates = [
                            (80 - delta, 200),
                            (80, 200 + uid_delta),
                            (80, 200),
                            alternative,
                        ];
                        candidates.rotate_left(shift);
                        if rev {
                            candidates.reverse();
                        }
                        let result = choose_club_table(
                            candidates.len(),
                            candidates.into_iter().map(|(f, u)| framing_rows(f, u)),
                            &[scanned_second_club()],
                            12,
                        );
                        if ties {
                            assert!(
                                result
                                    .err()
                                    .is_some_and(|e| e.to_string().contains("matching=2")),
                                "{candidates:?}"
                            );
                        } else {
                            let found = result.expect("a unique exact boundary/identity");
                            assert_eq!((found[0].footer_start, found[0].unique_id), (80, 200));
                        }
                    }
                }
            }
        }
    }
}
