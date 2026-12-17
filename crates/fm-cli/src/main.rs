//! `fm` inspects Football Manager saves without a game install or a Python runtime.

use std::process::ExitCode;
use std::time::Instant;

use fm_core::{Container, SaveInfo, json_string};

#[macro_use]
mod style;
mod args;
mod backups;
mod catalog;
mod catalog_players;
mod catalog_views;
mod defaults;
mod help;
mod patch;
mod player_compare;
mod progress;
mod prompt;
mod reader_lists;
mod saves;
mod table;
mod tools;
mod tui;

use args::{expand_option_values, options, positionals};

const USAGE: &str = "\
fm inspects Football Manager saves.

Help:
  fm help [<command>]             this text, or one command's part of it; `fm <command>
                                  --help` is the same
  fm --version                    the version of this build
  fm completions bash|zsh|fish    shell completion for fm commands, flags and paths;
                                  source it, e.g. source <(fm completions bash)

Game and tools:
  fm tools [--domain SLUG] [--json | --text]
                                  the MCP server's tool registry: name, domain, backend,
                                  read or write, and title; --json adds each tool's
                                  description and parameters
  fm tool <name> --schema         one tool's input schema
  fm tool <name> [--args JSON] [--arg KEY=VALUE ...] [--fog on|off] [--apply] [--yes]
          [--pretty]
                                  run one tool in process, as the window does: the same
                                  schema check, fog of war and write guard; a VALUE that
                                  parses as JSON is JSON, otherwise text; a write tool
                                  only previews unless --apply is passed, and on a terminal
                                  --apply shows that preview and asks first, unless --yes
                                  (-y) is given. Without --args/--arg a terminal prompts
                                  for required fields (never in a pipe); --fog sets the
                                  fog of war, which save tools that reveal ability need;
                                  game_* tools need the game and its bridge plugin, and
                                  desktop_* tools click on this desktop
  fm newgen_<operation> --arg snapshot=N [--arg KEY=VALUE ...] [--apply] [--yes]
                                  alias for fm tool save_newgen_<operation>. See docs/newgen.md
                                  for the operator-controlled pack and verified roster.
  fm advance [--days N] [--apply] [--yes] [--json | --text]
                                  preview by default; --days limits Continue presses
                                  (1–50), not guaranteed calendar days
  fm inbox [--limit N] [--json | --text]
                                  read the live inbox; --limit accepts 1–200 messages
  fm inbox mark <message-id> <read|unread|important> [--apply] [--yes] [--json | --text]
                                  preview marking one stable message ID from fm inbox;
                                  a message index is not a substitute for its ID
  fm tactic-slot <1|2|3> <rename|duplicate|delete> [--name NEW] [--apply] [--yes] [--json | --text]
                                  operate on the active tactic slot; only rename takes
                                  --name, and a change is previewed unless --apply is given
  fm adverts [list|remove <title>] [--apply] [--yes] [--json | --text]
                                  list visible club staff adverts, or preview removing
                                  an exact title (quote titles with spaces); apply only to remove
  fm national [pool|squad] [--json | --text]
                                  read the national manager's visible player table
                                  (pool by default), not the club internationals screen
  fm standings [--competition NAME] [--json | --text]
                                  read the league tables visible in the game
  fm staff-live [--search QUERY] [--json | --text]
                                  read club staff, or search for a staff member by name
  fm lang <english|portuguese> [--apply] [--yes] [--json | --text]
                                  preview a language change, or apply and verify it
  fm search-live [--filter FILTER] [--json | --text]
                                  read the visible player report; all clears active filters
  fm live                         what the game bridge reports the game is doing, as
                                  JSON; exits 1 when the bridge does not answer
  fm doctor [--game-dir DIR] [--json]
                                  check the chain the bridge needs, from the game files
                                  to the plugin answering, as fm-mcp doctor does

Saves and lists:
  fm saves [--json | --text] [--root DIR ...]
                                  every save on this machine, newest first, found by the
                                  window's own walk: in-game date, game, name, size and
                                  path, or why a file would not open; --root searches
                                  the named folders instead
  fm shortlist [<career> [add|remove <uid> ...]]
                                  the window's shortlist: the careers that have one, a
                                  career's starred player uids, or star and unstar them
  fm notes [<career> [player|club <uid> [--set TEXT | --clear]]]
                                  the window's notes: the careers that have them, a
                                  career's notes as JSON lines, or one note to read,
                                  set or clear
  fm saved-filters [remove <name>]
                                  the window's saved Players filters as JSON lines, or
                                  delete one; catalog-players --saved-filter applies one

Reading a save:
  fm info <save.fm> [--json]      game, build, database version, in-game date
  fm sections <save.fm> [--json] [--all]
                                  every section in the save, with sizes; --all adds the
                                  per-match files the directory also lists
  fm hashes <save.fm>             sha256 of every decompressed section
  fm tables <save.fm>             the tables this reader decodes, and the ones it does not yet
  fm table <save.fm> <name> --json [--limit N] [--season YEAR] [--active] [--names NAMES.csv]
                                  one table, one JSON object per line; --names fills
                                  competition names from a database_id,name CSV,
                                  --season narrows player-season-history to one season,
                                  and --active narrows injuries to active typed rows
                                  (date >= in-game date)
  fm players <save.fm> --json [--limit N] [--names NAMES.csv]
                                  every player, one JSON object per line
  fm perf <save.fm>               how long each stage of a read takes

Catalog:
  fm import <save.fm> <catalog.sqlite> [--names NAMES.csv]
                                  import one snapshot and print its id
  fm catalog [<catalog.sqlite>] [--text]
                                  list imported snapshots
  fm catalog-tables [<catalog.sqlite>] <save-id>
                                  list imported tables and their row counts
  fm catalog-table [<catalog.sqlite>] <save-id> <name> [--limit N] [--offset N]
                                  one JSON object per line, in table order
  fm search [<catalog.sqlite>] <save-id> <name> [--limit N]
                                  search player, staff, club and stadium names
  fm catalog-players [<catalog.sqlite>] <save-id> [--name TEXT] [--club TEXT]
          [--position CODE] [--min-familiarity N] [--min-ca N] [--max-ca N]
          [--min-pa N] [--max-pa N] [--min-age N] [--max-age N] [--max-wage N]
          [--max-value N] [--contract-before YYYY-MM-DD] [--gender men|women]
          [--my-club] [--sort name|age|ca|pa|value|wage|contract [--reverse]]
          [--shortlist] [--saved-filter NAME] [--limit N] [--csv | --text | --json]
                                  one snapshot's players filtered as the Players tab
                                  filters them: an aligned table on a terminal, else one
                                  JSON object per line, or the tab's CSV; --name searches names, --club matches part of the
                                  club name and --position the start of a natural
                                  position, both ignoring case and accents; bounds are
                                  inclusive and a player with no value for one fails it;
                                  --gender keeps free agents; --my-club is the human
                                  manager's club; --shortlist keeps the career's
                                  starred players; --saved-filter fills the flags left
                                  empty from a filter saved in the window; --sort puts
                                  the largest numbers and the earliest name or contract
                                  first; --text and --json force the table or JSON
  fm tui --live                   bridge, inbox, standings and read-only tool shortcuts; no catalog needed
  fm tui [<catalog.sqlite>] [<save-id>]
                                  browse one snapshot's players full screen, in a terminal:
                                  search, filter and sort them as the Players tab does,
                                  open a profile, compare two players and star them; with
                                  no snapshot it opens a list of them; ? lists the keys
  fm catalog-player [<catalog.sqlite>] <save-id> <uid>
                                  one player's whole archived record as JSON
  fm catalog-player-compare [<catalog.sqlite>] <save-id> <uid> <uid> [--json]
                                  two players side by side: identity, ability, contract
                                  and every attribute by group, with how far the second
                                  is above the first; --json prints one line per field
  fm catalog-player-history [<catalog.sqlite>] <save-id> <uid>
                                  that player's season-by-season history, one JSON
                                  object per season and competition
  fm catalog-progression [<catalog.sqlite>] <save-id> <uid>
                                  that player's CA, PA, value, wage and attributes in
                                  every snapshot of the same career, oldest first
  fm catalog-clubs [<catalog.sqlite>] <save-id> [--name TEXT] [--limit N] [--text | --json]
  fm catalog-staff [<catalog.sqlite>] <save-id> [--name TEXT] [--limit N] [--text | --json]
                                  the club or staff list in name order: an aligned table
                                  on a terminal, else one JSON object per line; --text and
                                  --json force either; --name searches names
  fm catalog-club [<catalog.sqlite>] <save-id> <uid>
                                  one club with its finances, facilities, sponsorships,
                                  staff, stadiums and affiliates as one JSON object
  fm catalog-staff-member [<catalog.sqlite>] <save-id> <uid>
                                  one staff member's whole archived record as JSON
  fm catalog-prune <catalog.sqlite> [--keep N] [--source SAVE] [--dry-run]
                                  keep the newest N snapshots (3 by default) of each
                                  imported save and delete the rest, then reclaim the
                                  file's pages; a snapshot is ~400 MB
  fm compare [<catalog.sqlite>] <old-id> <new-id> [--table NAME] [--limit N]
                                  what changed between two imported snapshots: per
                                  table, rows and keys added, removed and changed;
                                  --table adds the keys, and the fields that moved

Backups and edits:
  fm backup <save.fm> [--keep N]  copy the save into its own backup folder; --keep N
                                  (5 by default) is how many copies to keep
  fm backups [<save.fm>]          the backups taken, newest first
  fm restore <backup.fm> <save.fm> [--force] [--yes]
                                  put a backup back over a save; a save the game has
                                  played past is only replaced with --force; on a
                                  terminal it asks before writing, unless --yes (-y)
  fm patch <save.fm> --out <new.fm> --set UID.FIELD=VALUE [--set ...]
           [--dry-run] [--force] [--journal <journal.jsonl>]
           [--allow-borrowed-layout] [--yes]
                                  write a player's fields into a copy: FIELD is
                                  ability.current, ability.potential, attribute.<name>,
                                  condition, match_sharpness, transfer_value, height,
                                  reputation.home/current/world, left_foot, right_foot,
                                  contract.wage, contract.start, contract.end,
                                  contract.squad_status or loan.end (dates as YYYY-MM-DD);
                                  first_name_id, surname_id or common_name_id take an
                                  existing ID or unique exact name in the matching table;
                                  prefix with staff. for a non-human staff UID. Requires
                                  a registered build and game_db schema 4000 even with
                                  --allow-borrowed-layout. Inline legal name is unchanged;
                                  the copy is verified against the source and read back
                                  before fm exits; --out must not already exist unless
                                  --force is passed; --journal records every edit and both
                                  files' SHA-256 digests as JSONL; a save whose build has
                                  no registered layout is refused unless
                                  --allow-borrowed-layout is passed; on a terminal it
                                  shows the edits and asks before writing, unless --yes
                                  (-y) is given; --dry-run never asks
  fm undo <journal.jsonl> --out <new.fm> [--force] [--yes]
                                  put a patch's before bytes back into a copy of the save
                                  it wrote; the journaled output's SHA-256 must still
                                  match the journal, and --out must not already exist
                                  unless --force is passed; on a terminal it asks before
                                  writing, unless --yes (-y)
  fm presets [save <name> FIELD=N ... | remove <name>]
                                  the built-in presets and the window's own, with the
                                  fields each writes; save or remove one of the window's,
                                  where each field is FIELD=N, FIELD>=N, FIELD+N or
                                  FIELD-N
  fm bulk <save.fm> --out <new.fm> --preset <name> --uid <uid> [--uid ...]
          [--force] [--journal <journal.jsonl>] [--allow-borrowed-layout] [--yes]
                                  apply a preset, built-in or the window's, to several
                                  players in a copy: the copy is verified against the
                                  source and read back before fm exits, exactly as
                                  fm patch proves one edit;
                                  --out, --force, --journal, --allow-borrowed-layout and
                                  --yes mean what they mean for fm patch

A catalog command given no catalog reads the window's ($XDG_DATA_HOME/fm-scoutr/
catalog.sqlite3, or FM_SCOUTR_CATALOG), and a <save-id> may be `latest`, the newest
snapshot, or `previous`, the one before it in the same career:
`fm catalog-players latest --club Benfica`, `fm compare previous latest`.

On a terminal, a catalog command left without its snapshot asks which one, and
catalog-player, -history, -progression, -compare, catalog-club and catalog-staff-member
left without a uid ask for the record, narrowing as you type; Esc or Ctrl-C leaves with
status 130. fm patch, undo, bulk, restore and tool --apply show what they will write and
ask first, answering no by default; --yes (-y) skips the question. Piped, nothing asks:
a missing argument is a usage error and a write needs no answer.

On a terminal, fm saves, fm catalog, fm tools and the catalog listings print an aligned
table, with ~ for the home folder, and tables, fm doctor and fm: messages are coloured;
piped, they print the tab-separated or JSON lines scripts read, with full paths. --text
forces the table, --json the JSON. NO_COLOR turns colour off and FORCE_COLOR on.

Any ported table name also works as a command, so `fm clubs <save.fm> --json` is
`fm table <save.fm> clubs --json`.

fm writes a save only with `fm restore`, `fm patch`, `fm undo` and `fm bulk`, and each
writes to a file you name: no command here edits a save in place. `fm tool --apply` runs
a write tool, which changes what that tool changes: the running game, or the files it names.";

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

    let raw: Vec<String> = std::env::args().skip(1).collect();
    // Completion receives shell tokens verbatim (including unfinished --flag=value tokens).
    let args = if raw.first().is_some_and(|s| s == "__complete") {
        raw
    } else {
        expand_option_values(raw)
    };
    let Some(command) = args.first() else {
        println!("{}", help::overview(USAGE, style::out()));
        return ExitCode::SUCCESS;
    };
    let _ = COMMAND.set(command.clone());
    if let Some(result) = help::run(USAGE, command, &args[1..]) {
        return result;
    }
    let rest = match defaults::fill(command, args[1..].to_vec()) {
        Ok(rest) => rest,
        Err(message) => {
            fail!("{message}");
            return ExitCode::FAILURE;
        }
    };
    let rest = match prompt::fill(command, rest, prompt::interactive()) {
        Ok(rest) => rest,
        Err(stop) => return stop.exit(),
    };
    let rest = rest.as_slice();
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
                fail!("{error}");
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };
    let names = names.as_ref();
    if let Some(result) = tools::run(command, rest) {
        return result;
    }
    if let Some(result) = reader_lists::run(command, rest) {
        return result;
    }
    if command == "saves" {
        return saves::run(rest);
    }
    if command == "catalog-player-compare" {
        return player_compare::run(rest);
    }
    if command == "tui" {
        return tui::run(rest);
    }
    if let Some(result) = catalog_views::run(command, rest) {
        return result;
    }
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
            fail!("{wrong}");
            return usage_error();
        }
    };
    let positionals = positionals(rest);
    let (json, all, active, limit, season) = (
        parsed.json,
        parsed.all,
        parsed.active,
        parsed.limit,
        parsed.season,
    );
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
            (Some(path), Some(name)) => table(path, name, json, limit, season, active, names),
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
            Some(path) => table(path, name, json, limit, season, active, names),
            None => return usage_error(),
        },
        _ => return usage_error(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            fail!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// The command this run was asked for, so a usage error can show that command's usage alone.
static COMMAND: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn usage_error() -> ExitCode {
    let command = COMMAND.get().map_or("", String::as_str);
    match help::topic_help(USAGE, command) {
        Some(own) => eprintln!("Usage:\n{own}\n\n`fm help` lists every command."),
        None => help::unknown(USAGE, command),
    }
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
        warn!(
            "{} section(s) could not be read in full: {}",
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
            json_string(&info.game),
            json_string(&info.build),
            info.build_number,
            info.known_build,
            json_string(&info.db_version),
            if info.game_date.is_some() {
                json_string(&date)
            } else {
                "null".into()
            },
            info.time_slot,
            json_string(&container.save_name),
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
                json_string(&entry.name),
                json_string(&entry.extension),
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
pub(crate) fn registered_build(major: u16) -> &'static str {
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
    warn!(
        "build {} has no registered layout; borrowing the {} layout",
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
        return table(path, "players", json, limit, None, false, names);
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
    fail!("{}", table.summary());
    Ok(())
}

/// `fm table` and every ported table name: one table as JSON lines.
fn table(
    path: &str,
    name: &str,
    json: bool,
    limit: Option<usize>,
    season: Option<u16>,
    active: bool,
    names: Option<&fm_core::names::CompetitionNames>,
) -> fm_core::Result<()> {
    let (container, info) = open_save(path)?;
    // A season narrows the one table that carries seasons; asking for it anywhere else is a
    // mistake the command refuses instead of quietly returning every row.
    if season.is_some()
        && !fm_core::TableId::from_name(name).is_some_and(fm_core::TableId::carries_season)
    {
        return Err(fm_core::Error::Corrupt(format!(
            "--season applies to player-season-history, the only table that carries a season; \
             {name} has none (player-season-stats is the current season by construction)"
        )));
    }
    if active && name != "injuries" {
        return Err(fm_core::Error::Corrupt(format!(
            "--active applies only to injuries; {name} has no active/history split"
        )));
    }
    // A limited read stops keeping rows at the limit instead of materialising a table that is
    // about to be thrown away; `fm table <save> players --limit 1` should cost one row, not 77k.
    let read = if active {
        Some(fm_core::injuries::read_active_table(&container, &info)?)
    } else {
        match (limit, season) {
            (None, None) => fm_core::tables::read_with(&container, &info, name, names)?,
            (limit, season) => fm_core::tables::read_filtered(
                &container,
                &info,
                name,
                season,
                limit.unwrap_or(usize::MAX),
            )?,
        }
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
    fail!("{}", read.summary);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn command_json_strings_use_short_escapes_for_carriage_return_and_tab() {
        assert_eq!(json_string("career\r\tname"), r#""career\r\tname""#);
    }

    #[test]
    fn a_joined_flag_is_expanded_into_a_flag_and_its_value() {
        assert_eq!(
            expand_option_values(args(&["--limit=200"])),
            ["--limit", "200"]
        );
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
        assert!(
            options(
                "table",
                &args(&["--json", "--limit", "3", "--season", "2028", "--active"])
            )
            .is_ok()
        );
        assert!(
            options("injuries", &args(&["--json", "--active"]))
                .unwrap()
                .active
        );
    }

    #[test]
    fn players_takes_no_season() {
        assert!(options("players", &args(&["--season", "2028"])).is_err());
        assert!(options("players", &args(&["--active"])).is_err());
    }

    #[test]
    fn an_unknown_command_is_left_to_the_dispatch_table() {
        assert!(options("nonsense", &args(&["--limit", "3"])).is_ok());
    }
}
