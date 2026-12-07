# Scoutr

Scoutr is a desktop app, CLI and MCP server for Football Manager. It reads FM26 and FM27 saves
directly, imports snapshots for scouting and comparison, and writes verified copies with
fixed-width player edits. With the FmAgent plugin installed, the desktop app and MCP server can
also manage a live FM27 career.

| Program | Use it to |
|---|---|
| `fm-scoutr` | Browse saves, scout players and staff, compare snapshots, manage backups and control the live game from **Manage** |
| `fm` | Inspect saves, export tables as JSON lines, query the SQLite catalog and apply scripted patches |
| `fm-mcp` | Give an MCP client access to the save reader, live game and Linux desktop fallback over stdio |

The desktop window runs on Linux with Wayland and X11 backends. The live bridge is experimental and tied
to the installed game build. Bridge setup supports Steam on Linux with Proton (including
Flatpak Steam) and native Steam on Windows. The release workflow packages Linux x86_64 binaries.

## Install

Download the Linux x86_64 tarball from [Releases](https://github.com/27mfp/fm-scoutr/releases):

```sh
tar xzf fm-scoutr-*.tar.gz
cd fm-scoutr-*-linux-x86_64
sudo install -m0755 fm-scoutr fm fm-mcp /usr/local/bin/
mkdir -p ~/.local/share/applications ~/.local/share/icons/hicolor/scalable/apps ~/.local/share/licenses/fm-scoutr
install -m0644 fm-scoutr.desktop ~/.local/share/applications/
install -m0644 fm-scoutr.svg ~/.local/share/icons/hicolor/scalable/apps/
install -m0644 LICENSE.lucide ~/.local/share/licenses/fm-scoutr/
```

From source, use the pinned Rust toolchain and the X11 development headers listed in the
[development guide](docs/developing.md#build-test-and-lint):

```sh
git clone https://github.com/27mfp/fm-scoutr
cd fm-scoutr
cargo build --release --locked --bins -p fm-cli -p fm-app -p fm-mcp
```

The binaries are in `target/release/`. To install Scoutr in your desktop launcher from a
checkout, run `./tools/dev/install-app.sh`.

New data defaults to `~/.local/share/fm-scoutr/` and settings to `~/.config/fm-scoutr/`.
Scoutr can still open existing files under `fm-scout/` in those locations. The app respects
the XDG data and config directories.

## Desktop app

1. Launch **Scoutr** and pick a save. The sidebar groups saves by career and shows their
   in-game date and file write time. If the list is empty, use **Choose save folder**. Set
   `FM_SCOUTR_SAVES` to replace the default search directories.
2. Select **Import save** to append a snapshot to the local catalog. **Players**, **Clubs** and
   **Staff** use the imported data. **Squad**, **Tables**, **Fixtures** and the saved-career
   cards in **Home** read the save directly.
3. When the game updates the file, select **Update data** to make a new snapshot. Open
   **Compare** to inspect changes between snapshots.

| View | Shortcut | What you can do |
|---|---|---|
| Players | `Alt+1` | Filter and export players, compare profiles, track progression, keep notes and a shortlist, and stage player edits |
| Clubs | `Alt+2` | Browse profiles with finances, facilities, grounds, affiliations, staff and club notes |
| Staff | `Alt+3` | Search staff and open profiles with contracts, ability and attributes |
| Compare | `Alt+4` | Inspect row and field changes between imported snapshots |
| Saves | `Alt+5` | Back up and restore saves, prune snapshots, open a save in the live game and undo journaled edits |
| Tables | `Alt+6` | Browse decoded tables and select seasons where available |
| Squad | `Alt+7` | Review a club by position, solve a best XI and apply built-in or custom edit presets |
| Manage | `Alt+8` | Run live career and save actions, review previews and inspect structured results |
| Home | `Alt+9` | See the next match, recent results, squad health, finances and live bridge status |
| Fixtures | `Alt+0` | Browse the managed club's schedule and per-player stats for played matches |

Use `Ctrl+K` to search views, loaded profiles and Manage actions. `Ctrl+B` toggles the sidebar.
**Settings** includes English and Portuguese, display preferences, optional automatic imports,
graphics packs and live bridge setup. **Remove** moves the selected `.fm` file to the system
Trash and retains its imported snapshots and backups. An import can take up to about a minute
and use around 400 MB of disk. See the [desktop guide](docs/app.md).

### Play a live career

Open **Settings → Live Game Bridge** to preview or install the plugin and run **Check Bridge Setup
(Doctor)**. Then start Football Manager 27, load a career, and use **Check State** in **Manage**.
**Manage** uses the same tool engine as `fm-mcp` directly from the window. It opens even before
you select a save. Look for **Preview (Dry Run)** and **Apply Now** on actions that write.
Follow the [bridge installation guide](docs/install.md) for the plugin and Steam launch option.

## Command line

```sh
fm info "$HOME/saves/My Career.fm"
fm table "$HOME/saves/My Career.fm" players --json --limit 5
fm import "$HOME/saves/My Career.fm" ./catalog.sqlite
fm catalog ./catalog.sqlite
fm compare ./catalog.sqlite 1 2
```

The compare example uses two snapshot IDs returned by `fm catalog`. `fm help` lists all
commands, including `fm sections`, `fm hashes`, `fm search`, `fm catalog-prune`, `fm backup`,
`fm restore`, `fm patch`, `fm presets`, `fm bulk` and `fm undo`. A table name also works as a
command, so `fm clubs <save> --json` is shorthand for `fm table <save> clubs --json`.

## MCP

Register the `fm-mcp` executable as a **stdio** server with your client. It supports
`2026-07-28` discovery and the `2025-06-18` initialization handshake. Start with
`server_status` to see which backends answer. Use `fm-mcp doctor` in a terminal to diagnose live
setup. See the [MCP guide](docs/mcp.md) and [live capability checklist](docs/progress.md).

| Tools | Requirements |
|---|---|
| `save_*` | A save on disk. Catalog tools take an explicit catalog path. |
| `game_*` | FmAgent running inside FM27. Career actions generally need a loaded career. |
| `desktop_*` | A Hyprland session and the desktop driver from the checkout. See the [desktop fallback setup](docs/game/README.md#desktop-fallback). |

Mutating tools take `apply`, which defaults to `false`. Preview first and supply
`apply: true` to execute. The bridge listens on loopback with no authentication. See
[Security](SECURITY.md) for the local trust boundary.

## Save compatibility and writes

- The reader implements the 32 tables exported by the differential reference. Some tables
  have build-specific layouts. Unregistered builds can open on a borrowed layout, and
  patches for those builds require an explicit override. See the [table reference](docs/tables.md).
- Patches and presets write fixed-width player fields into a new copy. The writer verifies
  unedited sections and reads the new values back before publishing. The app journals edits
  for undo. CLI patches can opt into a journal with `--journal`.
- Backup restore is a separate operation that replaces the selected save after checking
  its career and in-game date. It keeps a copy of the file it replaces. The app requires
  a fresh import before editing a save that has changed on disk.
- Names, contracts and club transfers require variable-length changes to the save. Live
  career actions such as contract negotiations run through the game bridge.

## Development

The [documentation index](docs/README.md) links to the architecture, build instructions,
verification evidence and roadmap. See [Contributing](CONTRIBUTING.md) to submit changes.

## License

MIT. See [LICENSE](LICENSE). The plugin's inbox reader is ported from
[MadDogFG/fm27-assistant-mcp](https://github.com/MadDogFG/fm27-assistant-mcp). The bundled Lucide
icons and other third-party material are documented in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Scoutr is an independent project. Football Manager is a trademark of Sports Interactive and Sega.
