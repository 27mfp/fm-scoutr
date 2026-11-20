# fm-scout

A desktop app for reading and managing Football Manager saves, written in Rust.

This file records what was measured on this machine, the decisions those measurements
forced, and what is built so far. It is the project's only design note; keep it current
rather than adding a second one.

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

1. **Container work is not the cost.** All 451 MB of decompressed sections come out in about
   half a second. Everything slow is Python record decoding.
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

- **Parser: native Rust, ported in tiers.** `fmsave` stays the oracle, never a runtime
  dependency. Every table reports whether it is native or still on the fallback path, so the
  app never silently presents a slower or partial answer as a complete one.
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
  validates every entry's frame bounds and declared size, and decompresses named sections or
  section heads. Decompression is bounded relative to the compressed size, so a damaged or
  crafted entry cannot ask for unbounded memory.
- `info.rs` — game, build, build number, database version, in-game date and time slot, and
  every section's schema number.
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
fm players <save.fm> --json [--limit N]
fm perf <save.fm>
```

`tools/differential.py` — compares the Rust reader against `fmsave` on real saves: the save
identity, every directory entry and frame bound, every section schema, and the sha256 of every
decompressed section.

`tools/differential_tables.py` — the gate for ported tables. Compares one table row by row
against `fmsave`, joined on `uid` then `id` then whole content, reporting the first differing
field paths rather than two dumps. `--only-fields` narrows the comparison to a port's current
scope and prints how many fields were left out, so a half-finished decoder reads as partial
coverage rather than as a pass. The join key always survives selection; without it a single
wrong value degrades into an unrelated row appearing and disappearing.

## Verification

```
cargo test --release
python3 tools/gen_layouts.py --verify
python3 tools/differential.py --discover
python3 tools/differential_tables.py --table players --only-fields uid --save <save> --self-check
```

Last run: 8 unit tests pass; **88 of 88 differential checks agree with `fmsave` across all 8
saves on this machine**, including the sha256 of all 80 decompressed sections of the live save.

### Players (ported)

`crates/fm-core/src/scan.rs` locates name pools and player records; `players.rs` decodes them.

```
python3 tools/differential_tables.py --table players $(cat in_scope_fields) <save>
  ok players (77205 rows, 12442024 fields, 0 mismatches)
  not compared: 5595970 fields outside --only-fields
```

Verified on two saves (77,205 and 74,822 rows; 12.4M and 12.05M fields, 0 mismatches), with
`cargo test --release` at 27 tests and zero build warnings. All 19 out-of-scope keys are
**absent** from the output rather than null, so a partial decoder cannot be mistaken for one
that found an empty value.

| Step | Python | Rust |
|---|---|---|
| Locate 77,205 records | — | 157 ms |
| Decode every field | 11.5 s (locate + decode) | 156 ms |
| Full `players` export (208 MB JSON) | 17.8 s | 1.05 s |

Scan and decode are ~36× the reference. Four full-section passes dominate what is left: the
name-pool signature scan, the marker scan over all 232 MB, and the two per-record window
scans. A merged single-pass variant measured slower from branch pressure and was reverted.


```
fm perf ~/Games/FM27-test/scout/state/current.fm
  open (head)    0.84 ms
  metadata       7.18 ms
  all sections   763.65 ms (430.6 MiB decompressed)
```

## Roadmap

1. **Done** — container, save identity, section digests, differential harness.
2. **Done** — generated layouts, then `players`: record location and the 34 self-contained
   fields, byte-verified against the reference on two saves.
3. **Clubs** — the club index, which unblocks `club_name` on players and nearly every other
   table. Also refactor the CLI to a table registry (`fm table <name>`) so later readers plug
   in without every parallel port editing the same dispatch.
4. **Remaining hot readers** — stadiums, contract chain, staff, injuries, season history,
   season stats, match stats. Together they are the rest of the measured 35.3 s.
5. **Store** — SQLite with a real schema per table, WAL, and FTS5 for names, replacing the
   4.2 GB flattened key/value catalog. Ingest reports progress per table instead of blocking.
6. **App** — GPUI shell with the virtualized players table, filters and CSV export, reading
   the store. Rows appear as soon as `players` lands, not after every table does.
7. **Save management** — discover saves across the Proton prefix and the QEMU image, show
   in-game date and build, back up, restore, and diff two snapshots. Writes need an explicit
   decision first: today's acquisition path is deliberately read-only.
8. **Fallback and honesty** — run unported tables through one long-lived `fmsave` process and
   label them in the UI.

Disk is at 96% with about 16 GB free, and a `gpui` build tree is about 2 GB. Retention for
saves and snapshots needs a policy before the app starts copying them.
