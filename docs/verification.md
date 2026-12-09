# Verification

```
cargo test --release
python3 tools/gen/gen_layouts.py --verify
python3 tools/harness/differential.py --discover
python3 tools/harness/differential_tables.py --table league-tables --table competition-rules --discover
python3 tools/harness/differential_tables.py --ordered --table players --table player-season-history --save <save>
python3 tools/harness/differential_tables.py --table competitions --table stages --names names.csv --discover
python3 tools/harness/differential_tables.py --discover $(printf -- '--table %s ' \
  affiliates clubs competition-rules competitions facilities finances fixtures injuries \
  injury-types job-vacancies league-tables managed-clubs mentoring nations player-match-stats \
  selections set-pieces sponsorships staff staff-lists stadiums stages tactics training \
  transfer-windows)
```

`--names` hands the same map to both readers, so the name column is checked field by field
against the reference rather than assumed.

A push to `master` or a pull request that touches Rust runs `.github/workflows/ci.yml`: one job
that checks formatting, tests and builds the whole workspace, and runs clippy's deny-level lints.
The differential harnesses are deliberately not gated: they need `fmsave`, a Python venv and the
eight saves this machine holds. `rust-toolchain.toml` pins the compiler, so the lint set the gate
runs with is the same one this file's numbers were measured under.

`cargo test --release` covers the comparison without a save: one snapshot against itself, a
changed row and the fields it names, a field only one side holds, a nested value that moved
whole, a key that came or went, a key that only gained a row, identical rows that must count
twice, a table with no key, a table that was never imported, and a snapshot imported before
rows were hashed. The real invariant is the same test at scale: `fm compare <catalog>
1 2` on one save imported twice reports no change on any of the 32 tables.

`cargo test --release` runs the whole suite, and it passes. **88 of 88 container differential
checks agree with `fmsave` across all 8 saves on this machine**, including the SHA-256 hashes of
all 80 decompressed sections of the live save. The newest build's career adds **11 of 11** of its
own, and a `--discover` run over every save the search finds agrees **297 of 297** — those eight,
the copies and live snapshots the folders also hold, and that career.

The table sweep is complete: **all 32 tables, 284 of 284 comparisons, 0 mismatches** — 25 tables
over the eight saves, `players`, `contracts`, `suspensions` and `player-match-stats` over the
eight, the two season tables over the eight with `--ordered`, and `officials` and `squad-planner`
over the two saves of the build that registers their layout. The last comparison is the 27.1.1
career the newest build wrote: **32 of 32 tables, 4 673 224 fields, 0 mismatches**, the whole
registry on the build whose club table needed a registration of its own.

### The window, without a display

The window's own tests run on `gpui`'s test platform: the `test-support` feature, a
dev-dependency only (the release build carries none of it), returns a window with no display
behind it. The view mounts in it, `alt-4` travels through the same key bindings `main` installs,
a click lands on a real element's bounds, and the pane reports that it laid out through a debug
selector. The suite checks all ten view shortcuts and exercises the Manage, Home, Fixtures
and Command Palette workflows with synthetic data or test bridges.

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

To reproduce the fixture speed comparison, run the two paths over the same fixture rows. The
benchmark asserts identical results before timing nine samples per path. It includes a club UID
that also appears in every fixture date.

```sh
cargo test --release --locked -p fm-app perf_bench -- --ignored --nocapture --test-threads=1
```

The property tests in `fm-app` exercise selected regressions such as stale pane replies, CSV
escaping and keeping selections by UID. The Hungarian assignment test checks each generated
matrix against brute force. Large integer sort keys have a concrete counterexample to equivalence
with the floating-point sorter. `2^53` and `2^53 + 1` compare equal as `f64`.

The solver checks model picker bounds and termination, the ordering of packed string prefixes,
and the ranks used by stable counting sort. The regular Rust suite also runs the picker and sort
implementations against independent reference behavior.

```sh
uv run tools/harness/prove_app_invariants.py
```

### Table registry

`crates/fm-core/src/tables/mod.rs` owns the list of ported tables. `fm table <save> <name> --json`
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

