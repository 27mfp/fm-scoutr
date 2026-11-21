# fm-scout

A desktop app for reading and managing Football Manager saves, written in Rust.

This file records what was measured on this machine, the decisions those measurements
forced, and what is built so far. It is the project's only design note; keep it current
rather than adding a second one.

## Working on another machine

The repository carries everything that is not machine-specific: the vendored `xattr` patch
(`vendor/xattr`, wired by `[patch.crates-io]` in the workspace `Cargo.toml`), the generated
`layouts.rs`, and every test. Three things live outside it, each with an override:

| what | default | override |
|---|---|---|
| the scout folder: test saves and the `fmsave` venv | `~/Games/FM27-test/scout` | `FM27_SCOUT` |
| that venv's Python | `$FM27_SCOUT/.venv/bin/python` | `FM27_SCOUT_VENV` |
| the app's catalog | `$XDG_DATA_HOME/fm-scout/catalog.sqlite3` | `FM_SCOUT_CATALOG` |

The save roots are the ones the app and both harnesses share (`tools/save_search.py`): the live
snapshot folder, `<scout>/../saves`, and the Proton prefix's `games` folder, four folders deep.

`cargo build` and `cargo test` need none of the three. Only the differential harnesses and
`python3 tools/gen_layouts.py --verify` need `fmsave` and the real saves, and `fm import`/the app
need saves of their own. Without them the crate is complete, just unverified on that machine.

What a machine needs beyond the toolchain is the GUI's own libraries. `target/release/fm` links
only libc, libm and libgcc; `target/release/fm-scout` additionally links `libxcb`,
`libxcb-xkb`, `libxkbcommon`, `libxkbcommon-x11`, `libXau` and `libXdmcp`, and needs a display
to open its window. This build's Linux backend is X11, so it runs under XWayland where a
Wayland session is all that is installed.

## Where Football Manager is on this machine

- **Steam app 4530370**, "Football Manager 27".
- The install folder is a **stub**: `~/.local/share/Steam/steamapps/common/Football Manager 27`
  (584 KB — `shared/data/database/db/2700/lnc` and `baselib_orig.dll`). The game itself runs
  inside the QEMU lab at `~/Games/FM27-test/lab/game-root.ext4`.
- Player data, graphics and editor data:
  `~/.local/share/Steam/steamapps/compatdata/4530370/pfx/drive_c/users/steamuser/Documents/Sports Interactive/Football Manager 27/`
- Saves found on this machine: two in the Proton prefix `games/`, five in
  `~/Games/FM27-test/saves/`, one live snapshot at `~/Games/FM27-test/scout/state/current.fm`,
  and the game's own `last save overwrite backup.fm`.
- Save container magic: `02 01 "fmf." 08 00`, then Zstandard frames, then a trailer directory.

## What was measured, and what it decided

The existing app (`~/Games/FM27-test/scout`, Python + a browser frontend on `fmsave 0.11.0`)
takes about **five to six minutes** per save before new data appears. Its SQLite queries are
already fast (0.01–1.4 s), so the wait is entirely ingest.

| Step | Time |
|---|---|
| Decompress all 80 sections (451 MB out), Python | 0.56 s |
| Decompress the whole save, Rust `zstd` | 0.54 s @ 1,045 MB/s |
| `fmsave export` of one table (`players`, 77,205 rows) | 17.8 s |
| `fmsave export` of **all 32 tables**, one process per table | 265 s |
| All 32 tables, **one** Python process sharing the section cache | 39.5 s |
| Read the save's identity, `fmsave info` | 277 ms |
| Read the save's identity, this crate (`fm info`) | **7 ms** |

Two conclusions, both measured rather than assumed:

1. **Container work is a small part of opening a save.** All 451 MB of decompressed sections
   come out in about half a second. The Python export spends most of its time decoding and
   formatting records.
2. **The existing app pays 6.7× for architecture alone.** Reopening the save once per table
   took 265 s; holding one open takes 39.5 s for the same 32 tables. Seven readers account for
   35.3 of those 39.5 s: `players` 11.5, `stadiums` 7.2, `player_season_history` 4.8,
   `staff` 4.1, `player_season_stats` 4.1, `player_match_stats` 2.0, `injuries` 1.6.

So the plan is a native Rust reader, built from the container up, with `fmsave` kept as the
reference it is compared against. Embedding Python or shelling out to its CLI would keep the
decode cost, which is the whole problem.

The effort lands where the value is: the seven expensive readers are the plain record-array
decoders, while the cheap ones (`competition_rules`, `squad_planner`, `tactics`,
`transfer_windows`) are the ones with awkward logic.

## Decisions

- **Parser: native Rust, ported in tiers.** `fmsave` is used for differential validation.
  The CLI lists native and pending tables separately.
- **UI: GPUI + `gpui-component`.** `gpui 0.2.2` and `gpui-component 0.10` are on crates.io, and
  `gpui-component` ships the virtualized `Table` this data-dense app needs. Rune was the other
  candidate; it has the better renderer and headless verification story but no virtualized
  data table, and at `0.0.1` with no releases it would mean writing that component first.
- **Unregistered builds stay visible.** `current.fm` is FM27 build `27.0.0+2493426`; `fmsave`
  has no layout registered for it and borrows `27.0.0+2486695` by section schema. Anything
  that differs is reported per table, never guessed at.
- **The displayed clock is the save summary's, not `game_info`'s.** `game_info` can retain the
  previous simulation day. Using it alone put four of the eight saves one day out.

## Known workaround

`gpui → gpui_http_client → zed-async-tar → xattr 0.2.3` fails to compile on Linux: `xattr`
unconditionally references `libc::ENOATTR`, which only exists on macOS and BSD. Linux reports a
missing attribute as `ENODATA`. Vendor the crate and patch `src/sys/mod.rs`:

