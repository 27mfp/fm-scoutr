//! `fm` inspects Football Manager saves without a game install or a Python runtime.

use std::process::ExitCode;
use std::time::Instant;

use fm_core::{Container, SaveInfo};

mod backups;
mod catalog;
mod patch;

const USAGE: &str = "\
fm inspects Football Manager saves.

Usage:
  fm info <save.fm> [--json]      game, build, database version, in-game date
  fm sections <save.fm> [--json] [--all]
                                  every section in the save, with sizes; --all adds the
                                  per-match files the directory also lists
  fm hashes <save.fm>             sha256 of every decompressed section
  fm tables <save.fm>             the tables this reader decodes, and the ones it does not yet
  fm table <save.fm> <name> --json [--limit N] [--season YEAR] [--names NAMES.csv]
                                  one table, one JSON object per line; --names fills
                                  competition names from a database_id,name CSV, and
                                  --season narrows player-season-history to one season
  fm players <save.fm> --json [--limit N]
                                  every player, one JSON object per line
  fm perf <save.fm>               how long each stage of a read takes
  fm import <save.fm> <catalog.sqlite> [--names NAMES.csv]
                                  import one snapshot and print its id
  fm catalog <catalog.sqlite>    list imported snapshots
  fm catalog-tables <catalog.sqlite> <save-id>
                                  list imported tables and their row counts
  fm catalog-table <catalog.sqlite> <save-id> <name> [--limit N] [--offset N]
                                  one JSON object per line, in table order
  fm search <catalog.sqlite> <save-id> <name> [--limit N]
                                  search player, staff, club and stadium names
  fm catalog-prune <catalog.sqlite> [--keep N] [--source SAVE] [--dry-run]
                                  keep the newest N snapshots (3 by default) of each
                                  imported save and delete the rest, then reclaim the
                                  file's pages; a snapshot is ~400 MB
  fm compare <catalog.sqlite> <old-id> <new-id> [--table NAME] [--limit N]
                                  what changed between two imported snapshots: per
                                  table, rows and keys added, removed and changed;
                                  --table adds the keys, and the fields that moved
  fm backup <save.fm> [--keep N]  copy the save into its own backup folder; --keep N
                                  (5 by default) is how many copies to keep
  fm backups [<save.fm>]          the backups taken, newest first
  fm restore <backup.fm> <save.fm> [--force]
                                  put a backup back over a save; a save the game has
                                  played past is only replaced with --force
  fm patch <save.fm> --out <new.fm> --set UID.FIELD=VALUE [--set ...] [--dry-run] [--force]
                                  write a player's numbers into a copy: FIELD is
                                  ability.current, ability.potential or
                                  attribute.<name>; the copy is verified against
                                  the source and read back before fm exits;
                                  --out must not already exist unless --force
                                  is passed

Any ported table name also works as a command, so `fm clubs <save.fm> --json` is
`fm table <save.fm> clubs --json`.

fm writes a save only with `fm restore` and `fm patch`, and both write to a
file you name: no command here edits a save in place.";

/// `--limit=200` and `--limit 200` mean the same thing.
///
/// A joined flag is expanded before any command parses its arguments, so every flag accepts both
/// spellings — and a flag written the joined way can no longer disappear without a word. Only
/// arguments that begin with `--` are split, so a value that holds an `=` (`--set uid.field=5`)
/// is untouched.
fn expand_option_values(args: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    for argument in args {
        match argument.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => {
                out.push(flag.to_owned());
                out.push(value.to_owned());
            }
            _ => out.push(argument),
        }
    }
    out
}

/// The flags every table command shares, once parsed.
struct Options {
    json: bool,
    all: bool,
    limit: Option<usize>,
    season: Option<u16>,
}

/// The flags one command reads. A flag it does not read is a usage error rather than a silent
/// no-op: `fm hashes --json` asking for machine-readable output must not print prose and exit 0.
fn accepts(command: &str) -> &'static [&'static str] {
    const TABLE: &[&str] = &["--json", "--limit", "--season", "--names"];
    match command {
        "info" => &["--json"],
        "sections" => &["--json", "--all"],
        "hashes" | "tables" | "perf" | "help" | "--help" | "-h" => &[],
        "players" => &["--json", "--limit", "--names"],
        "table" => TABLE,
        // An unknown command is not this function's job: the dispatch table refuses it below.
        _ => TABLE,
    }
}