`fmsave` raises on a `training_man` block whose trailer is not zero, which is every team that has
ever had a mentoring group ([#189](https://github.com/27mfp/fm-scoutr/issues/189)), so those
saves have no reference rows to compare. The reader was checked against groups made in the game
instead: the Arsenal playthrough save of 2026-07-31 reads group 1 with the Saka, Ødegaard and
Dowman the playthrough put in it, `scoutr-dogfood-small-end-2030` reads groups 1 and 2 with two members each, and
`training` and `mentoring` read on all 62 FM27 saves on this machine that open.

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
fm perf current.fm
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
`Miguel Paulo - Benfica-before-namefix.fm`, which is two seasons earlier.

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
each at the record's first offsets), the fifty-four attributes (one byte each, written and shown
in the levels a profile shows — 1 to 20 — through one scale the reader and the writer share),
condition and match sharpness (two bytes on the save's 0-to-10000 scale), transfer value (four
bytes, refusing the zero and placeholder words the reader reports as no value), height (one byte
in centimetres), home/current/world reputation (two bytes each on the same 0-to-10000 scale) and
both foot strengths (one byte each, on the attributes' display scale). Nothing variable-length is
writable, because a name or a contract moves every following byte of a 232 MB section, and a
writer that does that without the game to check against corrupts saves quietly.

```sh
fm patch <save.fm> --out <new.fm> --set 12306.ability.current=150 \
    --set 12306.attribute.acceleration=20 --set 12306.condition=7500 \
    --set 12306.height=190 [--dry-run] [--journal patch.jsonl]
```

The command writes into a copy — never over its own source — and proves the write four ways
before it exits: the value read before and after, the byte range in `game_db` it touched,
`rewrite::verify` showing every other section byte-identical to the source, and the field read
back through the reader that decoded it. It refuses a value outside the field's range, an unknown
field or uid, and a run where every value already holds what was asked for.

A save whose build has no registered layout is refused before any write, naming the save's build
and `info::FM27_REGISTERED_BUILD`/`FM26_REGISTERED_BUILD`; `--allow-borrowed-layout` is the only
way past it. A dry run still reads and reports the edits, and prints the refusal it would hit.
`--journal <path>` writes JSONL only after the save is published: a `patch` header with both
paths, both SHA-256 digests and a UTC stamp, then one `edit` line per `--set` carrying the uid,
field, section, offset, width and the before/after bytes as hex. `fm undo <journal> --out
<new.fm>` reads that file back, refuses when the journaled output's current digest differs, checks
each offset still holds the journaled `after` bytes, writes the `before` bytes into a copy, and
runs the same `rewrite::verify` with only the journaled ranges allowed before reading every
restored value back. It refuses to write over the journaled output, and over the patch's source
unless `--force` is passed. A journal is written atomically (a temporary file beside it, then a
rename).

The bulk path was checked the same way on a real save: a preset applied through
`fm_core::patch::apply_preset` to a `/tmp` copy of `Miguel Paulo - Inter Miami.fm`, then undone
through the journal, matched **75 of 75** section hashes against the source at each step. The
window drives the same two functions, so the CLI check covers the window's write path too.

Measured on `current.fm` (160 MB): a three-field patch takes **3.1 s** — 0.6 s to rewrite the
section, 1.3 s to verify, 0.6 s to read back — and writes a 162 MB save, because a section
recompressed at Zstandard level 1 is 2 MB larger than the game's own compression. `fm hashes`
agrees with the verifier: of the save's 80 sections, exactly one differs.

And the game loads it. A save carrying five written attributes for one player — Prestianni's
acceleration, pace, stamina, strength and agility at 20, where the save it came from holds 16,
13, 14, 11 and 17 — was loaded in FM27 build 27.0.0+2493426 at 25
July 2028. His profile shows 20 for each of the five, with the attributes beside them untouched
(`Balance 16`, `Jumping Reach 3`), so the change reached the game as the change and nothing else
moved.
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

**Save files.** `fm backup <save> [--keep N]` copies the save into `fm-scoutr/backups/<save>/`
under a name carrying its own in-game date and a UTC stamp, keeps the newest 5 by default, and
prints every path it evicts; `$FM_SCOUTR_BACKUPS` moves the folder. The copy is staged in the
backup folder under a `.fm-scoutr-*.staging` name that no listing reads, synced, and read back as a
save of the same size and career, and only then given its backup name, without replacing a file
already there: a taken name moves the stamp on by a millisecond. A torn copy of a save the game was
writing is therefore never listed, and a failed run removes its staging file. `fm restore <backup>
<save>` refuses a backup that is not a save, a target holding a different career — the containers'
`save_name` decides that — and a target the game has played *past* the backup, which is the one
refusal `--force` overrides. It stages the copy beside the target the same way, verifies its size and
name, keeps a backup of the save it replaces, then renames the copy into place, so a failure
part-way leaves the old save whole. The CLI's own promise changed with it: it writes a save only with
`fm restore` and `fm patch`, and always to a file the caller names.

Two advisory locks keep concurrent fm-scoutr commands from interleaving. A backup holds
`.fm-scoutr-backup.lock` in the save's backup folder while it publishes its copy and prunes, so two
backups never prune from a listing the other is changing. A restore holds
`.fm-scoutr-restore.lock` in the target's folder from validating the target to replacing it, so
overlapping restores run one after the other and each keeps the save it actually replaced. The
restore lock is a different file because a restore takes a backup while it holds it. Both are
`flock`-style locks that the commands take on themselves: they do not stop the game or any other
program from writing, and the lock files stay in their folders between runs. A filesystem that
cannot lock makes the command fail instead of going ahead without one.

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