```rust
// Linux reports a missing extended attribute as ENODATA and defines no ENOATTR.
#[cfg(any(target_os = "linux", target_os = "android"))]
const ENOATTR_VALUE: ::libc::c_int = ::libc::ENODATA;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const ENOATTR_VALUE: ::libc::c_int = ::libc::ENOATTR;
```

then use `ENOATTR_VALUE` in place of `::libc::ENOATTR` inside the `platforms!` macro, with
`[patch.crates-io] xattr = { path = "vendor/xattr" }`.

## What is built

`crates/fm-core` — the container layer, layout-free:

- `container.rs` — maps a save read-only, parses the 26-byte header and the trailer directory,
  validates every entry's frame bounds and declared size, and decompresses named sections,
  section heads and unnamed regions. The region reader walks Zstandard frames between directory
  entries and bounds decompression per frame and across the read.
- `info.rs` — game, build, build number, database version, in-game date and time slot, and
  every section's schema number.
- `backup.rs` — byte copies of a save, one folder per save, with the in-game date and a UTC
  stamp in the file name so a listing is a directory read; restoring verifies the copy before
  renaming it into place. Nothing here reads a save's contents beyond its header and clock.
- `rewrite.rs` — the save's write path: unedited frames are copied verbatim, a replaced section
  is recompressed, the trailer directory and the header pointer are rebuilt to match, and the
  output lands by rename. `verify` then compares the written file with its source and allows a
  difference only inside the byte ranges the caller meant to change. The directory turned out to
  list **1384 entries, not the 220 the reader models**: after the root list comes a `rgman` block
  naming 1164 more frames, 22.7 MB the reader reads as one unlisted gap. The writer parses the
  whole payload and patches three `u64`s per entry in place, so a block this reader does not model
  is neither dropped nor reinterpreted, and a no-edit rewrite reproduces the directory byte for
  byte.
- `patch.rs` — the fields a write may touch, at the offset and width the reader decodes them,
  with the value checked against the field's own range.
- `layouts.rs` — **generated, never hand-edited.** `tools/gen_layouts.py` turns `fmsave`'s layout
  dataclasses into Rust constants for FM26 (40 constants) and FM27 (40, of which 21 alias the
  FM26 objects because FM27 re-registers them unchanged). `python3 tools/gen_layouts.py
  --verify` compiles the generated Rust and asserts all 80 constants — 1,904 fields — equal
  their Python source, down to the exact 64-bit float pattern. Byte offsets are data, not
  logic, so transcribing them by hand would be a slow way to introduce silent drift.

`crates/fm-cli` — `fm`, which needs no game install and no Python:

```
fm info <save.fm> [--json]
fm sections <save.fm> [--json] [--all]
fm hashes <save.fm>
fm tables <save.fm>
fm table <save.fm> <name> --json [--limit N] [--names NAMES.csv]
fm players <save.fm> --json [--limit N]
fm perf <save.fm>
```

`--names` takes a two-column `database_id,name` CSV and fills competition names from it, on
`competitions` and on every stage row. No save stores a competition name — the game renders
them from its own installed database — so a name comes from such a map or is null. The map is
keyed on the **editor database** id, never on the save-local competition id, which differs
between saves. `crates/fm-core/src/names.rs` reads the file with the reference's rules: a
header row is skipped, blank lines are skipped, quoted names keep their commas, one id may
repeat under one name but not two, and every error names the file without its folder.

`crates/fm-store` — a SQLite catalog of imported snapshots. Each native table has its own
schema with typed query columns and indexes, plus the complete JSON payload compressed with a
Zstandard dictionary for that table and snapshot. Each import
appends a separate snapshot and commits its metadata, table rows and FTS5 index together.
SQLite WAL lets another connection read previously committed snapshots while an import runs.
Name search matches prefixes and folds accents across players, staff, clubs and stadiums.
The import reuses one read session per save for `game_db`, the club and player data, the stage
and stadium indexes, and the match calendar. Season history and statistics are encoded and
inserted in batches of up to 256 rows. The CLI reports read time (including JSON encoding)
and write time (including Zstandard compression and SQLite).

Schema version 2 adds `competitions` and `stages`, version 3 `affiliates` and
`transfer_windows`, version 4 the `competitions.name` column, and version 5 the columns the
window's club and staff views read (`clubs.short_name`; `staff.age`, `current_ability` and
`potential_ability`). Opening an older catalog
adds what its version lacks in one transaction, so a catalog written by any earlier build keeps
every snapshot it committed and gains the tables the current one reads. `fm import --names`
writes the supplied competition names into that column; without a map it stays null, as the
save's own data is.

Every row's hash is written beside it, and the columns that name a row's identity are declared
in the table's schema. A comparison groups rows by both and compares the two snapshots'
groups as multisets, so a key that repeats is compared rather than rejected, and rows that are
identical count twice. The hash is the first eight bytes of the SHA-256 of the row's JSON —
the compressed payload cannot serve, because each snapshot trains its own Zstandard dictionary
from its own rows and so compresses a byte-identical row differently. `row_hash` was added the
way a table is, without spending a catalog version: a snapshot imported before it existed has
the column empty, and a comparison reports that snapshot as not comparable rather than reading
2.4 GB of payload back to pretend otherwise.

```sh
fm import <save.fm> <catalog.sqlite> [--names NAMES.csv]
fm catalog <catalog.sqlite>
fm catalog-tables <catalog.sqlite> <save-id>
fm catalog-table <catalog.sqlite> <save-id> players --limit 50 --offset 0
fm search <catalog.sqlite> <save-id> "Benfica"
fm compare <catalog.sqlite> <old-id> <new-id> [--table NAME] [--limit N]
fm catalog-prune <catalog.sqlite> [--keep N] [--source SAVE] [--dry-run]
fm backup <save.fm> [--keep N]
fm backups [<save.fm>]
fm restore <backup.fm> <save.fm> [--force]
fm patch <save.fm> --out <new.fm> --set UID.FIELD=VALUE [--set ...] [--dry-run]
```

