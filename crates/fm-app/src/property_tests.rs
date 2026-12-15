//! Property-based tests for selected desktop-app regressions and invariants.
//!
//! Uses a zero-dependency deterministic SplitMix64 PRNG with automatic shrinking so `Cargo.lock`
//! stays untouched and every failure reproduces identically across runs.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fm_core::Date;
use fm_store::{CatalogRow, FieldChange, PlayerRow, Snapshot};
use serde_json::json;
use unicode_normalization::UnicodeNormalization;

use crate::app::player_profile_data::{clean_traits, estimate_market_value};
use crate::filters::{
    CSV_HEADER, FilterFields, PlayerFilter, PlayerView, csv_field, csv_line, fold,
};
use crate::graphics::{Graphics, initials};
use crate::panes::club_profile::ClubProfile;
use crate::panes::compare_view::{self, CompareView, PairState, VALUE_EXPANDED, VALUE_PREVIEW};
use crate::panes::manage_forms::{
    TermEntry, encode_entries, encode_int_list, encode_string_list, parse_entries, parse_int_list,
    parse_string_list,
};
use crate::panes::saves_list::{
    group_saves, imported_at, name_units, row_name, written_since_import,
};
use crate::panes::sort::{
    Sort, SortKey, order_by_cells, order_by_i64, order_by_keys, order_by_str_ref, parse_numeric,
};
use crate::panes::squad_view::{self, SquadRow, SquadView};
use crate::panes::staff_profile::StaffProfile;
use crate::panes::tables_view::TablesView;
use crate::panes::tactical_ai::{FORMATIONS, hungarian_max, solve_best_xi};
use crate::player_compare::{ComparePlayer, Higher, SelectionOutcome, choose, higher};
use crate::player_edit::{EditField, EditKind};
use crate::preferences::{DateStyle, Preferences, WagePeriod, Zone, group_thousands};
use crate::saved_filters::{SavedFilter, SavedFilters};
use crate::saves::{SaveEntry, Stamp, stamps_differ};
use crate::shortlist::Shortlist;
use crate::widgets::catalog_table::CatalogTableDelegate;
use crate::widgets::players_table::PlayerTable;
use crate::widgets::table_width::{NAME_ROOM, TRAILING_GUTTER, fill, fit, text_width};

// ---------------------------------------------------------------------------
// Deterministic SplitMix64 PRNG + Shrinking Harness
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn bool(&mut self) -> bool {
        self.next_u64() & 1 == 1
    }
    fn usize(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            (self.next_u64() as usize) % bound
        }
    }
    fn range_i64(&mut self, lo: i64, hi: i64) -> i64 {
        let span = (hi as i128 - lo as i128 + 1) as u128;
        if span == 0 {
            return self.next_u64() as i64;
        }
        (lo as i128 + ((self.next_u64() as u128) % span) as i128) as i64
    }
    fn pick<'a, T>(&mut self, slice: &'a [T]) -> &'a T {
        &slice[self.usize(slice.len())]
    }
    fn ascii_or_unicode(&mut self, max_len: usize) -> String {
        const ALPHABET: &[char] = &[
            'a', 'b', 'Z', '0', '9', ' ', '-', '_', '.', ',', '"', '\'', '=', '+', '@', '\t', '\r',
            '\n', 'á', 'é', 'í', 'ó', 'ú', 'ã', 'õ', 'ç', 'ñ', 'ü', 'ö', 'ß', 'Ł', 'İ', '€', '£',
            '$', '—', '⚽', '中',
        ];
        let len = self.usize(max_len + 1);
        (0..len).map(|_| *self.pick(ALPHABET)).collect()
    }
}

fn check_prop<T: Clone + std::fmt::Debug>(
    name: &str,
    seed: u64,
    cases: usize,
    mut make: impl FnMut(&mut Rng) -> T,
    mut shrink: impl FnMut(&T) -> Vec<T>,
    prop: impl Fn(&T) -> Result<(), String>,
) {
    let mut rng = Rng::new(seed);
    for case in 0..cases {
        let input = make(&mut rng);
        if let Err(mut err) = prop(&input) {
            let mut minimal = input;
            for _ in 0..64 {
                let mut improved = false;
                for cand in shrink(&minimal) {
                    if let Err(e2) = prop(&cand) {
                        minimal = cand;
                        err = e2;
                        improved = true;
                        break;
                    }
                }
                if !improved {
                    break;
                }
            }
            panic!("property `{name}` failed (case {case}, minimal={minimal:?}): {err}");
        }
    }
}

fn shrink_string(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    if chars.is_empty() {
        return out;
    }
    out.push(String::new());
    if chars.len() > 1 {
        let half = chars.len() / 2;
        out.push(chars[..half].iter().collect());
        out.push(chars[half..].iter().collect());
        out.push(chars[1..].iter().collect());
        out.push(chars[..chars.len() - 1].iter().collect());
    }
    out
}

fn mk_player(uid: i64, name: &str, club_uid: Option<i64>, club_gender: Option<i64>) -> PlayerRow {
    PlayerRow {
        uid,
        unique_id: Some(uid + 10_000),
        name: name.into(),
        club_uid,
        club: club_uid.map(|c| format!("Club {c}")),
        club_gender,
        nation_id: Some(1),
        age: Some(22),
        current_ability: 120,
        potential_ability: Some(150),
        wage: Some(10_000),
        contract_end: Some("2028-06-30".into()),
        transfer_value: Some(1_000_000),
        positions: vec!["ST".into()],
        position_ratings: vec![("ST".into(), 20)],
    }
}

fn mk_snapshot(id: i64, imported_at: &str) -> Snapshot {
    Snapshot {
        id,
        source: "/tmp/save.fm".into(),
        save_name: "Career".into(),
        game: "FM27".into(),
        build: "test".into(),
        game_date: Some("2027-07-01".into()),
        size_bytes: 100,
        imported_at: imported_at.into(),
    }
}

fn mk_save_entry(
    path: &str,
    name: &str,
    file_name: &str,
    modified: Option<SystemTime>,
) -> SaveEntry {
    SaveEntry {
        path: PathBuf::from(path),
        name: name.into(),
        file_name: file_name.into(),
        size_bytes: 128,
        modified,
        info: None,
        error: None,
        read_ms: 0.0,
    }
}

// ---------------------------------------------------------------------------
// PART 1: HISTORICAL BUG FAMILIES (21 Families from `git log -- crates/fm-app`)
// ---------------------------------------------------------------------------

