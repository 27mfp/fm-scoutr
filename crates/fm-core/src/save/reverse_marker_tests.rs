use super::rfind_bytes;
use crate::scan::for_each_match;

#[test]
fn reverse_search_preserves_bounded_and_overlapping_matches() {
    let inputs: &[&[u8]] = &[
        b"",
        b"abababababa",
        b"aaaaaaaaaaaaaaaaa",
        b"0123456789abcdef01234",
    ];
    for &buf in inputs {
        for needle in [
            b"".as_slice(),
            b"a",
            b"aa",
            b"aaa",
            b"aba",
            b"56789",
            b"Z",
            buf,
        ] {
            for from in -1..=buf.len() as i64 + 1 {
                for end in -1..=buf.len() as i64 + 1 {
                    let start = from.max(0) as usize;
                    let limit = (end.max(0) as usize).min(buf.len());
                    let reference = buf
                        .get(start..limit)
                        .and_then(|range| {
                            (!needle.is_empty())
                                .then(|| range.windows(needle.len()).rposition(|w| w == needle))
                                .flatten()
                        })
                        .map(|i| (start + i) as i64);
                    assert_eq!(
                        rfind_bytes(buf, needle, from, end),
                        reference,
                        "buf={buf:?} needle={needle:?} [{from},{end})"
                    );
                }
            }
        }
    }
}

#[test]
fn reverse_windows_find_overlapping_matches_across_their_boundaries() {
    // At 512 legal start positions the first two reverse windows start at 384 and 128.
    for at in [0, 1, 126, 127, 128, 129, 382, 383, 384, 385, 510, 511] {
        let mut buf = vec![b'x'; 515];
        buf[at..at + 4].copy_from_slice(b"abab");
        assert_eq!(rfind_bytes(&buf, b"abab", 0, 515), Some(at as i64));
    }
    let buf = vec![b'a'; 1025];
    for len in [1, 4, 128, 129, 300, 1024, 1025, 1026] {
        let needle = vec![b'a'; len];
        for (start, end) in [(0, 1025), (7, 992), (85, 923)] {
            let expected = buf[start..end]
                .windows(len)
                .rposition(|w| w == needle)
                .map(|pos| (pos + start) as i64);
            assert_eq!(
                rfind_bytes(&buf, &needle, start as i64, end as i64),
                expected
            );
        }
    }
}

// Baseline is the implementation at 5aa6bbb; keep it in test code only.
fn forward_last(buf: &[u8], needle: &[u8], from: i64, end: i64) -> Option<i64> {
    let mut found = None;
    for_each_match(
        buf,
        needle,
        from.max(0) as usize,
        end.max(0) as usize,
        &mut |at| {
            found = Some(at as i64);
            true
        },
    );
    found
}

#[test]
#[ignore = "release microbenchmark; no real save needed"]
fn benchmark_reverse_contract_markers() {
    use std::hint::black_box;
    use std::time::Instant;

    // 128 distinct records, each with the 32 KiB staff header search window of FM26/27.
    // Time the first-hit and caller's overlapping retry paths and a worst-case full miss.
    const N: usize = 32768;
    const NEEDLE: &[u8] = &[0x21, 0x43, 0x01, 0];
    type Search = fn(&[u8], &[u8], i64, i64) -> Option<i64>;
    for (case, distances) in [
        ("near", &[96usize][..]),
        ("far", &[N - 96][..]),
        ("miss", &[][..]),
        (
            "eight-retries",
            &[96, 160, 224, 288, 352, 416, 480, 544][..],
        ),
    ] {
        let mut input = vec![0u8; 128 * N];
        let mut state = 0x1273_bc41u32;
        for b in &mut input {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            *b = (state >> 24) as u8;
        }
        for chunk in input.as_chunks_mut::<N>().0 {
            for &d in distances {
                chunk[N - d..N - d + NEEDLE.len()].copy_from_slice(NEEDLE);
            }
        }
        let run = |find: Search| {
            let start = Instant::now();
            let mut checksum = 0usize;
            for chunk in black_box(&input).as_chunks::<N>().0 {
                let mut end = N as i64;
                for _ in 0..distances.len().max(1) {
                    if let Some(at) = find(chunk, black_box(NEEDLE), 0, end) {
                        checksum += at as usize + 1;
                        end = at + NEEDLE.len() as i64 - 1;
                    }
                }
            }
            (start.elapsed(), black_box(checksum))
        };
        let expected = 128 * distances.iter().map(|d| N - d + 1).sum::<usize>();
        let mut samples = [Vec::new(), Vec::new()];
        for round in 0..12 {
            for which in [round % 2, 1 - round % 2] {
                let (t, sum) = run([forward_last as Search, rfind_bytes as Search][which]);
                assert_eq!(sum, expected);
                if round > 0 {
                    samples[which].push(t);
                }
            }
        }
        let [before, after] = samples.map(|mut times| {
            times.sort_unstable();
            times[times.len() / 2]
        });
        eprintln!("{case}: before={before:?} after={after:?} checksum={expected}");
    }
}
