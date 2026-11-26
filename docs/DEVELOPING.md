# Developing

## Working on another machine

The repository carries everything that is not machine-specific: the vendored `xattr` patch
(`vendor/xattr`, wired by `[patch.crates-io]` in the workspace `Cargo.toml`), the generated
`layouts.rs`, and every test. Three things live outside it, each with an override:

| what | default | override |
|---|---|---|
| the scout folder: test saves and the `fmsave` venv | `~/Games/FM27-test/scout` | `FM27_SCOUT` |
| that venv's Python | `$FM27_SCOUT/.venv/bin/python` | `FM27_SCOUT_VENV` |
| the app's catalog | `$XDG_DATA_HOME/fm-scoutr/catalog.sqlite3` | `FM_SCOUTR_CATALOG` |

Scoutr accepts the old `FM_SCOUT_*` settings as fallbacks for the corresponding `FM_SCOUTR_*`
settings.

The save roots are the ones the app and both harnesses share (`tools/save_search.py`): the live
snapshot folder, `<scout>/../saves`, and the Proton prefix's `games` folder, four folders deep.

`cargo build` and `cargo test` need none of the three. Only the differential harnesses and
`python3 tools/gen_layouts.py --verify` need `fmsave` and the real saves, and `fm import`/the app
need saves of their own. Without them the crate is complete, just unverified on that machine.

What a machine needs beyond the toolchain is the GUI's own libraries. `target/release/fm` links
only libc, libm and libgcc; `target/release/fm-scoutr` additionally links `libxcb`,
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