`fm compare` reads two committed snapshots of one catalog and reports, per table, how many
rows are unchanged, added and removed, and how many keys appeared, went or changed. `--table`
narrows it to one table and lists the keys themselves, named where the table names its rows;
on a changed row it also names the fields that moved, with both values
(`ability.current 111 -> 86`), and decompresses those keys' payloads and no others.
A table whose rows have no identity of their own is compared by row content alone, and says so.
It never reads a save: both sides are what the catalog already holds, so a comparison costs a
few seconds rather than two imports.

`tools/pull-lab-save.py` — **a quirk of this machine only**: the game runs inside the lab's QEMU
guest, so a save written in it lives inside `game-root.ext4` until something takes it out. The
script dumps the newest save with `debugfs` (read-only), refuses while the guest is running unless
given `--force`, verifies the copy opens with `fm info`, and only then puts it in the folder the
window watches — a torn copy is deleted rather than kept. A normal install writes its saves to a
Documents folder, and `saves.rs` now finds those: the platform defaults, every Wine/Proton prefix,
and `FM_SCOUT_SAVES` for anything else.

`tools/save_search.py` — the one walk both harnesses and the window use: the three save roots,
four folders deep, dot-folders skipped, each save listed once. It replaced a top-of-folder
glob, which silently left two saves in `saves/from-prefix/` out of a run that reported itself
complete.

`tools/differential.py` — compares the Rust reader against `fmsave` on real saves: the save
identity, every directory entry and frame bound, every section schema, and the sha256 of every
decompressed section.

`tools/differential_tables.py` — the gate for ported tables. Compares one table row by row
against `fmsave`, joined on `uid` then `id` then whole content, reporting the first differing
field paths rather than two dumps. `--only-fields` narrows the comparison to a port's current
scope and prints how many fields were left out, so a half-finished decoder reads as partial
coverage rather than as a pass. The join key always survives selection; without it a single
wrong value degrades into an unrelated row appearing and disappearing. Use `--ordered` on
large exports with a shared order to compare one pair of rows at a time.

## Verification

```
cargo test --release
python3 tools/gen_layouts.py --verify
python3 tools/differential.py --discover
python3 tools/differential_tables.py --table league-tables --table competition-rules --discover
python3 tools/differential_tables.py --ordered --table players --table player-season-history --save <save>
python3 tools/differential_tables.py --table competitions --table stages --names names.csv --discover
python3 tools/differential_tables.py --discover $(printf -- '--table %s ' \
  affiliates clubs competition-rules competitions facilities finances fixtures injuries \
  injury-types job-vacancies league-tables managed-clubs mentoring nations player-match-stats \
  selections set-pieces sponsorships staff staff-lists stadiums stages tactics training \
  transfer-windows)
```

`--names` hands the same map to both readers, so the name column is checked field by field
against the reference rather than assumed.

A push to `master` runs `.github/workflows/ci.yml`: the three crates that need no display, their
tests and clippy's deny-level lints, then the window's own build on a runner with X11 headers. Two
checks are deliberately not gated: `cargo fmt` (the tree is not rustfmt-formatted, and formatting it
would cost a 300-hunk diff for no behaviour) and the differential harnesses, which need `fmsave`, a
Python venv and the eight saves this machine holds. `rust-toolchain.toml` pins the compiler, so the
lint set the gate runs with is the same one this file's numbers were measured under.

`cargo test --release` covers the comparison without a save: one snapshot against itself, a
changed row and the fields it names, a field only one side holds, a nested value that moved
whole, a key that came or went, a key that only gained a row, identical rows that must count
twice, a table with no key, a table that was never imported, and a snapshot imported before
rows were hashed. The real invariant is the same test at scale: `fm compare <catalog>
1 2` on one save imported twice reports no change on any of the 32 tables.

`cargo test --release` runs the whole suite, and it passes. **88 of 88 container differential
checks agree with `fmsave` across all 8 saves on this machine**, including the SHA-256 hashes of
all 80 decompressed sections of the live save.

The table sweep is complete: **all 32 tables, 252 of 252 comparisons, 0 mismatches** — 25 tables
over the eight saves, `players`, `contracts`, `suspensions` and `player-match-stats` over the
eight, the two season tables over the eight with `--ordered`, and `officials` and `squad-planner`
over the two saves of the build that registers their layout.

### The window, without a display

The window's own tests run on `gpui`'s test platform: the `test-support` feature, a
dev-dependency only (the release build carries none of it), returns a window with no display
behind it. The view mounts in it, `alt-4` travels through the same key bindings `main` installs,
a click lands on a real element's bounds, and the pane reports that it laid out through a debug
selector. Eight of those tests cover all seven tabs — by key and by click — in well under a
second, with no display and no session to disturb.

What it cannot do is look at pixels: the test platform paints into an empty frame, so a visual
regression passes. That is why the comparison pane was also looked at once in the running
window, and why the pane keeps its pure parts — the pair line, the cells, the caps — in
functions the unit tests call directly.

A compositor output of its own was the other candidate and is not needed. Hyprland can add a
virtual monitor with `hyprctl output create headless`, but that monitor joins the running
session, and the dispatchers are reachable only through the live instance; a nested Hyprland
opens a window inside the session, and a second bare-metal instance wants the DRM master the
session already holds. None of the three can assert that an element laid out, and each touches a
desktop somebody is using.

### Table registry

`crates/fm-core/src/tables.rs` owns the list of ported tables. `fm table <save> <name> --json`
reads a ported table. `fm tables <save>` lists all 32 tables and their port status: **all 32 that
`fmsave` exports are decoded natively**, and `NOT_PORTED` is empty rather than deleted, so a
future reference table that gains a reader has a list to leave. Each reader also has a table
schema in the SQLite catalog, which `initialize` applies idempotently on every open for write —
a port adds a table without spending a catalog version, and a catalog written by any earlier
build gains it the next time it is opened.

