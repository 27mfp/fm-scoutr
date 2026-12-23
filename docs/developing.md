# Developing

## What the repository carries

The repository contains everything that is not machine-specific: the vendored `xattr` patch
(`vendor/xattr`, wired by `[patch.crates-io]` in the workspace `Cargo.toml`), the generated
`layouts.rs`, and every test. The two things that live outside it — the `fmsave` virtualenv and
the real saves — each have an override, and `cargo build`/`cargo test` need neither.

## Environment variables

The `FM_SCOUTR_*` settings also accept their previous `FM_SCOUT_*` names as fallbacks.

| Variable | What it changes | Default |
|---|---|---|
| `FM27_SCOUT_VENV` | Python executable for the `fmsave` virtualenv (used by the differential harnesses and layout generator) | — |
| `FM_SCOUTR_CATALOG` | the app's catalog | `$XDG_DATA_HOME/fm-scoutr/catalog.sqlite3` |
| `FM_SCOUTR_SAVES` | replace the save search with a `PATH`-separated list of directories | the probed roots below |
| `FM_SCOUTR_GRAPHICS` | graphics folders, separated by `:` | the game's and the user's graphics folders |
| `FM_SCOUTR_NATIONS` | a `database_id,name` CSV that overrides or extends built-in nation names | `nations.csv` in the app's data folder when present |
| `FM_SCOUTR_NAMES` | a `database_id,name` CSV for competition names | `names.csv` in the app's data folder |
| `FM_SCOUTR_BACKUPS` | where backup folders live | `$XDG_DATA_HOME/fm-scoutr/backups` |
| `FM_BRIDGE_ADDR` | the bridge address used by the Rust client. The app can override it in Settings. | `127.0.0.1:27127` |
| `FM_BRIDGE_PORT` | the listener port read by FmAgent in the game's environment | `27127` |
| `FM_AGENT_SKIP_INTRO` | skip startup videos with `1` or `true` | off by default |
| `FM_UI_DRIVER` | path to `desktop/linux_ui.py` | the checkout's copy |
| `FM_UI_PYTHON` | interpreter that runs the driver | `/usr/bin/python3` |
| `FM_GAME_DIR` | the game install, for the plugin build and `fm-mcp setup`/`doctor` | the folder Steam's app manifest names |
| `FM_STEAM_APP_ID` | the Steam app `fm-mcp setup`/`doctor` look for | `4530370` |
| `STEAM_DIR` | a Steam root the usual places miss | `~/.local/share/Steam`, `~/.steam/steam`, Flatpak Steam, and Windows `Program Files (x86)\Steam` / Steam registry |
| `USERPROFILE` | Windows home folder, probed by `fm-core` save discovery (`Documents`, `OneDrive/Documents`) and `fm-mcp setup` | unset on Linux; set by Windows |
| `FM_REA_DIR` | cache directory for `tools/rea/` IL2CPP evidence and pickle index | `/tmp/fm-rea` |

The app uses `fm-scoutr/` under the XDG data and config directories. The local artwork cache
uses `${XDG_CACHE_HOME:-$HOME/.cache}/fm-scoutr/thumbs/`. The launcher installer honours
`XDG_BIN_HOME` and defaults to `~/.local/bin`.

## Save roots

The app, MCP server, and both differential harnesses share one search order (`crates/fm-core/src/saves.rs`
and `tools/harness/save_search.py`): Proton prefixes across the primary Steam roots and any secondary
libraries in `steamapps/libraryfolders.vdf` (`Documents/Sports Interactive/<version>/{games, cloud/games}`
and `AppData/Local/Sports Interactive/<version>/cloud/games`), plain Wine prefixes (`~/.wine`),
native Linux (`~/Documents/Sports Interactive`, `~/.local/share/Sports Interactive` and
`$XDG_DATA_HOME/Sports Interactive`), macOS (`~/Documents/Sports Interactive` and
`~/Library/Application Support/Sports Interactive`), and Windows (`$USERPROFILE/Documents`,
`OneDrive/Documents`, and `$USERPROFILE/AppData/Local/Sports Interactive/<version>/cloud/games`),
walked four folders deep. The game defaults to Steam Cloud, so a save is often under `cloud/games`
inside `AppData/Local` rather than under `Documents/`. Set `FM_SCOUTR_SAVES` to replace discovery
with an explicit `PATH`-separated list of directories.

## Build, test and lint