/// Bug family 1 (71fecbf): CSV formula injection neutralization & RFC 4180 quoting.
#[test]
fn prop_bug_71fecbf_csv_formula_neutralization_and_quoting() {
    check_prop(
        "csv_field_safe",
        0x71fe_cbf0,
        500,
        |rng| rng.ascii_or_unicode(40),
        |s| shrink_string(s),
        |raw| {
            let out = csv_field(raw);
            let unquoted = if out.starts_with('"') && out.ends_with('"') && out.len() >= 2 {
                out[1..out.len() - 1].replace("\"\"", "\"")
            } else {
                if out.contains([',', '"', '\n', '\r']) {
                    return Err(format!("unquoted delimiter/newline in {out:?}"));
                }
                out.clone()
            };
            if unquoted.starts_with(['=', '+', '-', '@', '\t', '\r', '\n']) {
                return Err(format!("unneutralized formula prefix in {out:?}"));
            }
            let expected_inner = if raw.starts_with(['=', '+', '-', '@', '\t', '\r', '\n']) {
                format!("'{raw}")
            } else {
                raw.clone()
            };
            if unquoted != expected_inner {
                return Err(format!(
                    "round-trip mismatch: got {unquoted:?}, expected {expected_inner:?}"
                ));
            }
            let row = mk_player(1, raw, Some(2), None);
            let line = csv_line(&row);
            if line.is_empty() || CSV_HEADER.split(',').count() != 7 {
                return Err("malformed csv line".into());
            }
            Ok(())
        },
    );
}

/// Bug family 2 (028241c / be5325c / 873da25): Stale-reply guards across async panes.
#[test]
fn prop_bug_stale_reply_guards_across_panes() {
    check_prop(
        "stale_reply_guards",
        0x0282_41c0,
        300,
        |rng| {
            (
                rng.range_i64(1, 20),
                rng.range_i64(1, 20),
                rng.range_i64(1, 20),
                rng.range_i64(1, 20),
            )
        },
        |_| vec![],
        |&(s1, u1, s2, u2)| {
            let mut club = ClubProfile::opening(s1, u1, "Club A".into());
            let accepted_club = club.finish(s2, u2, Ok(Some("{}".into())));
            if accepted_club != (s1 == s2 && u1 == u2) {
                return Err(format!("ClubProfile stale guard mismatch: {accepted_club}"));
            }

            let mut staff = StaffProfile::opening(s1, u1, "Staff A".into());
            let accepted_staff = staff.finish(s2, u2, Ok(Some("{}".into())));
            if accepted_staff != (s1 == s2 && u1 == u2) {
                return Err(format!(
                    "StaffProfile stale guard mismatch: {accepted_staff}"
                ));
            }

            let p1 = PathBuf::from(format!("/tmp/save-{s1}.fm"));
            let p2 = PathBuf::from(format!("/tmp/save-{s2}.fm"));
            let mut squad = SquadView::new();
            squad.begin(&p1);
            squad.finish(&p2, Some("Other".into()), vec![], "sum".into());
            if s1 != s2 && squad.club().is_some() {
                return Err("SquadView accepted reply for wrong save".into());
            }

            let mut tables = TablesView::new();
            tables.begin(&p1, Some(2027));
            let accepted_seasons = tables.take_seasons(&p2, vec![2026, 2027]);
            if accepted_seasons != (s1 == s2) {
                return Err("TablesView accepted seasons for wrong save".into());
            }

            let mut cmp = CompareView::new();
            cmp.reading(s1, s1 + 100);
            cmp.failed(s2, s2 + 200, None, "err".into());
            if matches!(cmp.state(), PairState::Failed { .. }) {
                return Err("CompareView accepted failure for stale snapshot pair".into());
            }
            Ok(())
        },
    );
}

/// Bug family 3 (60df05d): Player selection follows UID across filter & sort permutations.
#[test]
fn prop_bug_60df05d_selection_follows_uid_across_filters_and_sorts() {
    check_prop(
        "selection_follows_uid",
        0x60df_05d0,
        200,
        |rng| {
            let n = 5 + rng.usize(20);
            let ages: Vec<i64> = (0..n).map(|_| rng.range_i64(16, 40)).collect();
            let pick = rng.usize(n);
            let mask: Vec<bool> = (0..n).map(|_| rng.bool()).collect();
            let clicks = rng.usize(4);
            (ages, pick, mask, clicks)
        },
        |_| vec![],
        |(ages, pick, mask, clicks)| {
            let players: Vec<PlayerView> = ages
                .iter()
                .enumerate()
                .map(|(i, &age)| {
                    let mut r = mk_player(1000 + i as i64, &format!("P{i:02}"), Some(1), None);
                    r.age = Some(age);
                    PlayerView::new(r)
                })
                .collect();
            let target_uid = players[*pick].row.uid;
            let all: Rc<Vec<u32>> = Rc::new((0..players.len() as u32).collect());
            let mut tbl = PlayerTable::new(
                Rc::new(players),
                all,
                Rc::new(Graphics::default()),
                1200.,
                None,
            );
            tbl.select_uid(target_uid);
            for _ in 0..*clicks {
                tbl.sort_by(3); // Age column
            }
            let filtered: Vec<u32> = mask
                .iter()
                .enumerate()
                .filter_map(|(i, &keep)| keep.then_some(i as u32))
                .collect();
            tbl.show(Rc::new(filtered.clone()));
            let present = filtered.contains(&(*pick as u32));
            match tbl.selected_row() {
                Some(row) if present => {
                    let (_, got) = tbl.row_at(row).ok_or("selected_row out of range")?;
                    if got.uid != target_uid {
                        return Err(format!("selected uid drifted: {} vs {target_uid}", got.uid));
                    }
                }
                None if !present => {}
                other => {
                    return Err(format!(
                        "presence mismatch: present={present}, selected_row={other:?}"
                    ));
                }
            }
            Ok(())
        },
    );
}

/// Bug family 4 (ec784d6): Compare field preview/expanded truncation never panics on UTF-8.
#[test]
fn prop_bug_ec784d6_compare_cut_utf8_safety_and_bounds() {
    check_prop(
        "compare_cut_utf8",
        0xec78_4d60,
        500,
        |rng| (rng.ascii_or_unicode(200), rng.usize(160)),
        |(s, lim)| shrink_string(s).into_iter().map(|s2| (s2, *lim)).collect(),
        |(s, lim)| {
            let (out, truncated) = compare_view::cut(s, *lim);
            let chars = s.chars().count();
            if truncated != (chars > *lim) {
                return Err(format!(
                    "truncated flag mismatch: got {truncated} for len {chars}, limit {lim}"
                ));
            }
            if !truncated && out != *s {
                return Err("untruncated string was altered".into());
            }
            if truncated && !out.contains('…') {
                return Err(format!("truncated string missing ellipsis: {out:?}"));
            }
            // Also verify field_lines on huge multi-byte values
            let fc = FieldChange {
                path: "bio".into(),
                old: s.clone(),
                new: s.repeat(3),
            };
            let lines = compare_view::field_lines(&[fc]);
            if lines.len() != 1 {
                return Err("expected 1 field line".into());
            }
            if let Some(long) = &lines[0].long
                && long.expanded.chars().count() > 2 * VALUE_EXPANDED + 80
            {
                return Err("expanded preview exceeded bound".into());
            }
            if lines[0].text.chars().count() > 2 * VALUE_PREVIEW + 80 {
                return Err("preview exceeded bound".into());
            }
            Ok(())
        },
    );
}

