//! `fm` inspects Football Manager saves without a game install or a Python runtime.

use std::process::ExitCode;
use std::time::Instant;

use fm_core::{Container, SaveInfo};

const USAGE: &str = "\
fm inspects Football Manager saves.

Usage:
  fm info <save.fm> [--json]      game, build, database version, in-game date
  fm sections <save.fm> [--json] [--all]
                                  every section in the save, with sizes; --all adds the
                                  per-match files the directory also lists
  fm hashes <save.fm>             sha256 of every decompressed section
  fm players <save.fm> --json [--limit N]
                                  every player, one JSON object per line
  fm perf <save.fm>               how long each stage of a read takes

fm never modifies a save.";

fn main() -> ExitCode {
    // A piped reader that exits early must not turn into a panic.
    #[cfg(unix)]
    unsafe {
        unsafe extern "C" {
            fn signal(signal: i32, handler: usize) -> usize;
        }
        const SIGPIPE: i32 = 13;
        const SIG_DFL: usize = 0;
        signal(SIGPIPE, SIG_DFL);
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let rest = &args[1..];
    let json = rest.iter().any(|arg| arg == "--json");
    let all = rest.iter().any(|arg| arg == "--all");
    let limit = rest
        .iter()
        .position(|arg| arg == "--limit")
        .and_then(|at| rest.get(at + 1))
        .and_then(|text| text.parse::<usize>().ok());
    let path = rest.iter().find(|arg| !arg.starts_with("--") && !arg.chars().all(|c| c.is_ascii_digit()));
    let result = match (command.as_str(), path) {
        ("info", Some(path)) => info(path, json),
        ("sections", Some(path)) => sections(path, json, all),
        ("hashes", Some(path)) => hashes(path),
        ("players", Some(path)) => players(path, json, limit),
        ("perf", Some(path)) => perf(path),
        ("help" | "--help" | "-h", _) => {
            println!("{USAGE}");
            Ok(())
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("fm: {error}");
            ExitCode::FAILURE
        }
    }
}

fn info(path: &str, json: bool) -> fm_core::Result<()> {
    let started = Instant::now();
    let container = Container::open(path)?;
    let opened = started.elapsed();
    let info = SaveInfo::read(&container)?;
    let elapsed = started.elapsed();
    let date = info
        .game_date
        .map(|date| date.to_string())
        .unwrap_or_else(|| "unreadable".into());
    if json {
        println!(
            "{{\"game\":{},\"build\":{},\"build_number\":{},\"known_build\":{},\
             \"db_version\":{},\"game_date\":{},\"time_slot\":{},\"save_name\":{},\
             \"sections\":{},\"file_size\":{},\"open_ms\":{:.3},\"info_ms\":{:.3}}}",
            quote(&info.game),
            quote(&info.build),
            info.build_number,
            info.known_build,
            quote(&info.db_version),
            if info.game_date.is_some() {
                quote(&date)
            } else {
                "null".into()
            },
            info.time_slot,
            quote(&container.save_name),
            info.section_schemas.len(),
            container.file_size(),
            opened.as_secs_f64() * 1000.0,
            elapsed.as_secs_f64() * 1000.0,
        );
        return Ok(());
    }
    let coverage = if info.known_build {
        "registered build"
    } else {
        "unregistered build, layouts are borrowed"
    };
    println!("Game          {}", info.game);
    println!("Build         {} ({coverage})", info.build);
    println!("Database      {}", info.db_version);
    println!("In-game date  {date}");
    println!("Save name     {}", container.save_name);
    println!("Sections      {}", info.section_schemas.len());
    println!(
        "Read in       {:.1} ms ({} bytes)",
        elapsed.as_secs_f64() * 1000.0,
        container.file_size()
    );
    Ok(())
}

fn sections(path: &str, json: bool, all: bool) -> fm_core::Result<()> {
    let container = Container::open(path)?;
    let mut entries: Vec<_> = if all {
        container.entries().collect()
    } else {
        container.sections().collect()
    };
    entries.sort_by_key(|entry| entry.frame_offset);
    if json {
        println!("[");
        for (index, entry) in entries.iter().enumerate() {
            let head = if entry.is_section() {
                container.section_head(&entry.name, 8)?
            } else {
                Vec::new()
            };
            let schema = fm_core::info::section_schema(&head, &entry.extension).ok();
            println!(
                "  {{\"name\":{},\"extension\":{},\"section\":{},\"offset\":{},\"compressed\":{},\
                 \"decompressed\":{},\"schema\":{}}}{}",
                quote(&entry.name),
                quote(&entry.extension),
                entry.is_section(),
                entry.frame_offset,
                entry.compressed_size,
                entry.decompressed_size,
                schema.map_or("null".to_string(), |s| s.to_string()),
                if index + 1 == entries.len() { "" } else { "," },
            );
        }
        println!("]");
        return Ok(());
    }
    for entry in entries {
        let head = if entry.is_section() {
            container.section_head(&entry.name, 8)?
        } else {
            Vec::new()
        };
        let schema = fm_core::info::section_schema(&head, &entry.extension)
            .map(|schema| schema.to_string())
            .unwrap_or_else(|_| "-".into());
        let ratio = entry.decompressed_size as f64 / entry.compressed_size.max(1) as f64;
        println!(
            "{:<28} {:<6} schema {:<6} {:>10} -> {:>10} bytes  x{ratio:.1}",
            entry.name,
            entry.extension,
            schema,
            entry.compressed_size,
            entry.decompressed_size,
        );
    }
    Ok(())
}

/// sha256 of every decompressed section, so another reader can be compared byte for byte.
fn hashes(path: &str) -> fm_core::Result<()> {
    use sha2::{Digest, Sha256};
    let container = Container::open(path)?;
    let mut names: Vec<String> = container.sections().map(|e| e.name.clone()).collect();
    names.sort();
    for name in names {
        let bytes = container.section(&name)?;
        let digest = Sha256::digest(&bytes);
        let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        println!("{name} {hex} {}", bytes.len());
    }
    Ok(())
}

/// Everything one player read produces, with the time each stage took.
struct PlayerRun {
    info: fm_core::SaveInfo,
    players: Vec<fm_core::players::Player>,
    markerless: usize,
    section_ms: f64,
    locate_ms: f64,
    decode_ms: f64,
}

/// Locate and decode every player of one save, timing each stage.
fn read_players(path: &str) -> fm_core::Result<PlayerRun> {
    let started = Instant::now();
    let container = Container::open(path)?;
    let info = SaveInfo::read(&container)?;
    let major = info
        .game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok());
    let Some((record_layout, person_layout, pool_layout)) =
        major.and_then(fm_core::scan::player_layouts)
    else {
        return Err(fm_core::Error::Corrupt(format!(
            "{} is a game this reader carries no player layouts for",
            info.game
        )));
    };
    let Some(clock) = info.game_date else {
        return Err(fm_core::Error::Corrupt(
            "the save's in-game date is unreadable, so person blocks and ages cannot be decoded"
                .into(),
        ));
    };
    let game_db = container.section("game_db")?;
    let section_loaded = Instant::now();
    let pools = fm_core::scan::locate_name_pools(&game_db, pool_layout)?;
    let records =
        fm_core::scan::locate_player_records(&game_db, pools.end_offset, record_layout)?;
    let located = Instant::now();
    let decoder =
        fm_core::players::PlayerDecoder::new(record_layout, person_layout, &pools, clock);
    let mut players = Vec::with_capacity(records.record_offsets.len());
    let last_position = records.record_offsets.len() - 1;
    for (position, &record_offset) in records.record_offsets.iter().enumerate() {
        let window_end = if position < last_position {
            records.record_offsets[position + 1]
        } else {
            game_db.len() as u64
        };
        players.push(decoder.decode(
            &game_db,
            record_offset,
            window_end,
            position == last_position,
        )?);
    }
    let decoded = Instant::now();
    Ok(PlayerRun {
        info,
        players,
        markerless: records.markerless_count,
        section_ms: (section_loaded - started).as_secs_f64() * 1000.0,
        locate_ms: (located - section_loaded).as_secs_f64() * 1000.0,
        decode_ms: (decoded - located).as_secs_f64() * 1000.0,
    })
}

