# Design record

This file holds the measurements behind the design and the one known platform workaround. The
decisions those measurements produced live in [`adr/`](adr/README.md), one file each, with their
consequences. When the two disagree, the ADR is the decision and this file is the evidence.

## What was measured, and what it decided

The existing app (`~/Games/FM27-test/scout`, Python + a browser frontend on `fmsave 0.11.0`)
takes about **five to six minutes** per save before new data appears. Its SQLite queries are
already fast (0.01–1.4 s), so the wait is entirely ingest.

The save's directory lists about 1,384 **entries**; 80 of them are **sections** (the `.dat` and
`.cmt` entries the readers decode), and decompressing all of those produces 451 MB. The two numbers
measure different layers and are not in conflict.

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

Each one has its own file; this list is only the index.

- [ADR 0001](adr/0001-native-rust-save-reader.md) — native Rust readers, ported in tiers, with
  `fmsave` as the differential reference.
- [ADR 0002](adr/0002-gpui-desktop-window.md) — GPUI `0.2.2` + `gpui-component 0.5.1` for the
  window. (Not 0.10: that line resolves `gpui-pre 0.3.12` and cannot compile alongside `gpui
  0.2.2`.)
- [ADR 0003](adr/0003-open-unregistered-builds-on-a-borrowed-layout.md) — unregistered builds open
  on a layout borrowed by section schema, and writes refuse it until acknowledged.
- [ADR 0004](adr/0004-clock-from-the-save-summary.md) — the displayed clock comes from
  `save_game_summary`, not `game_info`.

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