/// Bug family 5 (638d2b3): `written_since_import` strict instant ordering & calendar validation.
#[test]
fn prop_bug_638d2b3_written_since_import_strict_instant() {
    check_prop(
        "written_since_import",
        0x638d_2b30,
        300,
        |rng| {
            let year = rng.range_i64(2020, 2035);
            let month = rng.range_i64(1, 12);
            let day = rng.range_i64(1, 28);
            let sec = rng.range_i64(0, 59);
            let delta = rng.range_i64(-10, 10);
            (year, month, day, sec, delta)
        },
        |_| vec![],
        |&(y, m, d, s, delta)| {
            let stamp = format!("{y:04}-{m:02}-{d:02} 12:00:{s:02}");
            let base = imported_at(&stamp).ok_or("valid timestamp rejected")?;
            let modified = if delta >= 0 {
                base + Duration::from_secs(delta as u64)
            } else {
                base - Duration::from_secs((-delta) as u64)
            };
            let entry = mk_save_entry("/tmp/a.fm", "Career", "a.fm", Some(modified));
            let snap = mk_snapshot(1, &stamp);
            let got = written_since_import(&entry, &snap).is_some();
            let want = delta > 0;
            if got != want {
                return Err(format!("delta={delta}: got {got}, want {want}"));
            }
            Ok(())
        },
    );
}

/// Bug family 6 (e7ed9a0): `EditField::nudge` stays within `[min, max]` for ALL `i64` steps.
#[test]
fn prop_bug_e7ed9a0_edit_field_nudge_clamping_extremes() {
    const KINDS: [EditKind; 9] = [
        EditKind::Ability,
        EditKind::Attribute,
        EditKind::Condition,
        EditKind::Sharpness,
        EditKind::TransferValue,
        EditKind::ContractWage,
        EditKind::Height,
        EditKind::Reputation,
        EditKind::Foot,
    ];
    const EXTREME_STEPS: [i64; 9] = [
        i64::MIN,
        i64::MIN + 1,
        -1_000_000,
        -1,
        0,
        1,
        1_000_000,
        i64::MAX - 1,
        i64::MAX,
    ];
    check_prop(
        "edit_field_nudge",
        0xe7ed_9a00,
        400,
        |rng| {
            let kind = *rng.pick(&KINDS);
            let (lo, hi) = kind.range();
            let orig = rng.range_i64(lo as i64, hi as i64) as u32;
            let step = if rng.bool() {
                *rng.pick(&EXTREME_STEPS)
            } else {
                rng.range_i64(-500, 500)
            };
            (kind, orig, step)
        },
        |_| vec![],
        |&(kind, orig, step)| {
            let (lo, hi) = kind.range();
            let mut f = EditField {
                key: "k".into(),
                label: "K".into(),
                group: "G",
                kind,
                original: orig,
                staged: orig,
                min: lo,
                max: hi,
                step: 1,
            };
            f.nudge(step);
            if f.staged < lo || f.staged > hi {
                return Err(format!("staged {} outside [{lo}, {hi}]", f.staged));
            }
            if step == 0 && f.staged != orig {
                return Err("zero nudge modified staged value".into());
            }
            f.reset();
            if f.changed() || f.staged != orig {
                return Err("reset did not restore original".into());
            }
            Ok(())
        },
    );
}

/// Bug family 7 (a9369b5 / d2807b6): `player_compare::choose` state machine & `higher` antisymmetry.
#[test]
fn prop_bug_a9369b5_player_compare_state_machine_and_swap_symmetry() {
    check_prop(
        "player_compare",
        0xa936_9b50,
        400,
        |rng| {
            let u1 = rng.range_i64(1, 5);
            let u2 = rng.range_i64(1, 5);
            let a = rng.bool().then(|| rng.next_u64() % 25);
            let b = rng.bool().then(|| rng.next_u64() % 25);
            (u1, u2, a, b)
        },
        |_| vec![],
        |&(u1, u2, a, b)| {
            let p1 = ComparePlayer::from_profile(&mk_player(u1, "A", None, None), "{}").unwrap();
            let p2 = ComparePlayer::from_profile(&mk_player(u2, "B", None, None), "{}").unwrap();
            let out = choose(Some(p1.clone()), p2.clone());
            match out {
                SelectionOutcome::Cleared if u1 == u2 => {}
                SelectionOutcome::Comparison(mut cmp) if u1 != u2 => {
                    let before = (cmp.left.uid, cmp.right.uid);
                    cmp.swap();
                    if (cmp.left.uid, cmp.right.uid) != (before.1, before.0) {
                        return Err("swap failed".into());
                    }
                    cmp.swap();
                    if (cmp.left.uid, cmp.right.uid) != before {
                        return Err("double swap not involution".into());
                    }
                }
                other => return Err(format!("unexpected choose outcome {other:?}")),
            }
            let h_ab = higher(a, b);
            let h_ba = higher(b, a);
            let expected = match h_ab {
                Higher::Left => Higher::Right,
                Higher::Right => Higher::Left,
                Higher::Equal => Higher::Equal,
                Higher::Neither => Higher::Neither,
            };
            if h_ba != expected {
                return Err(format!("higher antisymmetry violated for ({a:?}, {b:?})"));
            }
            Ok(())
        },
    );
}

/// Bug family 8 (31a95d0): `graphics::initials` digit inclusion & total UTF-8 safety.
#[test]
fn prop_bug_31a95d0_graphics_initials_total_and_digits() {
    check_prop(
        "graphics_initials",
        0x31a9_5d00,
        500,
        |rng| rng.ascii_or_unicode(32),
        |s| shrink_string(s),
        |name| {
            let got = initials(name);
            let n = got.chars().count();
            if n == 0 || n > 2 {
                return Err(format!(
                    "initials len {n} out of 1..=2 for {name:?}: {got:?}"
                ));
            }
            let has_alnum = name.chars().any(char::is_alphanumeric);
            if !has_alnum && got != "?" {
                return Err(format!("expected '?' for non-alnum {name:?}, got {got:?}"));
            }
            if has_alnum && got == "?" {
                return Err(format!("got '?' despite alphanumeric in {name:?}"));
            }
            Ok(())
        },
    );
}

/// Bug family 9 (08f0e9b / 2295451): `row_name` never yields bare `.fm`; `name_units` is bijective.
#[test]
fn prop_bug_08f0e9b_saves_list_row_name_and_name_units_bijection() {
    check_prop(
        "saves_list_names",
        0x08f0_e9b0,
        400,
        |rng| (rng.ascii_or_unicode(24), rng.ascii_or_unicode(24)),
        |(a, b)| {
            shrink_string(a)
                .into_iter()
                .map(|x| (x, b.clone()))
                .collect()
        },
        |(career, stem)| {
            let file_name = format!("{stem}.fm");
            let entry = mk_save_entry(&format!("/tmp/{file_name}"), career, &file_name, None);
            let rn = row_name(&entry, career);
            if !stem.is_empty() && rn == ".fm" {
                return Err(format!("row_name stripped to bare '.fm' for {file_name:?}"));
            }
            let units = name_units(&file_name);
            let rejoined: String = units.concat();
            if rejoined != file_name {
                return Err(format!(
                    "name_units not bijective: {units:?} -> {rejoined:?} != {file_name:?}"
                ));
            }
            Ok(())
        },
    );
}