/// The registered build a run borrows layouts for, used only to say so on stderr.
fn registered_build(major: u16) -> &'static str {
    match major {
        26 => fm_core::info::FM26_REGISTERED_BUILD,
        _ => fm_core::info::FM27_REGISTERED_BUILD,
    }
}

fn players(path: &str, json: bool, limit: Option<usize>) -> fm_core::Result<()> {
    let run = read_players(path)?;
    let major = run
        .info
        .game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .unwrap_or(27);
    if !run.info.known_build {
        eprintln!(
            "fm: build {} has no registered layout; borrowing the {} layout",
            run.info.build,
            registered_build(major)
        );
    }
    let count = limit.unwrap_or(usize::MAX).min(run.players.len());
    if json {
        let record_layout = &fm_core::scan::player_layouts(major)
            .expect("the run's own layout")
            .0;
        for player in &run.players[..count] {
            println!("{}", player.json_line(record_layout));
        }
    } else {
        for player in &run.players[..count] {
            println!("{:<10} {}", player.uid, player.name.as_deref().unwrap_or("-"));
        }
    }
    eprintln!(
        "fm: {} players ({} markerless) in {:.1} ms: locate {:.1} ms, decode {:.1} ms \
         (game_db section {:.1} ms)",
        run.players.len(),
        run.markerless,
        run.locate_ms + run.decode_ms,
        run.locate_ms,
        run.decode_ms,
        run.section_ms,
    );
    Ok(())
}