### Table coverage

`scan.rs` locates name pools and player records. `persons.rs` decodes the person blocks shared
by players and staff. The contract chain reader in `contracts/chain.rs` serves both tables.
`fixtures/` holds calendar framing, result decoding and the shared span pass. The league table
reader uses that pass to check standings blocks, and the competition rules reader links
preambles to the standings that follow them. `stadiums.rs` reuses the calendar and its existing
indexes to derive home clubs from first-team home fixtures.

`stages.rs` owns the stage table walk. The fixture reader and `competitions.rs` share its
index. Competition rows carry both the save's competition ID and, where confirmed, the editor
database ID, and a supplied name map names them from that database ID — a database ID two
competitions claim is left off both of them, because nothing says which one it belongs to.

`tagged.rs` walks the game database's tagged stream, the `<tag><separator><type><value>` records
`transfer_windows.rs` reads. It compares tags as stored rather than decoding them, so a walk
over 232 MB allocates nothing per record, and it stops at the first byte it cannot read instead
of resynchronising: a layout that has moved reads as an empty walk, never as a shorter, quietly
wrong one.

Seven tables are two walks rather than seven: `tactics.rs` builds `tactics`, `set-pieces` and
`selections` from one pass over `tactics_man`, `training.rs` builds `training` and `mentoring`
from one pass over `training_man`, and `staff.rs` builds `staff-lists` from the staff decode it
already does. `ReadSession` caches each of those (`tactics_tables()`, `training()`, `staff()`),
so an import pays for the pass once whichever of the tables it reaches first. The same cache
answers "which club does the manager run": `managed_clubs()` is the reference's one answer, and
the tactics, training and mentoring readers all go through it.

The tactics rows are mostly unlabelled on purpose: a mentality code carries a word only for the
seven confirmed codes, a position bit a label only for the eleven confirmed bits and `unknown`
with the bit number for the rest, roles and the 19 team instructions nothing at all, and setting
units ship as raw three-word values. None of that is completed by guesswork. `officials` and
`squad-planner` are the two tables whose layout exists for one build only: on a build that does
not register it they report **no rows and say why**, where the reference raises
`UnsupportedGameError`, because an import must not be aborted by a table the build cannot read.

`affiliates.rs` is the other small one: `feeder_man` is a header and variable-length groups back
to back, so the walk consumes exactly as many groups as the header claims and **has to end on
the section's last byte**. A header read one byte out claims millions of groups and fails on the
first one it cannot fit. Members are resolved through the club index the `clubs` reader
publishes, with no offset of one, so a stored index no club claims reads as null rather than
naming a neighbouring club.

`clubs.rs` and `staff.rs` are the largest hand-written Rust files, at about 1,550 and 1,444 lines.
The layout generator manages `layouts.rs` as one file.

The following are full-row comparisons on the current save and an older Benfica save. Fixtures,
stadiums, league tables, competition rules, injuries, injury types, player match statistics,
affiliates, transfer windows, job vacancies, managed clubs, staff lists, training, mentoring,
tactics, set pieces and selections have also been compared on all eight discovered FM27 saves —
the last eight with `--ordered` where row order is part of the table — and competitions and
stages with a name map supplied to both readers. `officials` and `squad-planner` were compared on
the two saves of the registered build, the only ones whose layout exists.

```
players  77205 rows, 18037994 fields, 0 mismatches   (current.fm)
players  74822 rows, 17243149 fields, 0 mismatches   (older save)
clubs    34246 rows,   766462 fields, 0 mismatches   (current.fm)
clubs    34245 rows,   766357 fields, 0 mismatches   (older save)
staff    16123 rows,  1607676 fields, 0 mismatches   (current.fm)
staff    17125 rows,  1707497 fields, 0 mismatches   (older save)
stadiums 33528 rows,   706932 fields, 0 mismatches   (current.fm)
stadiums 33496 rows,   704722 fields, 0 mismatches   (older save)
fixtures 97678 rows,  3418730 fields, 0 mismatches   (current.fm)
fixtures 33296 rows,  1165360 fields, 0 mismatches   (older save)
competitions                2322 rows,    13406 fields, 0 mismatches   (current.fm)
stages                      6580 rows,    59220 fields, 0 mismatches   (current.fm)
contracts                  72485 rows,  4151993 fields, 0 mismatches   (current.fm)
suspensions                  778 rows,     8558 fields, 0 mismatches   (current.fm)
league-tables                464 rows,   441453 fields, 0 mismatches   (current.fm)
competition-rules            583 rows,    43209 fields, 0 mismatches   (current.fm)
injuries                   55991 rows,  1007838 fields, 0 mismatches   (current.fm)
injury-types                  93 rows,      372 fields, 0 mismatches   (current.fm)
player-match-stats         16465 rows,   378695 fields, 0 mismatches   (current.fm)
player-season-stats       262223 rows, 29368976 fields, 0 mismatches   (current.fm)
player-season-history     351589 rows, 40081146 fields, 0 mismatches   (current.fm)
affiliates                   168 rows,      813 fields, 0 mismatches   (current.fm)
affiliates                   168 rows,      813 fields, 0 mismatches   (Chelsea.fm)
transfer-windows              54 rows,      432 fields, 0 mismatches   (current.fm)
transfer-windows              54 rows,      432 fields, 0 mismatches   (Chelsea.fm)
competitions (name map)     2322 rows,    13406 fields, 0 mismatches   (current.fm)
stages (name map)           6580 rows,    59220 fields, 0 mismatches   (current.fm)
job-vacancies                246 rows,     3198 fields, 0 mismatches   (current.fm)
managed-clubs                  1 row,         8 fields, 0 mismatches   (current.fm)
staff-lists                 2397 rows,    30189 fields, 0 mismatches   (current.fm)
training                       5 rows,    14662 fields, 0 mismatches   (current.fm)
mentoring                      0 rows,        0 fields, 0 mismatches   (current.fm)
tactics                        5 rows,     2430 fields, 0 mismatches   (current.fm)
set-pieces                   100 rows,      600 fields, 0 mismatches   (current.fm)
selections                    26 rows,      208 fields, 0 mismatches   (current.fm)
officials                    920 rows,     2760 fields, 0 mismatches   (registered build)
squad-planner                 81 rows,      662 fields, 0 mismatches   (registered build)
```