/// Parse the shared flags, refusing a value that does not parse and a flag the command never reads.
///
/// `--limit abc` reading the whole table because the value was quietly dropped is the opposite of
/// what the caller asked for, so a bad value is a usage error the way a bad `--season` already is.
/// The same goes for a flag that parses but means nothing to this command.
fn options(command: &str, rest: &[String]) -> Result<Options, String> {
    let accepted = accepts(command);
    let mut parsed = Options { json: false, all: false, limit: None, season: None };
    let mut index = 0;
    while index < rest.len() {
        let flag = rest[index].as_str();
        index += 1;
        if flag.starts_with("--") && !accepted.contains(&flag) {
            return Err(format!("{command} takes no {flag}"));
        }
        match flag {
            "--json" => parsed.json = true,
            "--all" => parsed.all = true,
            "--limit" | "--season" | "--names" => {
                let value = rest
                    .get(index)
                    .ok_or_else(|| format!("{flag} needs a value"))?;
                index += 1;
                match flag {
                    "--limit" => {
                        parsed.limit = Some(
                            value
                                .parse()
                                .map_err(|_| format!("{value:?} is not a limit"))?,
                        )
                    }
                    "--season" => {
                        parsed.season = Some(
                            value
                                .parse()
                                .map_err(|_| format!("{value:?} is not a season year"))?,
                        )
                    }
                    // The name map is read before dispatch; this only keeps its value out of the
                    // positionals.
                    _ => {}
                }
            }
            other if other.starts_with("--") => {
                return Err(format!("{other} is not an option here"))
            }
            _ => {}
        }
    }
    Ok(parsed)
}

/// Every positional argument: the save, and for `fm table` the table name.
///
/// The value after an option is never one, which is what keeps `--season 2028` from being read as
/// a table name.
fn positionals(rest: &[String]) -> Vec<&String> {
    let mut out = Vec::new();
    let mut index = 0;
    while index < rest.len() {
        let argument = &rest[index];
        index += 1;
        match argument.as_str() {
            "--limit" | "--season" | "--names" => index += 1,
            flag if flag.starts_with("--") => {}
            _ => out.push(argument),
        }
    }
    out
}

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

    let args: Vec<String> = expand_option_values(std::env::args().skip(1).collect());
    let Some(command) = args.first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let rest = &args[1..];
    // A name map is read once, before any table: a file that does not read is a failure of the
    // run, never a table that quietly comes out without names.
    let names_path = rest
        .iter()
        .position(|arg| arg == "--names")
        .and_then(|at| rest.get(at + 1));
    let names = match names_path {
        Some(names_path) => match fm_core::names::CompetitionNames::read(names_path) {
            Ok(names) => Some(names),
            Err(error) => {
                eprintln!("fm: {error}");
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };
    let names = names.as_ref();
    if let Some(result) = catalog::run(command, rest, names) {
        return result;
    }
    if let Some(result) = backups::run(command, rest) {
        return result;
    }
    if let Some(result) = patch::run(command, rest) {
        return result;
    }
    // Only a command that reached this point is one of the table readers, so this is also the
    // first moment every remaining flag belongs to it.
    let parsed = match options(command, rest) {
        Ok(parsed) => parsed,
        Err(wrong) => {
            eprintln!("fm: {wrong}");
            return usage_error();
        }
    };
    let positionals = positionals(rest);
    let (json, all, limit, season) = (parsed.json, parsed.all, parsed.limit, parsed.season);
    let path = positionals.first().map(|path| path.as_str());
    let result = match command.as_str() {
        "info" => match path {
            Some(path) => info(path, json),
            None => return usage_error(),
        },
        "sections" => match path {
            Some(path) => sections(path, json, all),
            None => return usage_error(),
        },
        "hashes" => match path {
            Some(path) => hashes(path),
            None => return usage_error(),
        },
        "tables" => match path {
            Some(path) => tables(path),
            None => return usage_error(),
        },
        "table" => match (path, positionals.get(1)) {
            (Some(path), Some(name)) => table(path, name, json, limit, season, names),
            _ => return usage_error(),
        },
        "perf" => match path {
            Some(path) => perf(path),
            None => return usage_error(),
        },
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(())
        }
        // A ported table name is its own command: `fm players <save>` is the players table.
        name if fm_core::tables::is_implemented(name) => match path {
            Some(path) if name == "players" => players(path, json, limit, names),
            Some(path) => table(path, name, json, limit, season, names),
            None => return usage_error(),
        },
        _ => return usage_error(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("fm: {error}");
            ExitCode::FAILURE
        }
    }
}