/// Bug family 10 (4772b50): `group_thousands` exact comma placement across ALL `i64` incl. `i64::MIN`.
#[test]
fn prop_bug_4772b50_group_thousands_exact_roundtrip() {
    const EXTREMES: [i64; 10] = [
        i64::MIN,
        i64::MIN + 1,
        -1_000_000_000,
        -1_000,
        -999,
        0,
        999,
        1_000,
        1_000_000,
        i64::MAX,
    ];
    check_prop(
        "group_thousands",
        0x4772_b500,
        500,
        |rng| {
            if rng.usize(10) == 0 {
                *rng.pick(&EXTREMES)
            } else {
                rng.next_u64() as i64
            }
        },
        |&n| if n == 0 { vec![] } else { vec![n / 2, 0] },
        |&n| {
            let s = group_thousands(n);
            let (neg, body) = match s.strip_prefix('-') {
                Some(r) => (true, r),
                None => (false, s.as_str()),
            };
            if neg != (n < 0) {
                return Err(format!("sign mismatch for {n}: {s:?}"));
            }
            let parts: Vec<&str> = body.split(',').collect();
            if parts.is_empty() || !(1..=3).contains(&parts[0].len()) {
                return Err(format!("bad leading group in {s:?}"));
            }
            if parts[1..].iter().any(|p| p.len() != 3) {
                return Err(format!("bad interior group in {s:?}"));
            }
            let digits: String = parts.concat();
            let reparsed: i64 = format!("{}{digits}", if neg { "-" } else { "" })
                .parse()
                .map_err(|e| format!("reparse failed for {s:?}: {e}"))?;
            if reparsed != n {
                return Err(format!("roundtrip mismatch: {reparsed} != {n}"));
            }
            Ok(())
        },
    );
}

/// Bug family 11 (91d20ad / 377cb0e): `table_width::fill` width conservation & `fit` bounds.
#[test]
fn prop_bug_91d20ad_table_width_fill_and_fit() {
    check_prop(
        "table_width",
        0x91d2_0ad0,
        400,
        |rng| {
            let cols = 1 + rng.usize(10);
            let nat: Vec<f32> = (0..cols).map(|_| rng.range_i64(40, 220) as f32).collect();
            let grow = rng.usize(cols);
            let avail = rng.range_i64(200, 2400) as f32;
            (nat, grow, avail)
        },
        |_| vec![],
        |(nat, grow, avail)| {
            let filled = fill(nat, *grow, *avail);
            if filled.len() != nat.len() {
                return Err("column count changed".into());
            }
            let nat_sum: f32 = nat.iter().sum();
            let fill_sum: f32 = filled.iter().sum();
            let target = *avail - TRAILING_GUTTER;
            if nat_sum < target {
                if (fill_sum - target).abs() > 1e-2 {
                    return Err(format!("expected sum {target}, got {fill_sum}"));
                }
            } else if filled != *nat {
                return Err("overflowing table was altered".into());
            }
            for (i, (&a, &b)) in nat.iter().zip(&filled).enumerate() {
                // The name column (0) may only grow, and never past NAME_ROOM from leftover room.
                if i == 0 && i != *grow && (b < a - 1e-5 || b > a.max(NAME_ROOM) + 1e-3) {
                    return Err(format!("name col grew out of bounds: {a} -> {b}"));
                }
                if i != 0 && i != *grow && (a - b).abs() > 1e-5 {
                    return Err(format!("non-grow col {i} mutated: {a} -> {b}"));
                }
            }
            Ok(())
        },
    );
}

/// Bug family 12 (dc17c26): Gender filter hides opposite gender while ALWAYS keeping free agents.
#[test]
fn prop_bug_dc17c26_gender_filter_preserves_free_agents() {
    check_prop(
        "gender_filter",
        0xdc17_c260,
        250,
        |rng| {
            let wanted = rng.range_i64(0, 1);
            let n = 1 + rng.usize(30);
            let genders: Vec<Option<i64>> = (0..n)
                .map(|_| match rng.usize(3) {
                    0 => Some(0),
                    1 => Some(1),
                    _ => None,
                })
                .collect();
            (wanted, genders)
        },
        |_| vec![],
        |(wanted, genders)| {
            let players: Vec<PlayerView> = genders
                .iter()
                .enumerate()
                .map(|(i, &g)| {
                    PlayerView::new(mk_player(i as i64, &format!("P{i}"), g.map(|_| 10), g))
                })
                .collect();
            let f = PlayerFilter {
                club_gender: Some(*wanted),
                ..PlayerFilter::default()
            };
            let vis = f.apply(&players, None, None);
            for (i, &g) in genders.iter().enumerate() {
                let kept = vis.contains(&(i as u32));
                let expected = g.is_none() || g == Some(*wanted);
                if kept != expected {
                    return Err(format!("row {i} gender={g:?} wanted={wanted}: kept={kept}"));
                }
            }
            Ok(())
        },
    );
}

/// Bug family 13 (716cfa0 / 7a61801): Per-career shortlist isolation & `SavedFilters` round-trip.
#[test]
fn prop_bug_716cfa0_shortlist_isolation_and_saved_filters_roundtrip() {
    check_prop(
        "shortlist_and_saved_filters",
        0x716c_fa00,
        250,
        |rng| {
            let c1 = format!("Career-{}", rng.usize(4));
            let c2 = format!("Career-{}", 4 + rng.usize(4));
            let uid = rng.range_i64(1, 500);
            let texts: [String; 13] = std::array::from_fn(|_| {
                if rng.bool() {
                    rng.ascii_or_unicode(8)
                } else {
                    String::new()
                }
            });
            (c1, c2, uid, texts)
        },
        |_| vec![],
        |(c1, c2, uid, texts)| {
            let mut sl = Shortlist::default();
            assert!(sl.toggle(c1, *uid));
            if !sl.contains(c1, *uid) || sl.contains(c2, *uid) {
                return Err("shortlist leaked across careers".into());
            }
            assert!(!sl.toggle(c1, *uid));
            if sl.contains(c1, *uid) {
                return Err("second toggle failed to remove".into());
            }
            let sf = SavedFilter::new("  Test  ", texts, true, false);
            let mut list = SavedFilters::default();
            list.save(sf.clone());
            let json = serde_json::to_string(&list).map_err(|e| e.to_string())?;
            let back: SavedFilters = serde_json::from_str(&json).map_err(|e| e.to_string())?;
            if back != list {
                return Err("SavedFilters JSON round-trip mismatch".into());
            }
            let restored = sf.texts();
            for (orig, got) in texts.iter().zip(&restored) {
                let want = if orig.trim().is_empty() {
                    ""
                } else {
                    orig.as_str()
                };
                if got != want {
                    return Err(format!("SavedFilter field mismatch: {got:?} != {want:?}"));
                }
            }
            Ok(())
        },
    );
}

/// Bug family 14 (48fd3cd / 5a1dc50): `stamps_differ` reflexivity, symmetry & mutation detection.
#[test]
fn prop_bug_48fd3cd_stamps_differ_equivalence_relation() {
    check_prop(
        "stamps_differ",
        0x48fd_3cd0,
        300,
        |rng| {
            let n = rng.usize(6);
            let mk = |rng: &mut Rng| -> Vec<Stamp> {
                (0..n)
                    .map(|i| Stamp {
                        path: PathBuf::from(format!("/tmp/s{i}.fm")),
                        size: rng.next_u64() % 4,
                        modified: Some(UNIX_EPOCH + Duration::from_secs(rng.next_u64() % 4)),
                    })
                    .collect()
            };
            (mk(rng), mk(rng))
        },
        |_| vec![],
        |(a, b)| {
            if stamps_differ(a, a) {
                return Err("stamps_differ not irreflexive".into());
            }
            if stamps_differ(a, b) != stamps_differ(b, a) {
                return Err("stamps_differ not symmetric".into());
            }
            if stamps_differ(a, b) != (a != b) {
                return Err("stamps_differ disagreed with slice inequality".into());
            }
            Ok(())
        },
    );
}