The player export includes contracts, loans and pending suspensions. Match statistics cover
the histories retained by the save. Season history keeps imported detail and raw season and
competition references as stored. Competition ids on standings and rules come from the
fixture calendar and the position of rules blocks in the save.

| Step | Python | Rust |
|---|---|---|
| Locate 77,205 records | — | 157–173 ms |
| Club index (34,246 clubs) | 1.78 s | 51–55 ms |
| Decode players, including contracts and loans | 9.9 s (index cached) | 407 ms |
| Full `stadiums` export (33,528 rows) | 9.33 s | 1.41 s |
| `fixtures` read (97,678 rows) | 8.75 s | 678 ms (1.43 s with JSONL) |
| `staff` read (16,123 rows) | 4.01 s (index warm) | 1.34 s |
| Full `players` export | 17.8 s | 2.05 s |
| Full `clubs` export (15 MB JSON) | 1.78 s | 0.39 s |
| Full `player-season-stats` export | — | 4.40 s |
| Full `player-season-history` export | — | 5.90 s |

Staff contract discovery walks 478,297 candidate hits. The complete catalog import spends
more time encoding and writing season history and season statistics.

Four full-section passes dominate what is left: the name-pool signature scan, the marker scan
over all 232 MB, and the two per-record window scans. A merged single-pass variant measured
slower from branch pressure and was reverted.


```
fm perf ~/Games/FM27-test/scout/state/current.fm
  open (head)    0.84 ms
  metadata       7.18 ms
  all sections   763.65 ms (430.6 MiB decompressed)
```

A paired test on `current.fm` imported the same tables into two fresh catalogs with the
shared reader. The batched writer reduced peak RSS from 1,453 to 905 MiB. Later imports take
about 29 s wall time, and the source SHA-256 is unchanged afterwards.

### Projecting columns from decoded values

The store used to bind each row's JSON once per projected column through
`json_extract(?5, …)`. It now takes the column values the readers already hold, so the JSON
stays only as the archive payload. Measured on `current.fm`:

| | before | after |
|---|---|---|
| import wall time | 33 s | **29 s** |
| player-season-history | 12.42 s (8.53 write) | **10.32 s (5.96 write)** |
| player-season-stats | 7.40 s (4.83 write) | **7.18 s (3.84 write)** |
| players | 3.87 s (3.07 write) | **2.67 s (1.84 write)** |
| compressed payload (2,412 MB of JSON) | 484 MB | **376 MB** |
| catalog file on disk | — | **485 MiB** at 20 tables, **509 MB** at 22 (indexes and FTS included) |
| payload compression | 5.0× | **6.4×** |

The catalog shrank because the JSON text is no longer pushed through SQLite as an insert
parameter for every column. Row fidelity holds: 200 sampled `players` rows read back from the
catalog are byte-identical to the rows read straight from the save.

A full import of `current.fm` with all 32 tables measures **40.5 s** wall time and writes a
**511 MB (487 MiB) catalog**. The two walks the later tables share are the largest of them:
`tactics` costs ~1.0 s of the walk for three tables (the reference spends 24.5 s on the same
read), and `training` ~1.0 s, almost all of it the shared managed-club, club and player reads
rather than the section itself.

Reading is now the larger half of the remaining cost, so the next lever is emitting the
archive payload without building it as JSON text first.

### Comparing two snapshots

A comparison never reads a save: it compares what two snapshots already hold. Three snapshots
were imported into one catalog to measure it — `current.fm` twice, and
`Carlos Silva - Benfica-before-namefix.fm`, which is two seasons earlier.

| comparison | wall time | result |
|---|---|---|
| `current.fm` against itself | 4.7–5.1 s | all 32 tables, **0 rows and 0 keys changed** |
| two seasons apart | 3.6 s | every table's `unchanged + removed` equals its old row count, and `unchanged + added` its new one |

The first is the invariant a hash has to keep: the same save imported twice is the same save.
The second checks the arithmetic of the multiset comparison itself: no row may be counted
twice, and no row may be lost between the two counts, on any table. One older save measures
10.1 s to import, so a comparison is cheaper than a third of an import and can be run freely.

A changed key is not left as a bare count. The payloads of the changed keys — and only those —
are decompressed and walked field by field, so the list says what moved: two seasons apart, the
first three changed players name 50, 59 and 55 fields each, from `ability.current` 111 -> 86 to
an attribute that moved by one. An array is compared as one value, because a field list is not a
tree and no path descends into one, and a row whose JSON does not parse keeps the hash's answer
without a field list rather than claiming the rows match.

Two things the output does not claim. A player row is compared whole, so an attribute that
moved makes it a changed row — two seasons apart, no player row of 74,822 is byte-identical.
And `keys_changed` counts a key that still exists with different rows, which is why it can be
smaller than the added and removed rows of the same table: one changed player is one key and
two rows.

### Editing a save