For the full local checks, use the format, test, binary build and lint commands from
[`.github/workflows/ci.yml`](../.github/workflows/ci.yml). Rust is pinned in
[`rust-toolchain.toml`](../rust-toolchain.toml).

The suite needs no game, no save and no display. Building `fm-app` needs the X11 development
headers (`libxcb*`, `libxkbcommon*`, `libXau`, `libXdmcp`, `libx11-xcb`); its own tests mount a
`test-support` window with nothing behind it, so they run headlessly. `gpui` in release with LTO is
the heaviest build in the workspace: on a small machine, `CARGO_BUILD_JOBS=3` trades time for
headroom.

GPUI is built with its Wayland and X11 backends. The MCP and CLI binaries can be built
on their own without the app's X11 headers. The stdio integration tests run the actual
MCP binary against both protocol revisions without launching the game.

The Tauri v2 window (`fm-desktop`) needs its own headers — GTK 3, WebKitGTK 4.1, libsoup 3 and
JavaScriptCore — and embeds `ui/dist` at compile time, a directory the repository does not carry.
The frontend in `ui/` is built with Bun and has to be built before anything that compiles that
crate, its tests included; the commands and the UI's own checks are the ones in
[`.github/workflows/ci.yml`](../.github/workflows/ci.yml). `cargo build --no-default-features
-p fm-desktop` skips the embedded assets and points the window at Vite's dev server instead.

## The differential harnesses

These need the `fmsave` virtualenv and the real saves:

```sh
python3 tools/harness/differential_tables.py --table clubs <save>
python3 tools/gen/gen_layouts.py --check    # the committed layouts.rs matches its generator
python3 tools/gen/gen_layouts.py --verify   # and every constant matches its fmsave object
```

`--check` needs `rustfmt`, because the generated file is formatted the same way `cargo fmt` does;
without that, the two gates would disagree on every run.

They compare this reader against `fmsave` field by field. Without them the crate is complete, just
unverified on that machine.

A build `fmsave` has not released yet is measured from a save of it and registered in
`tools/gen/layouts/`: one module per build, naming its `BUILD`, `KNOWN_BUILDS` and `LAYOUTS` and
importing its base layouts from the reference module it was fitted against. Both the generator and
the harness register those modules before opening a save, so the newest build decodes and can be
compared without patching the virtualenv. `27.1.1+2511875` is registered there; its one measured
difference from 27.0.0 is the club row's finance block, five bytes longer.

## The plugin

The C# bridge host needs a .NET SDK targeting .NET 6, BepInEx and the interop assemblies
generated on first launch. Set `DOTNET_ROOT` if needed for a private SDK installation:

```sh
FM_GAME_DIR="$HOME/.local/share/Steam/steamapps/common/Football Manager 27" \
  ./plugin/build.sh
```

`fm-mcp setup` can also install a prebuilt `plugin/dist/FmAgent.dll` (and optional `FmAgent.build`
sidecar recording the Steam `buildid` it was built against) without a .NET SDK on the target
machine. Two marker files placed beside `FmAgent.dll` inside `BepInEx/plugins/FmAgent/` toggle
plugin startup behaviour without touching game files:

- `off` — disables the bridge completely on launch.
- `skip-intro` — enables the opt-in startup intro skip (equivalent to `FM_AGENT_SKIP_INTRO=1`).

`docs/game/README.md` covers deploying it and the game's launch options; `tools/rea/` holds the
queries over the game's IL2CPP metadata.

## On this machine

Host state, not part of the build and not expected to be true elsewhere:

- **Steam app 4530370**, "Football Manager 27".
- The game is installed by Steam in `~/.local/share/Steam/steamapps/common/Football Manager 27`
  and runs under Proton, with BepInEx 6.0.0-be.793 (IL2CPP) unpacked into that folder and the
  plugin in `BepInEx/plugins/FmAgent/`. Live tests run it in an isolated session.
- Live evidence covers Portuguese and English clients. Some paths still rely on labels or
  locale-formatted values, so check the scope of each proof in the [coverage checklist](progress.md).
- Player data, graphics and editor data:
  `~/.local/share/Steam/steamapps/compatdata/4530370/pfx/drive_c/users/steamuser/Documents/Sports Interactive/Football Manager 27/`
- Saves: the careers in the Proton prefix's Steam Cloud folder
  (`AppData/Local/Sports Interactive/Football Manager 27/cloud/games`), local saves under
  `Documents/Sports Interactive/Football Manager 27/games/`, and the game's own
  `last save overwrite backup.fm`. Use `FM_SCOUTR_SAVES` to point at any extra save folders.