fn perf(path: &str) -> fm_core::Result<()> {
    let started = Instant::now();
    let container = Container::open(path)?;
    let opened = started.elapsed();

    let started = Instant::now();
    let info = SaveInfo::read(&container)?;
    let metadata = started.elapsed();

    let mut names: Vec<String> = container.sections().map(|e| e.name.clone()).collect();
    names.sort();
    let started = Instant::now();
    let mut total = 0usize;
    let mut slowest = (String::new(), std::time::Duration::ZERO);
    for name in &names {
        let at = Instant::now();
        let bytes = container.section(name)?;
        total += bytes.len();
        let took = at.elapsed();
        if took > slowest.1 {
            slowest = (name.clone(), took);
        }
    }
    let all = started.elapsed();

    println!("save           {}", container.path().display());
    println!("file size      {} bytes", container.file_size());
    println!("sections       {}", names.len());
    println!("open (head)    {:.2} ms", opened.as_secs_f64() * 1000.0);
    println!("metadata       {:.2} ms", metadata.as_secs_f64() * 1000.0);
    println!(
        "all sections   {:.2} ms ({:.1} MiB decompressed, slowest {} at {:.2} ms)",
        all.as_secs_f64() * 1000.0,
        total as f64 / (1024.0 * 1024.0),
        slowest.0,
        slowest.1.as_secs_f64() * 1000.0
    );
    println!("build          {}", info.build);
    println!("layout         {}", if info.known_build {
        "registered".to_string()
    } else {
        let major = info
            .game
            .strip_prefix("FM")
            .and_then(|major| major.parse::<u16>().ok())
            .unwrap_or(27);
        format!("unregistered build, borrowing {}", registered_build(major))
    });
    // The player read reopens the save to get its own fresh timings; decompressing
    // game_db again is part of what it measures.
    match read_players(path) {
        Ok(run) => println!(
            "players        {} records ({} markerless) in {:.1} ms: locate {:.1} ms, \
             decode {:.1} ms (game_db section {:.1} ms)",
            run.players.len(),
            run.markerless,
            run.locate_ms + run.decode_ms,
            run.locate_ms,
            run.decode_ms,
            run.section_ms,
        ),
        Err(error) => println!("players        failed: {error}"),
    }
    Ok(())
}

fn quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for byte in value.chars() {
        match byte {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