Every reader here is one-way, so the write path began with deciding what a write may touch at
all. A field is writable only where the layout gives its byte offset, the reader gives its width
and encoding, and the value fits that width: a player's current and potential ability (two bytes
each at the record's first offsets) and the fifty-four attributes (one byte each, written and
shown in the levels a profile shows — 1 to 20 — through one scale the reader and the writer
share). Nothing variable-length is writable, because a name or a contract moves every following
byte of a 232 MB section, and a writer that does that without the game to check against corrupts
saves quietly.

```sh
fm patch <save.fm> --out <new.fm> --set 12306.ability.current=150 \
    --set 12306.attribute.acceleration=20 [--dry-run]
```

The command writes into a copy — never over its own source — and proves the write four ways
before it exits: the value read before and after, the byte range in `game_db` it touched,
`rewrite::verify` showing every other section byte-identical to the source, and the field read
back through the reader that decoded it. It refuses a value outside the field's range, an unknown
field or uid, and a run where every value already holds what was asked for.

Measured on `current.fm` (160 MB): a three-field patch takes **3.1 s** — 0.6 s to rewrite the
section, 1.3 s to verify, 0.6 s to read back — and writes a 162 MB save, because a section
recompressed at Zstandard level 1 is 2 MB larger than the game's own compression. `fm hashes`
agrees with the verifier: of the save's 80 sections, exactly one differs.

And the game loads it. A save carrying five written attributes for one player — Prestianni's
acceleration, pace, stamina, strength and agility at 20, where the save it came from holds 16,
13, 14, 11 and 17 — was loaded in the game's own lab guest, in FM27 build 27.0.0+2493426 at 25
July 2028. His profile shows 20 for each of the five, with the attributes beside them untouched
(`Balance 16`, `Jumping Reach 3`), so the change reached the game as the change and nothing else
moved. The screenshot is `~/Games/FM27-test/lab/patched-save-loaded-in-game.png` on this machine.
That settles the one question the structural checks could not answer: a rewritten save is not
merely readable, it is a save the game plays.

### Retention

Two things grow without a bound: the catalog and the save files themselves. Both have a policy
rather than a promise.

**Snapshots.** `fm catalog-prune <catalog> [--keep N] [--source SAVE] [--dry-run]` keeps the
newest N (3 by default) snapshots of each imported save, deletes the rest in one transaction,
and vacuums the file — deleting rows from SQLite frees pages inside the file, not space on the
disk. It refuses `--keep 0`, and `--dry-run` says what it would delete without touching it. A
prune is never a side effect of an import: a snapshot a comparison was about to read must not
disappear because the app wrote another one. Measured on the three-snapshot catalog below,
keeping one per save: **1,216,106,496 → 679,161,856 bytes, 537 MB reclaimed in 8.3 s**,
vacuum included.

**Save files.** `fm backup <save> [--keep N]` copies the save into `fm-scout/backups/<save>/`
under a name carrying its own in-game date and a UTC stamp, keeps the newest 5 by default, and
prints every path it evicts; `$FM_SCOUT_BACKUPS` moves the folder. The copy is read back as a
save before it counts, so a torn copy of a save the game was writing is deleted rather than
kept. `fm restore <backup> <save>` refuses a backup that is not a save, a target holding a
different career — the containers' `save_name` decides that — and a target the game has played
*past* the backup, which is the one refusal `--force` overrides. It writes `<save>.restoring`
beside the target, verifies the copy's size and name, then renames it into place, so a failure
part-way leaves the old save whole. The CLI's own promise changed with it: it writes a save only with
`fm restore` and `fm patch`, and always to a file the caller names.

### Where the import time goes

The catalog ingest reports per-table read and write seconds, so the split is measured rather
than estimated. On `current.fm`, 33 s total: **19 s writing, 11 s reading**, and three tables
are 72% of it.

| Table | seconds | read | write | projected columns | JSON per row |
|---|---|---|---|---|---|
| player-season-history | 12.42 | 3.89 | 8.53 | 4 | 3,030 B |
| player-season-stats | 7.40 | 2.58 | 4.83 | 4 | 2,917 B |
| players | 3.87 | 0.80 | 3.07 | 8 | 4,258 B |
| contracts | 1.91 | 0.96 | 0.95 | 4 | 1,142 B |
| fixtures | 1.61 | 0.22 | 1.39 | 5 | 723 B |
| staff | 1.40 | 1.03 | 0.37 | 4 | 1,914 B |
| competition-rules | 1.18 | 1.18 | 0.00 | 1 | 1,293 B |
| clubs | 0.83 | 0.50 | 0.33 | 4 | 435 B |
| remaining 9 tables | 5.4 | | | | |

Summed over all rows the store ingests **2,412 MB of JSON** per import to produce 484 MB of
compressed payload, a 5.0× compression (at the 20-table snapshot measured there; the catalog
file itself also holds the indexes and the FTS table). player-season-history alone is 1,065 MB and player-season-stats
765 MB, so 90% of that JSON comes from two tables whose rows project to four integers each.

`insert_sql` binds each row's JSON once per projected column through `json_extract(?5, …)`.
A benchmark over 20,000 real player-season-history rows reproduced the production cost exactly:

| approach | per row |
|---|---|
| `json_extract` × 4 (today) | 19.3 µs |
| direct value binding | 10.9 µs |
| zstd, dictionary, level 1 | 4.5 µs |

The wrong fix is to parse each row's JSON once in Rust instead: `serde_json` over 2,412 MB
costs about what the extracts cost. The right fix is to project the columns from the values the
readers already hold before they stringify, and keep the JSON only as the archive payload.

## Roadmap

1. **Done** — container, save identity, section digests, differential harness.
2. **Done** — generated layouts, then `players`: record location and 47 of its 54 keys,
   byte-verified against the reference on two saves.
3. **Done** — `clubs`, the club index nearly every later table joins through, and the table
   registry that lets a port add itself without editing the CLI.