fn usage_error() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

fn info(path: &str, json: bool) -> fm_core::Result<()> {
    let started = Instant::now();
    let container = Container::open(path)?;
    let opened = started.elapsed();
    let info = SaveInfo::read(&container)?;
    let elapsed = started.elapsed();
    // A section whose stored bytes do not cover the head the schema probe asks for is a fact about
    // the save, not a section without a schema. `section_head` truncates by design, so the short
    // read is detected here rather than raised there.
    let wanted_head = 8usize;
    let unreadable: Vec<&str> = container
        .sections()
        .filter(|entry| {
            let wanted = wanted_head.min(entry.decompressed_size.min(usize::MAX as u64) as usize);
            match container.section_head(&entry.name, wanted_head) {
                Ok(head) => head.len() < wanted,
                Err(_) => true,
            }
        })
        .map(|entry| entry.name.as_str())
        .collect();
    if !unreadable.is_empty() {
        eprintln!(
            "fm: {} section(s) could not be read in full: {}",
            unreadable.len(),
            unreadable.join(", ")
        );
    }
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
            entry.name, entry.extension, schema, entry.compressed_size, entry.decompressed_size,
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

/// The registered build a run borrows layouts for, used only to say so on stderr.
fn registered_build(major: u16) -> &'static str {
    match major {
        26 => fm_core::info::FM26_REGISTERED_BUILD,
        _ => fm_core::info::FM27_REGISTERED_BUILD,
    }
}

/// Say so on stderr when the save's build has no registered layouts of its own.
fn warn_unregistered_build(info: &SaveInfo) {
    if info.known_build {
        return;
    }
    let major = info
        .game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .unwrap_or(27);
    eprintln!(
        "fm: build {} has no registered layout; borrowing the {} layout",
        info.build,
        registered_build(major)
    );
}

/// Open a save and read its metadata, saying so when the build has no registered layout.
fn open_save(path: impl AsRef<std::path::Path>) -> fm_core::Result<(Container, SaveInfo)> {
    let container = Container::open(path)?;
    let info = SaveInfo::read(&container)?;
    warn_unregistered_build(&info);
    Ok((container, info))
}

/// `fm players`: the players table, or the short human listing without `--json`.
fn players(
    path: &str,
    json: bool,
    limit: Option<usize>,
    names: Option<&fm_core::names::CompetitionNames>,
) -> fm_core::Result<()> {
    if json {
        return table(path, "players", json, limit, None, names);
    }
    let (container, info) = open_save(path)?;
    let table = fm_core::players::read_table(&container, &info)?;
    let count = limit.unwrap_or(usize::MAX).min(table.players.len());
    for player in &table.players[..count] {
        println!(
            "{:<10} {}",
            player.uid,
            player.name.as_deref().unwrap_or("-")
        );
    }
    eprintln!("fm: {}", table.summary());
    Ok(())
}

/// `fm table` and every ported table name: one table as JSON lines.
fn table(
    path: &str,
    name: &str,
    json: bool,
    limit: Option<usize>,
    season: Option<u16>,
    names: Option<&fm_core::names::CompetitionNames>,
) -> fm_core::Result<()> {
    let (container, info) = open_save(path)?;
    // A season narrows the one table that carries seasons; asking for it anywhere else is a
    // mistake the command refuses instead of quietly returning every row.
    if season.is_some() && name != "player-season-history" {
        return Err(fm_core::Error::Corrupt(format!(
            "--season applies to player-season-history, the only table that carries a season; \
             {name} has none (player-season-stats is the current season by construction)"
        )));
    }
    // A limited read stops keeping rows at the limit instead of materialising a table that is
    // about to be thrown away; `fm table <save> players --limit 1` should cost one row, not 77k.
    let read = match (limit, season) {
        (None, None) => fm_core::tables::read_with(&container, &info, name, names)?,
        (limit, season) => fm_core::tables::read_filtered(
            &container,
            &info,
            name,
            season,
            limit.unwrap_or(usize::MAX),
        )?,
    };
    let Some(read) = read else {
        return Err(fm_core::Error::Corrupt(format!(
            "{name} is not a table this reader decodes yet; `fm tables {path}` lists both the \
             ported tables and the ones still missing"
        )));
    };
    if !json {
        return Err(fm_core::Error::Corrupt(
            "table output is JSON lines; add --json".into(),
        ));
    }
    let count = limit.unwrap_or(usize::MAX).min(read.rows.len());
    for row in &read.rows[..count] {
        println!("{row}");
    }
    eprintln!("fm: {}", read.summary);
    Ok(())
}

