# Developing

## What the repository carries

The repository contains everything that is not machine-specific: the vendored `xattr` patch
(`vendor/xattr`, wired by `[patch.crates-io]` in the workspace `Cargo.toml`), the generated
`layouts.rs`, and every test. The two things that live outside it — the `fmsave` virtualenv and
the real saves — each have an override, and `cargo build`/`cargo test` need neither.

## Environment variables

One table, one owner. Anything that starts with `FM_SCOUT_` is accepted as a fallback for the
corresponding `FM_SCOUTR_` name.

| Variable | What it changes | Default |
|---|---|---|
| `FM27_SCOUT` | the scout folder: test saves and the `fmsave` venv | `~/Games/FM27-test/scout` |
| `FM27_SCOUT_VENV` | that venv's Python | `$FM27_SCOUT/.venv/bin/python` |
| `FM_SCOUTR_CATALOG` | the app's catalog | `$XDG_DATA_HOME/fm-scoutr/catalog.sqlite3` |
| `FM_SCOUTR_SAVES` | replace the save search with a `PATH`-separated list of directories | the probed roots below |
| `FM_SCOUTR_GRAPHICS` | graphics folders, separated by `:` | the game's and the user's graphics folders |
| `FM_SCOUTR_NATIONS` | a `database_id,name` CSV for nation names, joined through each snapshot's `nations` table | `nations.csv` in the app's data folder |
| `FM_SCOUTR_NAMES` | a `database_id,name` CSV for competition names | `names.csv` in the app's data folder |
| `FM_SCOUTR_BACKUPS` | where backup folders live | `$XDG_DATA_HOME/fm-scoutr/backups` |
| `FM_BRIDGE_ADDR` | the bridge's `host:port` for the Rust MCP client | `127.0.0.1:27127` |
| `FM_BRIDGE_PORT` | the TCP port the `FmAgent` plugin listens on inside the game | `27127` |
| `FM_AGENT_SKIP_INTRO` | opt-in intro/splash skip in `FmAgent` (`1` or `true`; `isolated-session.sh` defaults to `1`) | off (also enabled by a `skip-intro` marker beside `FmAgent.dll`) |
| `FM_UI_DRIVER` | path to `desktop/linux_ui.py` | the checkout's copy |
| `FM_UI_PYTHON` | interpreter that runs the driver | `/usr/bin/python3` |
| `FM_GAME_DIR` | the game install, for the plugin build and `fm-mcp setup`/`doctor` | the folder Steam's app manifest names |
| `FM_STEAM_APP_ID` | the Steam app `fm-mcp setup`/`doctor` and the live scripts look for | `4530370` |
| `STEAM_DIR` | a Steam root the usual places miss | `~/.local/share/Steam`, `~/.steam/steam`, Flatpak Steam, and Windows `Program Files (x86)\Steam` / Steam registry |
| `USERPROFILE` | Windows home folder, probed by `fm-core` save discovery (`Documents`, `OneDrive/Documents`) and `fm-mcp setup` | unset on Linux; set by Windows |
| `FM_LIVE_DIR` | state directory for `tools/live/isolated-session.sh` (`session/mcp-env.sh`, logs) | `$XDG_STATE_HOME/fm-scoutr/live` (`~/.local/state/fm-scoutr/live`) |
| `FM_REA_DIR` | cache directory for `tools/rea/` IL2CPP evidence and pickle index | `/tmp/fm-rea` |

`XDG_DATA_HOME`, `XDG_CONFIG_HOME` and `HOME` are honoured as usual: data goes to
`fm-scoutr/` under the first, settings to `fm-scoutr/` under the second.

## Save roots

