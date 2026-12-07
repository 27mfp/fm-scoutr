//! Reproducible release-mode microbenchmarks for `fm-app` hot paths at real FM27 scale
//! (77,205 players, 34,246 clubs, 16,123 staff, 107-player squad, 30,000 fixtures, 10,000 artwork
//! entries). Run with:
//! `cargo test --release --locked -p fm-app perf_bench -- --ignored --nocapture`

use std::collections::HashMap;
use std::hint::black_box;
use std::rc::Rc;
use std::time::Instant;

use fm_store::{CatalogRow, PlayerRow};

use crate::filters::{self, PlayerFilter, PlayerView};
use crate::fixtures_view;
use crate::graphics::Graphics;
use crate::panes::Sort;
use crate::tactical_ai;
use crate::widgets::{catalog_table::CatalogTableDelegate, players_table::PlayerTable};

fn synthetic_players(n: usize) -> Vec<PlayerRow> {
    let clubs = [
        "SL Benfica",
        "FC Porto",
        "Sporting CP",
        "Manchester United",
        "Real Madrid",
        "FC Bayern München",
        "Paris Saint-Germain",
        "Borussia Dortmund",
        "AC Milan",
        "Atlético Madrid",
    ];
    let names = [
        "João Neves",
        "António Silva",
        "Marcus Rashford",
        "Kylian Mbappé",
        "Jude Bellingham",
        "Jamal Musiala",
        "Florian Wirtz",
        "Lamine Yamal",
        "Pedri González",
        "Viktor Gyökeres",
    ];
    let pos_sets: [&[&str]; 6] = [
        &["GK"],
        &["DC"],
        &["DL", "WBL"],
        &["DM", "MC"],
        &["AML", "AMR", "AMC"],
        &["ST", "AML"],
    ];
    (0..n)
        .map(|i| {
            let positions: Vec<String> = pos_sets[i % pos_sets.len()]
                .iter()
                .map(|s| (*s).to_owned())
                .collect();
            let position_ratings: Vec<(String, u8)> = positions
                .iter()
                .enumerate()
                .map(|(j, p)| (p.clone(), (20 - j * 3) as u8))
                .collect();
            PlayerRow {
                unique_id: Some(1_000_000 + i as i64),
                uid: i as i64 + 1,
                name: format!("{} {}", names[i % names.len()], i),
                club_uid: if i % 15 == 0 {
                    None
                } else {
                    Some((i % 500) as i64 + 1)
                },
                club: if i % 15 == 0 {
                    None
                } else {
                    Some(format!("{} {}", clubs[i % clubs.len()], i % 50))
                },
                club_gender: if i % 15 == 0 {
                    None
                } else {
                    Some((i % 10 == 0) as i64)
                },
                nation_id: Some((i % 200) as i64 + 1),
                age: Some(16 + (i % 24) as i64),
                current_ability: 50 + (i % 150) as i64,
                potential_ability: if i % 7 == 0 {
                    None
                } else {
                    Some(70 + (i % 130) as i64)
                },
                wage: Some((i as i64 % 500) * 1_000),
                contract_end: Some(format!("{}-06-30", 2027 + (i % 5))),
                transfer_value: Some((i as i64 % 80) * 1_000_000),
                positions,
                position_ratings,
            }
        })
        .collect()
}

fn synthetic_clubs(n: usize) -> Vec<CatalogRow> {
    let prefixes = [
        "SL Benfica",
        "FC Porto",
        "Sporting CP",
        "FC Bayern München",
        "Ajax Amsterdam",
        "Olympique Lyonnais",
        "Athletic Bilbao",
        "Schalke 04",
    ];
    (0..n)
        .map(|i| CatalogRow {
            uid: i as i64 + 1,
            unique_id: None,
            club_uid: None,
            cells: vec![
                Some(format!("{} {}", prefixes[i % prefixes.len()], i)),
                Some(format!("CLB{i}")),
                Some(format!("Nation {}", i % 200)),
                Some(format!("{}", 1000 + (i % 9000))),
            ],
        })
        .collect()
}