/// Bug family 15 (75fc7bb / f584a86): `parse_numeric` totality/non-NaN & `Preferences::sanitized`.
#[test]
fn prop_bug_75fc7bb_parse_numeric_and_preferences_invariants() {
    check_prop(
        "parse_numeric_and_prefs",
        0x75fc_7bb0,
        400,
        |rng| (rng.ascii_or_unicode(24), rng.range_i64(-100_000, 100_000)),
        |(s, n)| shrink_string(s).into_iter().map(|x| (x, *n)).collect(),
        |(s, n)| {
            if let Some(v) = parse_numeric(s) {
                if !v.is_finite() {
                    return Err(format!("parse_numeric({s:?}) returned non-finite {v}"));
                }
                if v == 0.0 && v.is_sign_negative() {
                    return Err(format!("parse_numeric({s:?}) returned -0.0"));
                }
            }
            let p = Preferences {
                ui_scale: (*n as f64) / 100.0,
                money_scale: (*n as f64) / 100.0,
                ..Preferences::default()
            }
            .sanitized();
            if !(0.75..=2.0).contains(&p.ui_scale)
                || !p.money_scale.is_finite()
                || p.money_scale <= 0.0
            {
                return Err(format!("sanitized prefs out of bounds: {p:?}"));
            }
            let sm = p.signed_money(*n);
            if sm == "-€0" || sm == "-0" || sm == "-0 raw" {
                return Err(format!("signed_money produced negative zero: {sm:?}"));
            }
            Ok(())
        },
    );
}

/// Bug family 16 (f584a86): `game_date` timezone invariance across `Zone::Local` and `Zone::Utc`.
#[test]
fn prop_bug_f584a86_game_date_timezone_invariance() {
    check_prop(
        "game_date_tz_invariant",
        0xf584_a860,
        300,
        |rng| {
            let y = rng.range_i64(1990, 2100) as u16;
            let m = rng.range_i64(1, 12) as u8;
            let d = rng.range_i64(1, 28) as u8;
            let style = *rng.pick(&DateStyle::ALL);
            (y, m, d, style)
        },
        |_| vec![],
        |&(y, m, d, style)| {
            let date = Date {
                year: y,
                month: m,
                day: d,
            };
            let p_local = Preferences {
                date_style: style,
                zone: Zone::Local,
                ..Preferences::default()
            };
            let p_utc = Preferences {
                date_style: style,
                zone: Zone::Utc,
                ..Preferences::default()
            };
            if p_local.game_date(date) != p_utc.game_date(date) {
                return Err("game_date varied by timezone".into());
            }
            Ok(())
        },
    );
}

/// Bug family 17 (f584a86): `manage_forms` encode/parse round-trip for string lists, int lists, entries.
#[test]
fn prop_bug_f584a86_manage_forms_roundtrip() {
    check_prop(
        "manage_forms_roundtrip",
        0x1234_5678,
        250,
        |rng| {
            let n = rng.usize(6);
            let strs: Vec<String> = (0..n)
                .map(|i| format!("item_{i}_{}", rng.usize(99)))
                .collect();
            let ints: Vec<i64> = (0..n).map(|_| rng.range_i64(-1000, 1000)).collect();
            let entries: Vec<TermEntry> = (0..n)
                .map(|i| TermEntry::new(format!("k{i}"), format!("{}", rng.range_i64(0, 999))))
                .collect();
            (strs, ints, entries)
        },
        |_| vec![],
        |(strs, ints, entries)| {
            let s_enc = encode_string_list(strs);
            if parse_string_list(&s_enc) != *strs {
                return Err("string list round-trip mismatch".into());
            }
            let i_enc = encode_int_list(ints);
            if parse_int_list(&i_enc) != *ints {
                return Err("int list round-trip mismatch".into());
            }
            let e_enc = encode_entries(entries, "promises");
            let e_dec = parse_entries(&e_enc, "promises");
            if e_dec.len() != entries.len() {
                return Err(format!(
                    "entries len mismatch: {} vs {}",
                    e_dec.len(),
                    entries.len()
                ));
            }
            Ok(())
        },
    );
}

/// Bug family 18 (f584a86): `clean_traits` deduplicates, strips `"unknown"`, and never emits blanks.
#[test]
fn prop_bug_f584a86_clean_traits_dedup_and_no_unknown() {
    check_prop(
        "clean_traits",
        0xc1ea_0001,
        250,
        |rng| {
            const POOL: &[&str] = &[
                "Cuts Inside",
                "cuts inside",
                "unknown",
                "Unknown",
                "unknown_42",
                "",
                "   ",
                "Plays One-Twos",
                "Shoots With Power",
            ];
            let n = rng.usize(10);
            (0..n)
                .map(|_| (*rng.pick(POOL)).to_owned())
                .collect::<Vec<_>>()
        },
        |_| vec![],
        |traits| {
            let v = json!({ "traits": traits });
            let (clean, unknown_count) = clean_traits(&v);
            let mut seen = HashSet::new();
            for t in &clean {
                let low = t.to_ascii_lowercase();
                if t.trim().is_empty() || low == "unknown" || low.starts_with("unknown_") {
                    return Err(format!("invalid trait leaked: {t:?}"));
                }
                if !seen.insert(low) {
                    return Err(format!("duplicate trait leaked: {t:?}"));
                }
            }
            if clean.len() + unknown_count > traits.len() {
                return Err("clean + unknown exceeded input count".into());
            }
            Ok(())
        },
    );
}

/// Bug family 19 (f584a86): `tactical_ai::solve_best_xi` produces distinct starters/bench & scores in `0..=100`.
#[test]
fn prop_bug_f584a86_tactical_ai_distinct_and_bounded() {
    check_prop(
        "tactical_ai_invariants",
        0x7ac7_1ca1,
        80,
        |rng| {
            let n = 11 + rng.usize(15);
            let form = rng.pick(FORMATIONS).name;
            let mut players: Vec<String> = (0..n)
                .map(|i| {
                    let pos = if i < 2 {
                        "GK"
                    } else {
                        *rng.pick(&["DC", "DL", "DR", "DM", "MC", "AMC", "AML", "AMR", "ST"])
                    };
                    let ca = rng.range_i64(70, 195);
                    let a = rng.range_i64(5, 20);
                    json!({
                        "uid": 100 + i,
                        "name": format!("Player {i}"),
                        "age": 18 + (i % 16),
                        "ability": {"current": ca},
                        "position": pos,
                        "team_slot": 0,
                        "positions": {(pos): 20},
                        "attributes": {
                            "passing": a, "finishing": a, "tackling": a, "marking": a,
                            "positioning": a, "pace": a, "reflexes": a, "handling": a
                        }
                    })
                    .to_string()
                })
                .collect();
            players.push(players[rng.usize(n)].clone());
            (form, n, players)
        },
        |_| vec![],
        |(form, n, players)| {
            let res = solve_best_xi(form, players, true);
            if res.considered_players != *n {
                return Err(format!(
                    "expected {n} distinct candidates, got {}",
                    res.considered_players
                ));
            }
            if res.starters.len() != 11 {
                return Err(format!("expected 11 starters, got {}", res.starters.len()));
            }
            let mut used = HashSet::new();
            for s in &res.starters {
                if !used.insert(s.player_uid) {
                    return Err(format!("duplicate starter uid {}", s.player_uid));
                }
                if !(0.0..=100.0).contains(&s.score) || !s.score.is_finite() {
                    return Err(format!("starter score out of [0,100]: {}", s.score));
                }
            }
            for b in &res.bench {
                if !used.insert(b.player_uid) {
                    return Err(format!("bench overlaps starters: uid {}", b.player_uid));
                }
            }
            Ok(())
        },
    );
}