/// `fm tables`: which tables are ported and which are still missing, never silently empty.
fn tables(path: &str) -> fm_core::Result<()> {
    let (container, info) = open_save(path)?;
    println!(
        "{} build {} in {}",
        info.game,
        info.build,
        container
            .path()
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    );
    println!();
    println!("ported ({})", fm_core::tables::IMPLEMENTED.len());
    for name in fm_core::tables::IMPLEMENTED {
        println!("  {name}");
    }
    println!();
    println!("not ported yet ({})", fm_core::tables::NOT_PORTED.len());
    for name in fm_core::tables::NOT_PORTED {
        println!("  {name}");
    }
    Ok(())
}

/// One player read, with the time each stage took.
fn read_players(path: &str) -> fm_core::Result<(SaveInfo, fm_core::players::PlayerTable)> {
    // Its only caller is `perf`, which has already said it borrows a layout; warning here too
    // would print the same sentence twice for one run.
    let container = Container::open(path)?;
    let info = SaveInfo::read(&container)?;
    let table = fm_core::players::read_table(&container, &info)?;
    Ok((info, table))
}

fn perf(path: &str) -> fm_core::Result<()> {
    let started = Instant::now();
    let container = Container::open(path)?;
    let opened = started.elapsed();

    let started = Instant::now();
    let info = SaveInfo::read(&container)?;
    let metadata = started.elapsed();
    warn_unregistered_build(&info);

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
    println!(
        "layout         {}",
        if info.known_build {
            "registered".to_string()
        } else {
            let major = info
                .game
                .strip_prefix("FM")
                .and_then(|major| major.parse::<u16>().ok())
                .unwrap_or(27);
            format!("unregistered build, borrowing {}", registered_build(major))
        }
    );
    // The player read reopens the save to get its own fresh timings; decompressing
    // game_db again is part of what it measures.
    match read_players(path) {
        Ok((_, run)) => println!("players        {}", run.summary()),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn a_joined_flag_is_expanded_into_a_flag_and_its_value() {
        assert_eq!(expand_option_values(args(&["--limit=200"])), ["--limit", "200"]);
    }

    #[test]
    fn a_value_that_holds_an_equals_sign_is_left_alone() {
        assert_eq!(
            expand_option_values(args(&["--set", "1.a=5"])),
            ["--set", "1.a=5"]
        );
        assert_eq!(
            expand_option_values(args(&["--set=1.a=5"])),
            ["--set", "1.a=5"]
        );
    }

    #[test]
    fn a_positional_path_is_never_split() {
        assert_eq!(
            expand_option_values(args(&["/saves/a=b.fm"])),
            ["/saves/a=b.fm"]
        );
    }

    #[test]
    fn a_limit_that_does_not_parse_is_an_error() {
        assert!(options("table", &args(&["--limit", "abc"])).is_err());
    }

    #[test]
    fn a_season_that_does_not_parse_is_an_error() {
        assert!(options("table", &args(&["--season", "not-a-year"])).is_err());
    }

    #[test]
    fn an_unknown_flag_is_an_error() {
        assert!(options("nonsense", &args(&["--nonsense"])).is_err());
    }

    #[test]
    fn an_option_value_is_not_a_positional() {
        let rest = args(&["save.fm", "players", "--season", "2028"]);
        let found: Vec<&str> = positionals(&rest)
            .iter()
            .map(|value| value.as_str())
            .collect();
        assert_eq!(found, ["save.fm", "players"]);
    }

    #[test]
    fn hashes_takes_no_json() {
        assert!(options("hashes", &args(&["--json"])).is_err());
    }

    #[test]
    fn tables_takes_no_limit() {
        assert!(options("tables", &args(&["--limit", "3"])).is_err());
    }

    #[test]
    fn info_takes_json() {
        assert!(options("info", &args(&["--json"])).is_ok());
    }

    #[test]
    fn a_table_command_takes_its_own_flags() {
        assert!(options("table", &args(&["--json", "--limit", "3", "--season", "2028"])).is_ok());
    }

    #[test]
    fn players_takes_no_season() {
        assert!(options("players", &args(&["--season", "2028"])).is_err());
    }

    #[test]
    fn an_unknown_command_is_left_to_the_dispatch_table() {
        assert!(options("nonsense", &args(&["--limit", "3"])).is_ok());
    }
}