fn synthetic_squad_jsons(n: usize) -> Vec<String> {
    let pos_keys = [
        "gk", "dl", "dc", "dc", "dr", "dm", "mc", "mc", "aml", "amr", "stc",
    ];
    let pos_tags = [
        "GK", "DL", "DC", "DC", "DR", "DM", "MC", "MC", "AML", "AMR", "ST",
    ];
    (0..n)
        .map(|i| {
            let p = i % pos_keys.len();
            let base = 8 + (i % 12) as u8;
            format!(
                r#"{{"uid":{},"name":"Player {}","age":{},"team_slot":{},"ability":{{"current":{},"potential":{}}},"natural_positions":["{}"],"positions":{{"{}":20,"mc":10}},"attributes":{{"crossing":{},"dribbling":{},"finishing":{},"first_touch":{},"heading":{},"long_shots":{},"marking":{},"passing":{},"tackling":{},"technique":{},"aggression":{},"anticipation":{},"bravery":{},"composure":{},"concentration":{},"decisions":{},"determination":{},"flair":{},"leadership":{},"off_the_ball":{},"positioning":{},"teamwork":{},"vision":{},"work_rate":{},"acceleration":{},"agility":{},"balance":{},"jumping_reach":{},"natural_fitness":{},"pace":{},"stamina":{},"strength":{},"reflexes":{},"handling":{},"aerial_reach":{},"command_of_area":{},"communication":{},"kicking":{},"one_on_ones":{},"rushing_out":{},"throwing":{}}}}}"#,
                i + 1,
                i,
                18 + (i % 16),
                if i < 30 { 0 } else { 1 },
                100 + (i % 80),
                120 + (i % 80),
                pos_tags[p],
                pos_keys[p],
                base,
                (base + 1).min(20),
                base,
                (base + 2).min(20),
                base,
                base,
                base,
                (base + 1).min(20),
                base,
                base,
                base,
                base,
                base,
                (base + 1).min(20),
                base,
                base,
                base,
                base,
                base,
                base,
                base,
                base,
                base,
                base,
                (base + 2).min(20),
                base,
                base,
                base,
                base,
                (base + 1).min(20),
                base,
                base,
                if p == 0 { 17 } else { 4 },
                if p == 0 { 16 } else { 4 },
                if p == 0 { 15 } else { 4 },
                if p == 0 { 15 } else { 4 },
                if p == 0 { 15 } else { 4 },
                if p == 0 { 14 } else { 4 },
                if p == 0 { 15 } else { 4 },
                if p == 0 { 14 } else { 4 },
                if p == 0 { 14 } else { 4 },
            )
        })
        .collect()
}

fn synthetic_fixtures(n: usize) -> Vec<String> {
    (0..n)
        .map(|i| {
            let home_uid = if i % 400 == 0 { 1487 } else { (i % 3000) + 1 };
            let away_uid = if i % 400 == 200 {
                1487
            } else {
                ((i + 7) % 3000) + 1
            };
            format!(
                r#"{{"fixture_uid":{},"date":"2028-{:02}-{:02}","competition_id":{},"home_club_uid":{},"away_club_uid":{},"home_club_name":"Club {}","away_club_name":"Club {}","home_team_slot":0,"away_team_slot":0,"played":{},"home_goals":{},"away_goals":{}}}"#,
                i + 1,
                1 + (i % 12),
                1 + (i % 28),
                1 + (i % 40),
                home_uid,
                away_uid,
                home_uid,
                away_uid,
                i % 2 == 0,
                i % 4,
                (i + 1) % 3,
            )
        })
        .collect()
}