/// Bug family 20 (O(N) group_saves): `group_saves` partitions `0..entries.len()` completely & sorts newest first.
#[test]
fn prop_bug_group_saves_partition_and_ordering() {
    check_prop(
        "group_saves_partition",
        0x900d_5a7e,
        250,
        |rng| {
            let n = rng.usize(25);
            (0..n)
                .map(|i| {
                    let career = format!("Career {}", rng.usize(5));
                    let m = rng
                        .bool()
                        .then(|| UNIX_EPOCH + Duration::from_secs(rng.next_u64() % 10_000));
                    (i, career, m)
                })
                .collect::<Vec<_>>()
        },
        |_| vec![],
        |specs| {
            let entries: Vec<SaveEntry> = specs
                .iter()
                .map(|(i, career, m)| {
                    mk_save_entry(&format!("/tmp/s{i}.fm"), career, &format!("s{i}.fm"), *m)
                })
                .collect();
            let groups = group_saves(&entries);
            let mut seen = vec![false; entries.len()];
            for g in &groups {
                if g.saves.is_empty() {
                    return Err("empty group emitted".into());
                }
                for w in g.saves.windows(2) {
                    if entries[w[0]].modified < entries[w[1]].modified {
                        return Err("group saves not sorted newest-first".into());
                    }
                }
                for &idx in &g.saves {
                    if entries[idx].name != g.name {
                        return Err("entry placed in wrong career group".into());
                    }
                    if std::mem::replace(&mut seen[idx], true) {
                        return Err(format!("duplicate index {idx} in group_saves"));
                    }
                }
            }
            if seen.iter().any(|&x| !x) {
                return Err("group_saves dropped an entry".into());
            }
            Ok(())
        },
    );
}