The window, CLI and MCP server share one discovery walk in `crates/fm-core/src/saves.rs`:
`FM_SCOUTR_SAVES` if set, otherwise the **live save** (`<scout>/state/current.fm`),
`<scout>/../saves`, Steam Proton prefixes across standard and Flatpak Steam libraries
(`compatdata/*/pfx/...`), `~/.wine`, native Linux/macOS `Documents/Sports Interactive` and
`Library/Application Support/Sports Interactive`, and Windows `$USERPROFILE/Documents` /
`OneDrive/Documents`. The Python harnesses use `tools/harness/save_search.py`. The game defaults to
Steam Cloud, so a save may be under `cloud/games` inside the prefix or `AppData/Local` rather than
under `Documents/`.

## Build, test and lint

`.github/workflows/ci.yml` is the source of truth for what runs and which crates it covers. The
local equivalent is:

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets
cargo test --locked --workspace
```

The suite needs no game, no save and no display. Building `fm-app` needs the X11 development
headers (`libxcb*`, `libxkbcommon*`, `libXau`, `libXdmcp`, `libx11-xcb`); its own tests mount a
`test-support` window with nothing behind it, so they run headlessly. `gpui` in release with LTO is
the heaviest build in the workspace: on a small machine, `CARGO_BUILD_JOBS=3` trades time for
headroom.

`target/release/fm` links only libc, libm and libgcc; `target/release/fm-scoutr` additionally
links `libxcb`, `libxcb-xkb`, `libxkbcommon`, `libxkbcommon-x11`, `libXau` and `libXdmcp`. This
build's Linux backend is X11, so it runs under XWayland where a Wayland session is all that is
installed.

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

The C# bridge host needs a .NET 6 or newer SDK on `PATH` (set `DOTNET_ROOT` too when it is a
private install, e.g. from `dotnet-install.sh`) and the game install. Build with `plugin/build.sh`
(which wraps `dotnet build -c Release -o plugin/dist`):

```sh
FM_GAME_DIR="$HOME/.local/share/Steam/steamapps/common/Football Manager 27" ./plugin/build.sh
```

`fm-mcp setup` can also install a prebuilt `plugin/dist/FmAgent.dll` (and optional `FmAgent.build`
sidecar recording the Steam `buildid` it was built against) without a .NET SDK on the target
machine. Two marker files placed beside `FmAgent.dll` inside `BepInEx/plugins/FmAgent/` toggle
plugin startup behaviour without touching game files:

- `off` — disables the bridge completely on launch.
- `skip-intro` — enables the opt-in startup intro skip (equivalent to `FM_AGENT_SKIP_INTRO=1`).

`docs/game/README.md` covers deploying it and the game's launch options; `tools/live/` holds the
scripts for live tests through MCP and `tools/rea/` the queries over the game's IL2CPP metadata.

## On this machine

Host state, not part of the build and not expected to be true elsewhere:

- **Steam app 4530370**, "Football Manager 27".
- The game is installed by Steam in `~/.local/share/Steam/steamapps/common/Football Manager 27`
  and runs under Proton, with BepInEx 6.0.0-be.793 (IL2CPP) unpacked into that folder and the
  plugin in `BepInEx/plugins/FmAgent/`. Live tests run it in the isolated session that
  `tools/live/isolated-session.sh` starts.
- The game client runs in Portuguese or English (and any language with mapped label IDs /
  `ui_bindings`, ADR 0013); money parsing handles both Portuguese (`1,9M €`, `23,5m € p/s`) and
  English (`€1.9M`, `€23.5K p/w`) formats. Live test runs verify both languages via
  `tools/live/experiment-session.py --language portuguese|english`.
- Player data, graphics and editor data:
  `~/.local/share/Steam/steamapps/compatdata/4530370/pfx/drive_c/users/steamuser/Documents/Sports Interactive/Football Manager 27/`
- Saves: the careers in the Proton prefix's Steam Cloud folder
  (`AppData/Local/Sports Interactive/Football Manager 27/cloud/games`), test copies in
  `~/Games/FM27-test/saves/`, the live save at `~/Games/FM27-test/scout/state/current.fm`, and the game's own
  `last save overwrite backup.fm`.