4. **Done** — `stadiums`, and `staff` including the contract-chain decode it needed.
5. **Done** — unnamed container regions, `fixtures`, and both stadium home-club keys.
6. **Done** — `contracts`, `suspensions`, and all player contract and loan fields.
7. **Done** — league tables, competition rules, injuries and injury types, season history,
   season stats, and match stats.
8. **Done** — SQLite table schemas, WAL, FTS5 name searches, and per-table import progress.
9. **Done** — shared read session, batched season data, competition and stage metadata.
10. **Done** — `nations`, `facilities`, `sponsorships`, `finances`. 20 of 32 tables.
11. **Done** — bind projected columns from the decoded values instead of parsing each row's
    JSON in SQLite: 33 s → 29 s import, payload 484 → 376 MB.
12. **Done** — GPUI shell with save discovery, import progress and a virtualized players table
    with filters and CSV export, reading committed snapshots.
13. **Done** — `affiliates`, `transfer_windows`, the tagged-stream walk they share, and
    competition names from a supplied `database_id,name` map (22 of 32 tables).
14. **Done** — club and staff views in the window, sharing one virtualized table, with the
    archived-row fallback that lets a migrated catalog show the cells its columns cannot hold.
15. **Done** — the last 10 tables: job vacancies, managed clubs, staff lists, training,
    mentoring, tactics, set pieces, selections, officials and the squad planner. All 32 tables
    `fmsave` exports are now decoded here, and the sweep is 32 of 32 tables compared on all
    eight saves (the two build-scoped ones on the two saves that register their layout).
16. **Save management — compare, back up, restore, prune.** `fm compare` reports what two
    committed snapshots differ by, per table and per field, without reading a save;
    `fm backup` and `fm restore` keep byte copies with a retention policy and refuse to lose
    progress; `fm catalog-prune` bounds the catalog's own growth. The window compares and manages
    saves too, as its fourth and fifth tabs.
17. **Editing — the first writable fields.** `fm patch` writes a player's ability and attributes
    into a copy, verifies every unedited section byte-identical, and reads the value back. **Still
    open:** variable-length edits (names, contracts, transfers between clubs), the other entities
    a save holds, and an edit surface in the window. The game loading a written save is no longer
    an open question: it does.

Disk was at 94% with about 24 GB free when that was measured; it is at 88% with 47 GB free
now, with the `target` tree at 6.0 GB. The catalog's growth is now bounded by the retention
policy above rather than by disk luck: the three snapshots the comparison was measured on are a
1.2 GB catalog, and `fm catalog-prune --keep 1` takes it to 679 MB.

## App

`crates/fm-app` is `fm-scout`, the desktop window:

```sh
cargo run --release -p fm-app      # the binary is target/release/fm-scout
./tools/install-app.sh             # build it and put it in the desktop's launcher
```

`tools/install-app.sh` writes the binary to `~/.local/bin/fm-scout`, a `.desktop` entry and the
icon under `~/.local/share`, and validates the entry, so an update after a build is one command
rather than a sequence to remember. It writes nothing inside the repository.

It lists the saves it finds, recursively, **grouped by the career their container names** — the eight saves on this machine are three careers, and a backup named
for a file rather than a club still joins its career's group. Each row carries two different
facts: the in-game date the save holds, and when the game last wrote the file. Groups and the
saves inside them run newest-written first. Selecting one shows its identity and import state; **Import** appends a
snapshot to `~/.local/share/fm-scout/catalog.sqlite3` and reports each of the 32 ported tables
as it lands. `FM_SCOUT_CATALOG` points the app at a scratch catalog.

Three tables read that snapshot and two further tabs work on the saves themselves, switched by
the tabs above them or by `Alt+1` to `Alt+7`:

- **Players** — virtualized, with an FTS5 name search, club and position filters, a CA/PA range,
  and a CSV export of the filtered rows to `~/.local/share/fm-scout/exports/`. The rows are
  decoded through `fm-store`'s player reader, which resolves each club name once per snapshot.
- **Clubs** — 34,246 rows of name, short name, nation id and reputation, in name order.
- **Staff** — 16,123 rows of name, club, job, age, CA and PA, in name order, with unnamed staff
  last so the first screen is not a run of empty names.

The club and staff views share one virtualized table whose cells are strings from the store, so
a new browsable table is a query and a header list rather than another widget. They filter on
the same search box, scoped to their own FTS5 kind, and export the visible rows the same way.

Measured on this machine: window open in ~110 ms, save list complete in ~190–220 ms (eight
saves, ~10 ms of identity read each), 77,205 players decoded from the catalog in ~0.9 s, 34,246
clubs in 108–116 ms and 16,123 staff in 199 ms, all on a worker thread. A fresh import of
`current.fm` measures **35.3 s** from the CLI, with the app's own import running behind visible
per-table progress instead of blocking the window.

The save list watches the same three folders it read at launch: every three seconds it stamps
each save with its path, size and write time — no container read — and only when that stamp
differs does it pay for the identity read that refills the list. A save written in the game
appears while the window is open, its row says it is newer than the snapshot it was imported as,
and the selection follows its own file rather than shifting to whatever moved into its place.

The identity area says one line about the catalog (`snapshot 2 imported 33 minutes ago`) and, when
it applies, that the file was written after that snapshot was imported — with the import button
that fixes it — which is what a save made in the game between two imports looks like.

Opening the catalog for write at launch is what migrates a catalog written by an older build.
**A migrated catalog has the view columns but not their values**, because the import that wrote
those rows projected fewer columns; the view readers then read the cell back out of the row's
archived JSON, so an upgraded catalog shows real short names, ages and abilities instead of
dashes. A re-import writes the columns and the fallback stops being read.