/// Bug family 21 (ffa43ce): Crest resolution picks largest pixel area independent of scan order.
#[test]
fn prop_bug_ffa43ce_graphics_crest_largest_area_order_independent() {
    let dir = std::env::temp_dir().join(format!("fm-scoutr-prop-gfx-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let a = dir.join("pack_a");
    let b = dir.join("pack_b");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    image::RgbaImage::new(32, 32)
        .save(a.join("club.png"))
        .unwrap();
    image::RgbaImage::new(128, 128)
        .save(b.join("club.png"))
        .unwrap();
    let cfg = r#"<record><list id="maps"><record from="club" to="graphics/pictures/club/42/logo"/></list></record>"#;
    std::fs::write(a.join("config.xml"), cfg).unwrap();
    std::fs::write(b.join("config.xml"), cfg).unwrap();

    // Verify independent of root ordering (pack_a before pack_b vs pack_b before pack_a).
    let g1 = Graphics::from_roots(&[a.clone(), b.clone()]);
    let g2 = Graphics::from_roots(&[b.clone(), a.clone()]);
    for graphics in [&g1, &g2] {
        assert_eq!(
            graphics.club_by_database_id(42),
            Some(b.join("club.png").as_path())
        );
        assert!(graphics.club(42).is_none());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A pack can contain portraits for both IDs. Only the person UID identifies the player.
#[test]
fn prop_bug_82a7b1d_portraits_follow_person_uid() {
    use std::fmt::Write as _;
    use std::fs;

    let dir = std::env::temp_dir().join(format!("fm-scoutr-prop-portraits-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mut xml = String::from("<list>");
    for uid in 1..=16 {
        for id in [uid, uid + 10_000] {
            fs::write(dir.join(format!("{id}.png")), b"portrait").unwrap();
            write!(
                xml,
                r#"<record from="{id}" to="graphics/pictures/person/{id}/portrait"/>"#
            )
            .unwrap();
        }
    }
    xml.push_str("</list>");
    fs::write(dir.join("config.xml"), xml).unwrap();
    let graphics = Graphics::from_roots(std::slice::from_ref(&dir));

    for uid in 1..=16 {
        let mut player = mk_player(uid, "Player", None, None);
        let portrait = dir.join(format!("{}.png", uid + 10_000));
        assert_eq!(graphics.player_portrait(&player), Some(portrait.as_path()));
        for missing in [None, Some(uid + 20_000)] {
            player.unique_id = missing;
            assert_eq!(graphics.player_portrait(&player), None);
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

// ---------------------------------------------------------------------------
// PART 2: BOUNDED EXHAUSTIVE AND GENERATED INVARIANT CHECKS
// ---------------------------------------------------------------------------

/// Check the fold against Unicode normalization for all Latin-1 scalars and generated strings.
#[test]
fn fold_matches_nfkd_reference_on_latin1_and_generated_strings() {
    fn reference_fold(text: &str) -> String {
        text.nfkd()
            .filter(|&c| !unicode_normalization::char::is_combining_mark(c))
            .flat_map(char::to_lowercase)
            .collect()
    }
    // Exhaustive over all 256 single code points U+0000..=U+00FF.
    for cp in 0u32..=0xFF {
        let ch = char::from_u32(cp).unwrap();
        let s = ch.to_string();
        assert_eq!(
            fold(&s),
            reference_fold(&s),
            "fold diverged from NFKD reference at U+{cp:04X} ({ch:?})"
        );
    }
    // Randomized multi-character Unicode strings including combining marks & non-Latin scripts.
    check_prop(
        "fold_nfkd_equiv",
        0xF01D_0001,
        500,
        |rng| rng.ascii_or_unicode(48),
        |s| shrink_string(s),
        |s| {
            let got = fold(s);
            let want = reference_fold(s);
            if got != want {
                return Err(format!("fold({s:?}) = {got:?}, reference = {want:?}"));
            }
            Ok(())
        },
    );
}

/// Compare Hungarian assignments with exhaustive search on small generated matrices.
#[test]
fn hungarian_max_matches_brute_force_and_improves_on_greedy_traps() {
    fn brute_force_max(w: &[Vec<f64>]) -> f64 {
        fn rec(w: &[Vec<f64>], r: usize, used: u32, acc: f64, best: &mut f64) {
            if r == w.len() {
                if acc > *best {
                    *best = acc;
                }
                return;
            }
            for c in 0..w[r].len() {
                if used & (1u32 << c) == 0 {
                    rec(w, r + 1, used | (1u32 << c), acc + w[r][c], best);
                }
            }
        }
        let mut best = f64::NEG_INFINITY;
        rec(w, 0, 0, 0.0, &mut best);
        best
    }

    // Greedy picks the diagonal for 46. No pairwise swap improves it. The cycle scores 62.
    let cycle3 = vec![
        vec![25.0, 24.0, 0.0],
        vec![0.0, 20.0, 19.0],
        vec![19.0, 0.0, 1.0],
    ];
    let assign_c = hungarian_max(&cycle3);
    let score_c: f64 = assign_c
        .iter()
        .enumerate()
        .map(|(r, &c)| cycle3[r][c])
        .sum();
    assert_eq!(score_c, 62.0);

    // Greedy's diagonal scores 55. Moving at most two players cannot improve it.
    // Reassigning all three, including one to the spare column, scores 59.
    let chain3 = vec![
        vec![25.0, 0.0, 0.0, 16.0],
        vec![24.0, 20.0, 0.0, 0.0],
        vec![0.0, 19.0, 10.0, 0.0],
    ];
    let assign_ch = hungarian_max(&chain3);
    let score_ch: f64 = assign_ch
        .iter()
        .enumerate()
        .map(|(r, &c)| chain3[r][c])
        .sum();
    assert_eq!(score_ch, 59.0);

    // Randomized exact optimality verification against brute-force over 300 matrices.
    check_prop(
        "hungarian_global_opt",
        0x4006_a41a,
        300,
        |rng| {
            let s = 1 + rng.usize(5);
            let p = s + rng.usize(4);
            (0..s)
                .map(|_| {
                    (0..p)
                        .map(|_| rng.range_i64(0, 1000) as f64 / 10.0)
                        .collect()
                })
                .collect::<Vec<Vec<f64>>>()
        },
        |_| vec![],
        |w| {
            let assign = hungarian_max(w);
            if assign.len() != w.len() {
                return Err("wrong assignment length".into());
            }
            let mut seen = HashSet::new();
            let mut total = 0.0;
            for (r, &c) in assign.iter().enumerate() {
                if c >= w[r].len() || !seen.insert(c) {
                    return Err(format!("non-injective assignment: {assign:?}"));
                }
                total += w[r][c];
            }
            let opt = brute_force_max(w);
            if (total - opt).abs() > 1e-6 {
                return Err(format!("suboptimal: got {total}, global opt {opt}"));
            }
            Ok(())
        },
    );
}

/// Check the heading cycle and compare the sorters on generated keys with exact f64 representations.
#[test]
fn sort_cycles_and_fast_paths_agree_on_small_keys() {
    for c in 0..32 {
        let s0 = Sort::default();
        let s1 = s0.cycle(c);
        let s2 = s1.cycle(c);
        let s3 = s2.cycle(c);
        assert_eq!(s1.column(), Some(c));
        assert!(!s1.is_descending());
        assert_eq!(s2.column(), Some(c));
        assert!(s2.is_descending());
        assert_eq!(s3, Sort::default());
        // Switching to a different column resets to ascending on that column.
        let other = (c + 1) % 32;
        let switched = s2.cycle(other);
        assert_eq!(switched.column(), Some(other));
        assert!(!switched.is_descending());
    }

    // Equivalence between fast `order_by_cells` (counting-sort + fallback), `order_by_i64`,
    // `order_by_str_ref`, and reference `order_by_keys`.
    check_prop(
        "sort_fast_path_equivalence",
        0x5047_e001,
        300,
        |rng| {
            let n = rng.usize(40);
            let mode = rng.usize(3);
            let cells: Vec<Option<String>> = (0..n)
                .map(|_| {
                    if rng.usize(5) == 0 {
                        return None;
                    }
                    match mode {
                        0 => Some(rng.range_i64(-500, 500).to_string()), // pure compact ints
                        1 => Some(rng.ascii_or_unicode(12)),             // mixed text/symbols
                        _ => {
                            if rng.bool() {
                                Some(rng.range_i64(-1000, 1000).to_string())
                            } else {
                                Some(format!("Club {}", rng.usize(20)))
                            }
                        }
                    }
                })
                .collect();
            let desc = rng.bool();
            (cells, desc)
        },
        |_| vec![],
        |(cells, desc)| {
            let vis: Vec<u32> = (0..cells.len() as u32).collect();
            let mut sort = Sort::default().cycle(0);
            if *desc {
                sort = sort.cycle(0);
            }
            let got = order_by_cells(&vis, sort, |r, _| {
                cells[r].as_deref().map(std::borrow::Cow::Borrowed)
            });
            let want = order_by_keys(&vis, Some(sort), |r, _| {
                SortKey::from_cell(cells[r].as_deref())
            });
            if got != want {
                return Err(format!(
                    "order_by_cells diverged from order_by_keys: {got:?} != {want:?}"
                ));
            }
            // Also verify order_by_i64 on integer data matches order_by_keys.
            let ints: Vec<Option<i64>> = cells
                .iter()
                .map(|c| c.as_deref().and_then(|s| s.parse::<i64>().ok()))
                .collect();
            let got_i = order_by_i64(&vis, sort, |r| ints[r]);
            let want_i = order_by_keys(&vis, Some(sort), |r, _| match ints[r] {
                Some(v) => SortKey::Number(v as f64),
                None => SortKey::Missing,
            });
            if got_i != want_i {
                return Err("order_by_i64 diverged from order_by_keys".into());
            }
            // Also verify order_by_str_ref on folded text keys matches order_by_keys.
            let folded: Vec<String> = cells
                .iter()
                .map(|c| {
                    c.as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && *s != "—")
                        .map(fold)
                        .unwrap_or_default()
                })
                .collect();
            let got_s = order_by_str_ref(&vis, sort, |r| folded[r].as_str());
            let want_s = order_by_keys(&vis, Some(sort), |r, _| {
                if folded[r].is_empty() {
                    SortKey::Missing
                } else {
                    SortKey::Text(folded[r].clone())
                }
            });
            if got_s != want_s {
                return Err("order_by_str_ref diverged from order_by_keys".into());
            }
            Ok(())
        },
    );
}

#[test]
fn integer_sort_keeps_precision_beyond_f64() {
    let keys = [Some((1 << 53) + 1), Some(1 << 53), None, Some(i64::MIN)];
    let visible = [0, 1, 2, 3];
    let sort = Sort::default().cycle(0);
    assert_eq!(order_by_i64(&visible, sort, |i| keys[i]), [3, 1, 0, 2]);
    let rounded = order_by_keys(&visible, Some(sort), |i, _| {
        keys[i].map_or(SortKey::Missing, |key| SortKey::Number(key as f64))
    });
    assert_eq!(rounded, [3, 0, 1, 2]);
}

/// Compare early-exit column widths with a full scan on generated catalogs.
#[test]
fn catalog_widths_match_full_scan_on_generated_rows() {
    check_prop(
        "catalog_width_saturation",
        0xca7a_1060,
        150,
        |rng| {
            let n = 5 + rng.usize(40);
            let rows: Vec<CatalogRow> = (0..n)
                .map(|i| {
                    let len = rng.usize(60);
                    CatalogRow {
                        uid: i as i64,
                        unique_id: None,
                        club_uid: None,
                        cells: vec![
                            Some(rng.ascii_or_unicode(len)),
                            Some(rng.range_i64(0, 10000).to_string()),
                            Some(if rng.bool() {
                                "director_of_football".into()
                            } else {
                                "head_physio".into()
                            }),
                        ],
                    }
                })
                .collect();
            let avail = rng.range_i64(500, 1800) as f32;
            (rows, avail)
        },
        |_| vec![],
        |(rows, avail)| {
            let headers: &'static [&'static str] = &["Name", "Reputation", "Job"];
            let vis: Rc<Vec<u32>> = Rc::new((0..rows.len() as u32).collect());
            let del = CatalogTableDelegate::new(
                headers,
                Rc::new(rows.clone()),
                vis,
                Rc::new(Graphics::default()),
                "staff",
                *avail,
            );
            let got = del.widths();
            // Compute exact un-short-circuited reference widths.
            let nmax = (avail - 150.).clamp(160., 240.);
            let specs = [
                (38., 160., nmax, false),
                (0., 68., 130., true),
                (0., 110., 220., false),
            ];
            let mut obs = [0.0f32; 3];
            for row in rows {
                for (ix, &h) in headers.iter().enumerate() {
                    if let Some(Some(v)) = row.cells.get(ix) {
                        let shown = if h == "Job" {
                            crate::labels::value("job", v)
                        } else {
                            v.clone()
                        };
                        obs[ix] = obs[ix].max(text_width(&shown));
                    }
                }
            }
            let nat: Vec<f32> = (0..3)
                .map(|i| fit(obs[i], headers[i], specs[i].0, specs[i].1, specs[i].2))
                .collect();
            let grow = (0..3)
                .filter(|&i| headers[i] != "Name" && !specs[i].3)
                .max_by(|&a, &b| nat[a].total_cmp(&nat[b]))
                .unwrap_or(2);
            let want = fill(&nat, grow, *avail);
            for (i, (a, b)) in got.iter().zip(&want).enumerate() {
                if (a - b).abs() > 1e-4 {
                    return Err(format!("col {i} width mismatch: got {a}, want {want:?}"));
                }
            }
            Ok(())
        },
    );
}

// ---------------------------------------------------------------------------
// PART 3: COUNTEREXAMPLE REGRESSION PINS (All 7 Audit Counterexamples Fixed)
// ---------------------------------------------------------------------------

#[test]
fn counterexample_pins_all_seven_audit_bugs_fixed() {
    // CE1: `estimate_market_value` previously panicked on `ca > 200` and underflowed `contract_year < save_year`.
    let est = estimate_market_value(
        Some(24),
        Some(205),
        Some(210),
        Some(50_000),
        Some("2020-06-30"),
        Some(2027),
    );
    assert!(est.is_some());
    let (lo, hi) = est.unwrap();
    assert!(lo > 0 && lo <= hi);
    // Non-ASCII prefix in contract_end must not panic.
    let _ = estimate_market_value(
        Some(22),
        Some(140),
        Some(160),
        None,
        Some("€2028"),
        Some(2027),
    );

    // CE2: `PlayerFilter::parse` previously accepted impossible calendar dates like 2028-02-31.
    let bad_date = PlayerFilter::parse(FilterFields {
        search: "",
        club: "",
        position: "",
        ca_min: "",
        ca_max: "",
        pa_min: "",
        pa_max: "",
        age_min: "",
        age_max: "",
        wage_max: "",
        contract_before: "2028-02-31",
        value_max: "",
        familiarity_min: "",
        my_club: false,
    });
    assert!(bad_date.is_err(), "2028-02-31 must be rejected");
    let non_leap = PlayerFilter::parse(FilterFields {
        search: "",
        club: "",
        position: "",
        ca_min: "",
        ca_max: "",
        pa_min: "",
        pa_max: "",
        age_min: "",
        age_max: "",
        wage_max: "",
        contract_before: "2027-02-29",
        value_max: "",
        familiarity_min: "",
        my_club: false,
    });
    assert!(non_leap.is_err(), "2027-02-29 (non-leap) must be rejected");
    let leap = PlayerFilter::parse(FilterFields {
        search: "",
        club: "",
        position: "",
        ca_min: "",
        ca_max: "",
        pa_min: "",
        pa_max: "",
        age_min: "",
        age_max: "",
        wage_max: "",
        contract_before: "2028-02-29",
        value_max: "",
        familiarity_min: "",
        my_club: false,
    });
    assert!(leap.is_ok(), "2028-02-29 (leap) must be accepted");

    // CE3: `saves_list::imported_at` previously accepted impossible dates like 2028-02-31 00:00:00.
    assert!(imported_at("2028-02-31 00:00:00").is_none());
    assert!(imported_at("2027-02-29 12:00:00").is_none());
    assert!(imported_at("2028-02-29 12:00:00").is_some());

    // CE4: `table_width::fit` previously panicked on NaN or min > max.
    for &obs in &[f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -10.0, 0.0] {
        let w = fit(obs, "Name", f32::NAN, 200.0, 100.0);
        assert!(w.is_finite(), "fit returned non-finite {w}");
    }

    // CE5: `compare_view::step_index` previously overflowed i32 for delta = i32::MAX / i32::MIN.
    assert!(compare_view::step_index(0, 1, 5, i32::MAX) < 5);
    assert!(compare_view::step_index(0, 1, 5, i32::MIN) < 5);
    assert_ne!(compare_view::step_index(0, 1, 5, i32::MAX), 1);

    // CE6: `squad_view::analyze` previously missed bare `"ST"` in forward classification.
    let st_row = SquadRow {
        uid: 1,
        name: "Striker".into(),
        cells: vec![
            "Striker".into(),
            "ST".into(),
            "24".into(),
            "140".into(),
            "160".into(),
            "2028-06-30".into(),
            "0".into(),
            "".into(),
            "".into(),
        ],
        json: r#"{"natural_positions":["ST"]}"#.into(),
    };
    let ov = squad_view::analyze(&[st_row], Some("2027-07-01"));
    assert_eq!(ov.fwd, 1, "bare ST must be classified as forward");
    assert_eq!(ov.unknown_position, 0);

    // CE8 (found by shrinking property test!): `initials("ßú")` previously expanded to 3 chars "SSÚ".
    assert_eq!(initials("ßú").chars().count(), 2);

    // CE7: `Preferences::wage` Monthly scaling must not overflow/panic on extreme i64 values.
    let prefs = Preferences {
        wage_period: WagePeriod::Monthly,
        ..Preferences::default()
    };
    assert!(!prefs.wage(i64::MAX).is_empty());
    assert!(!prefs.wage(i64::MIN).is_empty());
    assert_ne!(prefs.signed_money(0), "-€0");

    // Plus verify `move_to_trash` rejects non-.fm paths safely (bug dbfc654).
    let bogus = mk_save_entry("/tmp/not-a-save.txt", "Bad", "not-a-save.txt", None);
    assert!(crate::saves::move_to_trash(&bogus).is_err());

    // Keep unused import check happy for Path.
    let _ = Path::new("");
}
