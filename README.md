# Scoutr for Football Manager

A desktop app and command-line tool for reading Football Manager saves — and for making a small,
verified set of changes to them.

It reads a save directly, with no game install and no scripting runtime: the container, the 32
tables the game exports, and a window that browses them. Everything it shows comes from the save
in front of you, and every number in it has been checked against a reference implementation field
by field.

## What it does

**Scoutr** (`fm-scoutr`) lists the saves it finds, grouped by career, and browses them through
seven tabs:

| Tab | Key | What it is |
|---|---|---|
| Players | `Alt+1` | Every player, with name search, club and position filters, a CA/PA range, and CSV export |
| Clubs | `Alt+2` | Clubs with short name, nation and reputation |
| Staff | `Alt+3` | Staff with club, job, age, CA and PA |
| Compare | `Alt+4` | What changed between two imported snapshots, per table and per field |
| Saves | `Alt+5` | Backups of a save: take one, list them, restore one |
| Tables | `Alt+6` | Any of the 32 tables, with a season picker for the season tables |
| Squad | `Alt+7` | The players of one club, by position |

**The command line** (`fm`) does the same work, plus the writes:

| Command | What it does |
|---|---|
| `fm info <save>` | Game, build, database version, in-game date |
| `fm sections <save>` | Every section in the save, with sizes |
| `fm hashes <save>` | SHA-256 of every decompressed section |
| `fm tables <save>` | Which tables this build reads, and which it does not |
| `fm table <save> <name> --json` | One table, one JSON object per line |
| `fm players <save> --json` | Every player |
| `fm perf <save>` | How long each stage of a read takes |
| `fm import <save> <catalog.sqlite>` | Import one snapshot into the catalog |
| `fm catalog`, `fm catalog-tables`, `fm catalog-table` | Read the catalog back |
| `fm search <catalog> <id> <name>` | Name search across players, staff, clubs and stadiums |
| `fm compare <catalog> <old> <new>` | What two snapshots differ by |
| `fm catalog-prune <catalog>` | Keep the newest N snapshots of each save |
| `fm backup <save>`, `fm backups`, `fm restore <backup> <save>` | Byte copies of a save, with retention |
| `fm patch <save> --out <new> --set UID.FIELD=VALUE` | Write a player's ability or attributes into a **copy** |

Any ported table name also works as a command: `fm clubs <save> --json` is `fm table <save> clubs
--json`. `fm help` prints the full usage.

## What it never does

This tool is built around one rule: **it does not edit a save in place, ever.**

- `fm patch` writes a **new file** you name, refuses to overwrite an existing one unless you pass
  `--force`, verifies every section it did not edit is byte-identical to the source, and reads the
  value back through the same reader that decoded it — before it reports success.
- `fm restore` refuses a backup from another career, refuses a save the game has played past
  unless you pass `--force`, and keeps a copy of the save it replaces.
- Nothing is uploaded. There is no telemetry and no network code in the binary.

## Requirements

- Linux, with X11 or XWayland. The current build uses the X11 backend; a Wayland session works
  through XWayland. Windows and macOS are untested.
- Football Manager 26 or 27 saves. Saves from a build with no registered layout still open; the
  app says so and borrows the nearest layout (see *Limits*).
- About 400 MB of disk per imported snapshot, and a few GB to build from source.

## Install

### From a release