The two data tables size their text columns from the window's own width and pin the name to the
left, so a narrow window scrolls a table sideways with the row's name still in view, rather than
squeezing a CA column into a sliver. The layout bends rather than truncates where it can: the seven tabs wrap onto a second line in a
narrow window, the sidebar's save rows drop the career name their group already carries
(`before-logos.fm`, not `Carlos Silva - Benfica-before-logos.fm`) and their two dates wrap instead
of being cut, the filter bar wraps, and the squad list keeps the five columns a squad is read for
and drops the value and team columns below 760 px.

Every list can be sorted by clicking a column header — unsorted, ascending, descending, and back
— with numbers compared as numbers, text with its accents folded, and a row with no value always
last in either direction. Machine names are written as words where the window shows them
(`head_physio` reads as *Head Physio*, `player-season-history` as *Player Season History*), while
a value a reader checks against the file keeps the file's own spelling.

**Tables** is the sixth tab (`Alt+6`) and it is the one that reads the save file rather than the
catalog: pick any of the 32 tables and it decodes that table straight out of the save, showing the
first 200 rows, the read's own summary — `77205 rows decoded in 2.20 s; the first 200 of them
kept` — and, for the row clicked, **every field it holds**, in the JSON's order, nested objects
indented a level per depth. That is the answer to "can I see everything": no import, no catalog,
about two seconds for the largest player table and a second or less for most.

The one table that reads slowly is the season history, and the pane gives it a season row: the
save's own in-game year first, then every season the archive holds, then *all seasons* — 2028,
2027, 2026, 2025 on the machine's save, found by a walk that costs ~0.1 s because it is the same
archive decompression a read pays. `player-season-history` narrowed to 2028 reads in 1.3–2.5 s
instead of 5–6 s. The row is drawn for that table alone: `player-season-stats` is the current
season by construction, and the other thirty tables hold no season at all.

It carries a season per row, so it can be narrowed before a line is
built: `fm table <save> player-season-history --season 2028` keeps the save's current season's
15,389 rows and takes **2.5 s instead of 6.3 s**, the walk over the archive still happening but
the lines nobody asked for never being written. `player-season-stats` has no season to narrow —
it is the current season by construction — and the other thirty tables hold none at all, which
the CLI says rather than pretending the flag worked.

The folders it searches are the ones the game writes to, resolved on the machine it runs on:
`FM27_SCOUT` and `FM_SCOUT_SAVES` first when they are set, then **every** Wine/Proton prefix
under the Steam libraries (`.local/share/Steam`, `.steam/steam`, the Flatpak library, `~/.wine`),
then a native Linux or macOS install, then Windows' `Documents` and its OneDrive redirection — the
probing costs about 1 ms, and each root it finds is logged so "it finds nothing" is answerable.
No Steam app id is written down anywhere: the ids differ per version.

**Squad** is the seventh tab (`Alt+7`): the club the save's human manager runs, read out of the
save file — the `managed-clubs` row names it, and `players::read_club` writes that club's rows
instead of all 77,205 — with each player's age, position, ability and value in the list and his
whole row one click below it. On the machine's save the club is SL Benfica and the read is 107
players in 1.9 s, of which 1.2 s is the players decode the Players tab pays anyway; the list
carries its team slot because the club field holds every team it runs, youth and loans included.

**Saves** is the fifth tab (`Alt+5`) and it does what `fm backup`, `fm restore` and
`fm catalog-prune` do, on the save selected in the sidebar: back it up and show every copy with
the date it holds, restore one, or prune the catalog. A copy older than the save asks before it
is put back — the question names both dates, and *Restore anyway* is the `--force` path — and a
refused restore keeps the list it came from. Pruning always shows what it would delete and how
much of the catalog that is, with a dry run beside the button, because the vacuum is the one
action here that cannot be undone. Each of the three runs on a worker thread and disables only
its own buttons.

**Compare** is the fourth tab (`Alt+4`), and it reads what `fm compare` reads: one row per table
either snapshot imported, with the rows and keys unchanged, added, removed and changed, then the
differing keys of the table picked from that list, each changed key naming up to eight of the
fields that moved. Two steppers choose the pair by walking the catalog's snapshots newest first
and never onto the snapshot the other stepper holds; with fewer than two snapshots the tab says
so rather than showing an empty table, and a table whose rows were imported before hashes
existed shows its counts with a note rather than zeroes. The read happens on a worker thread and
the pane keeps what it read, so leaving the tab and coming back costs nothing.

Measured on a scratch catalog holding `current.fm` and a save two seasons earlier: the window
opened in 305 ms, listed its 8 saves in 426 ms, read 77,205 players in 786 ms, and compared the
pair in **5.2 s, reporting 27 tables differ** — the same 27 the CLI counts on that pair. The
pane was checked in the running window, not only compiled: it shows `affiliates 168 168 107 61
61 - - - no row key; compared by row content` and `clubs 34245 34246 20193 14052 14052 1 0
14052`.

The window also names competitions, from the same two-column map `fm import --names` takes:
`$FM_SCOUT_NAMES` for an explicit file, else `names.csv` in the app's data directory. The map is
looked for when an import starts, not when the window opened, so a file dropped in place is used
by the next import; a map that is there but does not read stops the import with its path in the
error, because an import that quietly leaves every competition unnamed is the worse trap. What
the window still does not do is edit a save — that is the next section.

**The stack pair is pinned:** `gpui 0.2.2` with `gpui-component 0.5.1`. `gpui-component 0.10`
resolves `gpui` to the `gpui-pre 0.3.12` line, whose types are unrelated to `gpui 0.2.2`, so
the two stated versions cannot compile together; 0.5.1 is the release that names `gpui 0.2.2`
and carries the same virtualized `Table` and `Input`. `gpui 0.2.2` is also the line that reaches
`xattr`, so the vendored patch above is what makes this pair build on Linux.

The virtualized table needs a pixel-tall parent: a percentage height leaves its uniform list
with no viewport until the next layout, so the players table is given the viewport height less
the fixed header, filter bar and identity above it.