#[test]
#[ignore = "benchmark; run with cargo test --release --locked -p fm-app perf_bench -- --ignored --nocapture"]
fn bench_all_hot_paths() {
    let raw_players = synthetic_players(77_205);

    // 1. filters::fold
    let t = Instant::now();
    let mut fold_bytes = 0usize;
    for p in &raw_players {
        fold_bytes += filters::fold(&p.name).len();
        if let Some(c) = &p.club {
            fold_bytes += filters::fold(c).len();
        }
    }
    let fold_ms = t.elapsed().as_secs_f64() * 1000.0;

    // 2. PlayerView::new x 77,205
    let t = Instant::now();
    let players: Rc<Vec<PlayerView>> =
        Rc::new(raw_players.into_iter().map(PlayerView::new).collect());
    let pv_ms = t.elapsed().as_secs_f64() * 1000.0;

    // 3. PlayerFilter::apply x 77,205
    let filter = PlayerFilter {
        club: "benfica".into(),
        position: "am".into(),
        ca_min: Some(100),
        ca_max: Some(190),
        age_max: Some(28),
        club_gender: Some(0),
        ..PlayerFilter::default()
    };
    let t = Instant::now();
    let mut matched_len = 0;
    for _ in 0..10 {
        let vis = filter.apply(&players, None, Some(1));
        matched_len = vis.len();
    }
    let filter_ms = t.elapsed().as_secs_f64() * 1000.0 / 10.0;

    // 4. PlayerTable::new (column width sizing over 77,205 rows)
    let all_idx: Rc<Vec<u32>> = Rc::new((0..players.len() as u32).collect());
    let gfx = Rc::new(Graphics::default());
    let t = Instant::now();
    let table = PlayerTable::new(players.clone(), all_idx.clone(), gfx.clone(), 1000.0, None);
    let ptable_new_ms = t.elapsed().as_secs_f64() * 1000.0;

    // 5. PlayerTable sort by Name & CA (using the optimized zero-alloc sorters PlayerTable now uses)
    let sort_asc = Sort::default().cycle(0);
    let t = Instant::now();
    let sorted_name =
        crate::panes::sort::order_by_str_ref(&all_idx, sort_asc, |ix| players[ix].name_key.trim());
    let sort_name_ms = t.elapsed().as_secs_f64() * 1000.0;

    let sort_ca = Sort::default().cycle(4);
    let t = Instant::now();
    let sorted_ca = crate::panes::sort::order_by_i64(&all_idx, sort_ca, |ix| {
        Some(players[ix].row.current_ability)
    });
    let sort_ca_ms = t.elapsed().as_secs_f64() * 1000.0;

    // 6. CatalogTableDelegate::new (34,246 clubs) + sort
    let clubs = Rc::new(synthetic_clubs(34_246));
    let club_idx: Rc<Vec<u32>> = Rc::new((0..clubs.len() as u32).collect());
    static CLUB_HEADERS: &[&str] = &["Name", "Short name", "Nation", "Reputation"];
    let t = Instant::now();
    let ctable = CatalogTableDelegate::new(
        CLUB_HEADERS,
        clubs.clone(),
        club_idx.clone(),
        gfx.clone(),
        "club",
        1000.0,
    );
    let ctable_new_ms = t.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    let sorted_clubs =
        crate::panes::sort::order_by_cells(&club_idx, Sort::default().cycle(3), |ix, col| {
            clubs[ix]
                .cells
                .get(col)
                .and_then(|c| c.as_deref())
                .map(std::borrow::Cow::Borrowed)
        });
    let ctable_sort_ms = t.elapsed().as_secs_f64() * 1000.0;

    // 7. tactical_ai::solve_best_xi (107 players) + evaluate_player_roles x 1000
    let squad = synthetic_squad_jsons(107);
    let t = Instant::now();
    let mut xi_score = 0.0;
    for _ in 0..10 {
        let res = tactical_ai::solve_best_xi("4-3-3", &squad, false);
        xi_score = res.total_score;
    }
    let best_xi_ms = t.elapsed().as_secs_f64() * 1000.0 / 10.0;

    let t = Instant::now();
    let mut eval_count = 0usize;
    for i in 0..1000 {
        eval_count += tactical_ai::evaluate_player_roles(&squad[i % squad.len()]).len();
    }
    let eval_roles_ms = t.elapsed().as_secs_f64() * 1000.0;

    // 8. fixtures_view::parse_club_fixtures (30,000 fixtures)
    let fixtures = synthetic_fixtures(30_000);
    let t = Instant::now();
    let (up, pl) =
        fixtures_view::parse_club_fixtures(&fixtures, 1487, "SL Benfica", Some("2028-06-01"));
    let fixtures_ms = t.elapsed().as_secs_f64() * 1000.0;

    // 9. graphics config.xml scan (5,000 entries)
    let tmp = std::env::temp_dir().join(format!("fm-bench-gfx-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let mut xml = String::from("<record><list id=\"maps\">");
    for i in 1..=5_000 {
        let name = format!("p{i}");
        if i <= 200 {
            std::fs::write(tmp.join(format!("{name}.png")), b"x").unwrap();
        }
        xml.push_str(&format!(
            "<record from=\"{name}\" to=\"graphics/pictures/person/{i}/portrait\"/>"
        ));
    }
    xml.push_str("</list></record>");
    std::fs::write(tmp.join("config.xml"), xml).unwrap();
    let t = Instant::now();
    let g = Graphics::from_roots(&[tmp.clone()]);
    let gfx_scan_ms = t.elapsed().as_secs_f64() * 1000.0;
    let _ = std::fs::remove_dir_all(&tmp);

    // 10. Command palette worst-case scan (no match across 77k players + 34k clubs) x 20 frames
    let q = "zzzz_no_match";
    let staff = Rc::new(synthetic_clubs(16_123));
    let mut pal_cache = crate::app::render::palette::PaletteCache::default();
    let t = Instant::now();
    let mut pal_hits = 0usize;
    for _ in 0..20 {
        let (p, c, s) = pal_cache.query(q, &players, &clubs, &staff);
        pal_hits += p.len() + c.len() + s.len();
    }
    let palette_20f_ms = t.elapsed().as_secs_f64() * 1000.0;

    // Keep values live
    black_box((
        fold_bytes,
        matched_len,
        table.visible_order(),
        sorted_name,
        sorted_ca,
        ctable.visible_order(),
        sorted_clubs,
        xi_score,
        eval_count,
        up,
        pl,
        g.summary(),
        pal_hits,
    ));

    println!("=== FM-APP HOT PATH BENCHMARKS (RELEASE) ===");
    println!("1. fold (154k strings):           {:8.2} ms", fold_ms);
    println!("2. PlayerView::new (77,205):      {:8.2} ms", pv_ms);
    println!("3. PlayerFilter::apply (77,205):  {:8.2} ms", filter_ms);
    println!("4. PlayerTable::new (77,205):     {:8.2} ms", ptable_new_ms);
    println!("5a. Sort 77,205 players by Name:  {:8.2} ms", sort_name_ms);
    println!("5b. Sort 77,205 players by CA:    {:8.2} ms", sort_ca_ms);
    println!("6a. CatalogTable::new (34,246):   {:8.2} ms", ctable_new_ms);
    println!(
        "6b. Sort 34,246 clubs by Rep:     {:8.2} ms",
        ctable_sort_ms
    );
    println!("7a. solve_best_xi (107 players):  {:8.2} ms", best_xi_ms);
    println!("7b. evaluate_player_roles (1000): {:8.2} ms", eval_roles_ms);
    println!("8. parse_club_fixtures (30,000):  {:8.2} ms", fixtures_ms);
    println!("9. Graphics::scan (5,000 rec):    {:8.2} ms", gfx_scan_ms);
    println!(
        "10. Palette scan (20 frames):     {:8.2} ms",
        palette_20f_ms
    );
}

fn median_ms<T>(mut run: impl FnMut() -> T) -> f64 {
    let mut samples: [f64; 9] = std::array::from_fn(|_| {
        let start = Instant::now();
        black_box(run());
        start.elapsed().as_secs_f64() * 1_000.0
    });
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}

#[test]
#[ignore = "benchmark; run with cargo test --release --locked -p fm-app perf_bench -- --ignored --nocapture"]
fn bench_fixture_prefilter_against_full_parse() {
    let fixtures = synthetic_fixtures(30_000);
    let names = HashMap::new();
    // The second UID is also the year in every fixture date.
    for uid in [1487, 2028] {
        let parse_all = || {
            fixtures_view::parse_club_fixture_rows(
                black_box(&fixtures).iter().map(String::as_str),
                uid,
                "SL Benfica",
                Some("2028-06-01"),
                &names,
            )
        };
        let prefilter = || {
            fixtures_view::parse_club_fixtures_with_competitions(
                black_box(&fixtures),
                uid,
                "SL Benfica",
                Some("2028-06-01"),
                &names,
            )
        };
        assert_eq!(parse_all(), prefilter());
        let baseline = median_ms(parse_all);
        let optimized = median_ms(prefilter);
        println!(
            "30,000 fixtures, UID {uid}: {baseline:.2} ms full parse, {optimized:.2} ms prefiltered ({:.2}x)",
            baseline / optimized,
        );
    }
}