Download the tarball for your architecture from the
[releases page](https://github.com/27mfp/fm-scoutr/releases), then:

```sh
tar xzf fm-scoutr-*.tar.gz
cd fm-scoutr-*/
sudo install -m0755 fm-scoutr fm /usr/local/bin/
mkdir -p ~/.local/share/applications ~/.local/share/icons/hicolor/scalable/apps
install -m0644 fm-scoutr.desktop ~/.local/share/applications/
install -m0644 fm-scoutr.svg ~/.local/share/icons/hicolor/scalable/apps/
```

`fm-scoutr` opens Scoutr. `fm` is the CLI. Both use the same readers.

### From source

Rust 1.99 (pinned in `rust-toolchain.toml`), plus the X11 development headers:

```sh
git clone https://github.com/27mfp/fm-scoutr
cd fm-scoutr
cargo build --release -p fm-app -p fm-cli
./tools/install-app.sh          # binary, .desktop entry and icon, in one command
```

Building the window needs a few GB of RAM: `gpui` in release with LTO is the heaviest part. On a
small machine, `CARGO_BUILD_JOBS=3 cargo build --release -p fm-app` trades time for headroom.

### Upgrading

Scoutr uses `~/.local/share/fm-scoutr/` by default for its catalog, CSV exports and backups.
It can open existing data in `~/.local/share/fm-scout/` in place. To adopt the new path,
close the app and rename the old data directory if the new one does not already exist.
If you use `XDG_DATA_HOME`, look there for both directories.

## Quick start

1. Launch **Scoutr**. It scans the usual save folders — the live snapshot folder, the
   `Sports Interactive` folder in a Proton prefix, and `<scout>/../saves` — and lists what it
   finds, grouped by the career named inside the save.
2. Select a save and press **Import**. This appends a snapshot to the catalog and reports each of
   the 32 tables as it lands. Importing is what makes the Players, Clubs, Staff, Compare and
   Tables tabs work, because they read the catalog rather than the file.
3. Walk the tabs with `Alt+1` … `Alt+7`.
4. When the game writes a new save, the row says the file is newer than its snapshot; import again
   and use **Compare** to see what moved.

Command-line equivalents:

```sh
fm info  "~/Games/FM27-test/saves/Miguel Paulo - Benfica.fm"
fm table "…/Benfica.fm" players --json --limit 5
fm import "…/Benfica.fm" ~/.local/share/fm-scoutr/catalog.sqlite3
fm compare ~/.local/share/fm-scoutr/catalog.sqlite3 1 2
```

## Limits worth knowing before you rely on it

- **Edits are narrow on purpose.** `fm patch` writes a player's current ability, potential ability
  and attributes — fixed-width fields inside one section. Names, contracts and transfers change the
  length of a section and are not supported yet. The window has no edit surface at all.
- **Unregistered builds borrow a layout.** A save from a game build this version has no layout for
  still opens; every command says so on stderr, and tables that decode differently are reported
  rather than guessed at. On this author's machine all saves are in that state (`27.0.0+2493426`
  against a registered `27.0.0+2486695`).
- **No save is a supported input format for anything else.** Nothing here is official, and a save
  written by this tool is written by an unofficial editor.

## Documentation

| File | What is in it |
|---|---|
| [`docs/TABLES.md`](docs/TABLES.md) | Every table, its key, and what is decoded from it |
| [`docs/VERIFICATION.md`](docs/VERIFICATION.md) | How the readers are checked against the reference, table by table |
| [`docs/DESIGN.md`](docs/DESIGN.md) | The measurements that decided the design, and the platform workaround |
| [`docs/APP.md`](docs/APP.md) | The window in detail: state, workers, filtering, rendering |
| [`docs/DEVELOPING.md`](docs/DEVELOPING.md) | Building, testing, the environment variables, where saves live |
| [`docs/ROADMAP.md`](docs/ROADMAP.md) | What is done and what is next |

## Development

```sh
cargo test --release            # 422 tests: the window, the CLI, the readers, the store
cargo clippy --all-targets -p fm-core -p fm-store -p fm-cli
```

The full suite needs no game and no save. The differential harnesses do:

```sh
python3 tools/differential_tables.py --table clubs <save>
```

They compare this reader against `fmsave`, field by field, and need a Python virtualenv with
`fmsave` installed (`FM27_SCOUT_VENV`). See [`docs/DEVELOPING.md`](docs/DEVELOPING.md).

## License

MIT. See [LICENSE](LICENSE).

Not affiliated with Sports Interactive or Sega. Football Manager is their trademark. This project
ships no game data and no save files.
