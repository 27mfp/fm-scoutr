# Scoutr

A desktop app and command-line tool for reading Football Manager saves — and for making a small,
verified set of changes to them.

It reads a save directly, with no game install and no scripting runtime: the container, the 32
tables the game exports, and a window that browses them. Everything it shows comes from the save
in front of you, and every number in it has been checked against a reference implementation field
by field.

It also plays a career: `fm-mcp` is an [MCP](https://modelcontextprotocol.io) server that reads the
save on disk and, through a plugin running inside the game, drives the live game — the inbox,
transfers, tactics, the team selection and matches — for an MCP client such as an AI assistant.

> **Status:** personal project, under active development. The save reader and the window are
> stable and verified; the game bridge is experimental and tracks one game build at a time. The
> GPUI window (`fm-scoutr`) and desktop fallback (`desktop_*`) are Linux only; `fm-mcp`
> (`setup`/`doctor`, `save_*`, `game_*`) and `fm-core` save discovery support both Linux
> (Steam + Proton, including Flatpak Steam) and Windows (native Steam, native ZIP/SHA-256,
> prebuilt `FmAgent.dll`). Expect breaking changes between versions.

## What it does

**Scoutr** (`fm-scoutr`) lists the saves it finds, grouped by career, and browses them through
seven tabs:

| Tab | Key | What it is |
|---|---|---|
| Players | `Alt+1` | Player portraits, club crests, click-to-open profiles, side-by-side comparison, staged editing of fixed-width fields, managed-club highlight and filter, name search, club/position/age/wage/contract/value filters, position familiarity, CA/PA range, and CSV export |
| Clubs | `Alt+2` | Club crests, short name, nation and reputation |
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
| `fm patch <save> --out <new> --set UID.FIELD=VALUE [--journal <jsonl>] [--allow-borrowed-layout]` | Write fixed-width player fields into a **copy**, with an optional edit journal |
| `fm presets` | List the built-in squad presets |
| `fm bulk <save> --out <new> --preset NAME --uid UID …` | Apply a preset to named players in a **copy**, journaled and verified |
| `fm undo <journal> --out <new>` | Reverse a journaled patch after checking the output digest |

Any ported table name also works as a command: `fm clubs <save> --json` is `fm table <save> clubs
--json`. `fm help` prints the full usage.

**The MCP server** (`fm-mcp`) exposes 163 tools across four prefixes over stdio:

| Prefix | Count | Backend | Needs |
|---|---:|---|---|
| `game_*` | 127 | the FmAgent plugin inside the running game, over a loopback TCP bridge | the game with the plugin installed |
| `save_*` | 29 | the save reader: squads, tactics, finances, fixtures, rankings, match depth, transfer targets, catalog & patches | a save on disk |
| `desktop_*` | 5 | screenshots and input on the game window, a fallback where no bridge op exists | a Hyprland session (`hyprctl`, `wtype`, `grim`) |
| `server_*` | 2 | server status (`server_status`) and fog-of-war mode (`server_fog_of_war_set`) | nothing |

`fm-mcp` enforces two safety gates in the server itself: a **fog-of-war gate**
(`server_fog_of_war_set`, blocking full-truth `save_*` ability tools when fog is on or unset) and
a **unified write guard** (every `read_only: false` tool defaults to `apply: false` dry-run, batch
writes require `expect` to match `planned_count`, and non-match-day `game_*` writes fail closed
while `is_live_match` is true).

The plugin (`plugin/`) is a BepInEx 6 IL2CPP plugin. Installing it, launching the game and the
live-test rules are in [`docs/game/README.md`](docs/game/README.md); the full live-verified tool
coverage checklist across the eight manager areas, including known gaps, is in [`docs/progress.md`](docs/progress.md).

> **Warning:** the plugin injects code into the game process. That is unsupported by Sports
> Interactive and may break the game's terms of use; use it offline, on careers you can afford to
> lose, and back up your saves first. The bridge listens on `127.0.0.1` only.

## What it never does

This tool is built around one rule: **it does not edit a save in place, ever.**

- `fm patch` writes a **new file** you name, refuses to overwrite an existing one unless you pass
  `--force`, verifies every section it did not edit is byte-identical to the source, and reads the
  value back through the same reader that decoded it — before it reports success. It refuses a
  save whose build has no registered layout unless you pass `--allow-borrowed-layout`, and
  `--journal` records every edit so `fm undo` can reverse it after rechecking the file digest.
- The window's **Edit** and **Squad actions** use the same writer: they create a new `.fm` beside
  the source (never replace it), verify every unedited section, journal the changes and offer an
  undo. A save newer than its imported snapshot must be updated before it can be edited.
- `fm restore` refuses a backup from another career, refuses a save the game has played past
  unless you pass `--force`, and keeps a copy of the save it replaces.
- Nothing is uploaded. There is no telemetry; the only network traffic is `fm-mcp` talking to the
  game's plugin on `127.0.0.1`.
- The app writes its own SQLite catalog under `~/.local/share/fm-scoutr/` and, if you choose a
  graphics folder, one small preference file under `~/.config/fm-scoutr/`.

## Requirements

- **Desktop window (`fm-scoutr`) and `desktop_*`:** Linux, with X11 or XWayland (Wayland sessions
  work through XWayland; `desktop_*` uses Hyprland).
- **MCP server (`fm-mcp`, including `setup` and `doctor`) and CLI (`fm`):** Linux (Steam + Proton,
  including Flatpak Steam) and Windows (native Steam, with native Rust ZIP/SHA-256 and optional
  prebuilt `FmAgent.dll`). macOS is untested.
- Football Manager 26 or 27 saves. Saves from a build with no registered layout still open; the
  app says so and borrows the nearest layout (see *Limits*).
- About 400 MB of disk per imported snapshot, and a few GB to build from source.

## Install

### From a release

Download the tarball for your architecture from the
[releases page](https://github.com/27mfp/fm-scoutr/releases), then:

```sh
tar xzf fm-scoutr-*.tar.gz
cd fm-scoutr-*-linux-x86_64
sudo install -m0755 fm-scoutr fm fm-mcp /usr/local/bin/
mkdir -p ~/.local/share/applications ~/.local/share/icons/hicolor/scalable/apps ~/.local/share/licenses/fm-scoutr
install -m0644 fm-scoutr.desktop ~/.local/share/applications/
install -m0644 fm-scoutr.svg ~/.local/share/icons/hicolor/scalable/apps/
install -m0644 LICENSE.lucide ~/.local/share/licenses/fm-scoutr/
```

`fm-scoutr` opens the window; `fm` is the CLI; `fm-mcp` is the stdio server. All three are the
same build of the same readers. The
release includes `LICENSE.lucide` for the embedded UI icons.

`fm-mcp` is the stdio MCP server: point an MCP client at it and it exposes the same readers, the
game bridge and the desktop fallback as tools. See [`docs/architecture.md`](docs/architecture.md)
for which backend answers which call, and [`docs/install.md`](docs/install.md) for
`fm-mcp setup` and `fm-mcp doctor`, which install and check the game side.

### From source

Rust 1.99 (pinned in `rust-toolchain.toml`), plus the X11 development headers:

```sh
git clone https://github.com/27mfp/fm-scoutr
cd fm-scoutr
cargo build --release -p fm-app -p fm-cli -p fm-mcp
./tools/dev/install-app.sh          # binary, .desktop entry and icon, in one command
```

Building the window needs a few GB of RAM: `gpui` in release with LTO is the heaviest part. On a
small machine, `CARGO_BUILD_JOBS=3 cargo build --release -p fm-app` trades time for headroom.

### Upgrading

Scoutr uses `~/.local/share/fm-scoutr/` by default for its catalog, CSV exports and backups.
It can open existing data in `~/.local/share/fm-scout/` in place. To adopt the new path,
close the app and rename the old data directory if the new one does not already exist.
If you use `XDG_DATA_HOME`, look there for both directories.

## Quick start

1. Launch **Scoutr**. It scans the usual save folders — the folder holding the live save,
   `<scout>/../saves`, `Sports Interactive` inside Steam Proton prefixes (including Flatpak Steam),
   native Linux/macOS `Documents/Sports Interactive`, and Windows `$USERPROFILE/Documents` /
   `OneDrive/Documents` — and lists what it finds, grouped by the career named inside the save.
2. Select a save and press **Import save**. This appends a snapshot to the catalog and reports each of
   the 32 tables as it lands. Importing makes the Players, Clubs, Staff and Compare tabs available;
   the Tables and Squad tabs read the save directly.
3. Walk the tabs with `Alt+1` … `Alt+7`.
4. When the game writes a new save, the row says the file is newer than its snapshot; import again
   and use **Compare** to see what moved.

To remove a save, select it and choose **Remove** beside **Import**, then confirm **Move to Trash**.
This moves only the selected `.fm` file to the operating system's Trash/Recycle Bin (not a
permanent deletion). The app checks that the file has not changed since it was listed, updates the
save list and selection, and reports any filesystem error. Previously imported SQLite snapshots
and any backups are retained; removing a save never silently prunes either.

Use **Settings** at the bottom of the sidebar to change how dates and times appear, choose a
graphics folder or rescan images. Paths and catalog diagnostics are available under
**Show technical details** so they don't clutter the day-to-day interface. Seven views keep their
`Alt+1`–`Alt+7` shortcuts.

In **Players**, Scoutr reads the club your human manager controls from the selected save and
subtly highlights its players (including youth teams) with a tinted row and small marker. The
**My club · On/Off** button toggles this display-only highlight. Membership uses the Football
Manager club ID, not text matching, so sorting, filtering, CSV exports and manually resized
table columns remain unchanged. The control is hidden when no managed club can be identified.

**Click any player** in the Players table to open a dismissible profile drawer with their
portrait, club, age, CA/PA and natural position. The detail navigation separates
**Attributes** (Technical, Mental, Physical, Goalkeeping and Set Pieces), **Info** (biographical
data, eligibility and hidden ratings), **Traits** and **Contract** (terms, clauses, loans and
registration history). **All fields** reveals the complete original archived player record;
**Back** closes the drawer. Dates follow the display preferences. Money uses the display
currency and wage period configured in Settings; the save keeps its raw values.
The profile comes from the currently imported snapshot, not a fresh read of the source `.fm` file.
It uses one indexed catalog lookup and leaves the virtualized table, sorting, filters, scroll
position and manually resized columns intact.

**Advanced filters** sit behind the **Ability filters** and **More filters** buttons. They cover
CA/PA, age, maximum wage, contract end date, maximum transfer value and a minimum position
familiarity that applies with the position filter. **My club only** keeps the human manager's
club, including its youth teams. Wage and value bounds use raw save units so no currency is
guessed.

**Compare players.** In a player profile choose **Compare**, then open another player and choose
**Compare with …**. The read-only overlay shows both identities, age, CA/PA, position, contract,
height, preferred foot and every visible attribute in two labelled columns. **Swap** exchanges
the columns and **Close** returns to the table. A missing rating stays unavailable rather than
being drawn as zero.

**Editing a player.** The profile's **Edit** button opens a staged editor for the fixed-width
values: current/potential ability, the 47 visible attributes, condition, match sharpness, transfer
value, height, reputation and foot strength. Arrows change only the local copy; **Reset** restores
one row and **Preview** lists every original → staged value. **Apply to a copy** writes a new
`.fm` beside the source, plus a JSONL journal under the app's data folder, and never touches the
source. The writer verifies every section it did not edit byte-for-byte and reads every value back
before publishing. The result offers **Undo this edit**, which checks the journaled copy's digest
and writes a restored copy. Editing is refused when the save was written after the imported
snapshot, or when the build has no registered layout until you explicitly acknowledge the warning.

**Squad actions.** The Squad tab applies the built-in presets to the loaded squad: **Match fit**
(condition and sharpness), **Potential at least 170**, **Physical +1** and **Technical +1**. First
team only is the default scope; the toggle includes every team the club runs. A confirmation names
the preset and the number of players before anything is written, and the result has the same
journal and undo path as a single-player edit.

### Date and time preferences

**Settings → Dates & time** offers European (`DD/MM/YYYY`), ISO (`YYYY-MM-DD`), American
(`MM/DD/YYYY`) and written (`D MMM YYYY`) dates; 24-hour or 12-hour (AM/PM) time; optional seconds;
device-local time or UTC for file timestamps; and relative (`2 days ago`) or exact timestamps for
catalog imports. Changes are previewed immediately and saved in
`~/.config/fm-scoutr/display.json` (or `$XDG_CONFIG_HOME/fm-scoutr/display.json`). Defaults are
European dates, 24-hour clock, no seconds, device-local time and relative import times.

These are **display-only preferences**. Dates from Football Manager remain calendar dates rather
than being shifted across time zones; backup filenames, database timestamps, exports, CLI output
and raw JSON/technical table fields retain their original values.

### Appearance, money and automatic imports

**Settings → Appearance & updates** switches between matching the system, light and dark themes,
scales the interface from 75% to 150%, and opts into automatic imports. With automatic imports
on, Scoutr adds a catalog snapshot when the game writes the selected save, so **Compare** gains a
timeline without a manual **Update data** click. Each snapshot can take up to a minute and about
400 MB; the default is off.

**Settings → Money & wages** chooses the display currency, the displayed units per raw save unit
(calibration) and whether wages appear weekly, monthly or yearly. These are display-only: CSV,
backups, the catalog and the save keep their raw numbers. With no currency configured, amounts
say `raw` explicitly.

The button at the top-right of the save sidebar (or `Ctrl+B`) smoothly collapses it to a slim icon
rail in about 200 ms. Expanding it restores your career and save selection, while the table gains
the freed space. In Players, Clubs
and Staff the text columns automatically size to their loaded contents within sensible limits;
drag a column divider to adjust its width, and scroll sideways to see columns that don't fit.

The interface uses [Lucide icons](https://lucide.dev/) bundled into the application (version
`1.81.0`). Their copyright and licensing notices are in
[`crates/fm-app/assets/icons/LICENSE`](crates/fm-app/assets/icons/LICENSE).

### Faces and club logos

Scoutr can display **player portraits and club crests** beside their names in Players, Clubs,
Staff and Squad. The app doesn't download or ship any portraits or club logos. Crests come from
graphics packs installed on your computer (each pack's `config.xml` maps the club ID) and from the
game's own bundles; portraits come from the same sources, looked up by the player's FM person ID,
which the catalog reads from the save. If a picture isn't available, a small badge with the name's
initials appears instead.

The game's own licensed crests and portraits can be indexed too, so no downloaded pack is
required: `tools/gen/import-base-graphics.py` reads them from the installation's AssetBundles with
UnityPy, resolves their names to the save's IDs through the catalog, and writes
`~/.local/share/fm-scoutr/base-graphics/`. Scoutr reads that folder before any pack, so the
official artwork wins where both exist.

Scoutr checks `~/Documents/Sports Interactive/Football Manager 27/graphics` (and FM26), common
Linux/Proton user-data locations and the corresponding macOS directory. If your pack is elsewhere,
point the app at the folder containing your graphics packs:

```sh
FM_SCOUTR_GRAPHICS="$HOME/path/to/Football Manager 27/graphics" fm-scoutr
```

You can specify multiple folders separated by `:` on Linux/macOS. You can also press
**Choose folder** under *Faces & logos* in the app; Scoutr remembers that selection between
sessions in `~/.config/fm-scoutr/graphics-folder` (or `$XDG_CONFIG_HOME/fm-scoutr/graphics-folder`).
After installing or changing a pack, use **Rescan**. Keep a pack's `config.xml` and its images
together. Image loading and indexing happen in the background, so large save tables still scroll
normally.

Command-line equivalents:

```sh
fm info  "~/saves/My Career - Benfica.fm"
fm table "…/Benfica.fm" players --json --limit 5
fm import "…/Benfica.fm" ~/.local/share/fm-scoutr/catalog.sqlite3
fm compare ~/.local/share/fm-scoutr/catalog.sqlite3 1 2
```

## Limits worth knowing before you rely on it

- **Edits are fixed-width on purpose.** The window and `fm patch` write current and potential
  ability, the visible attributes, condition, match sharpness, transfer value, height, reputation
  and foot strength — fixed-width fields inside one section. Names, contracts and transfers change
  the length of a section and are not supported yet. Every write goes to a new copy with a journal;
  the source is never edited in place.
- **Unregistered builds borrow a layout.** A save from a game build this version has no layout for
  still opens; every command says so on stderr, and tables that decode differently are reported
  rather than guessed at. Writes are refused on a borrowed layout unless
  `--allow-borrowed-layout` is passed explicitly.
- **No save is a supported input format for anything else.** Nothing here is official, and a save
  written by this tool is written by an unofficial editor.

## Documentation

[`docs/README.md`](docs/README.md) is the map: every document in the repository, grouped by the job
it does — understanding the system, verifying the readers, building and running, naming and
deciding, and the work in flight.

## Development

Build, test and lint commands, the environment variables, the save roots and the plugin build are
in [`docs/developing.md`](docs/developing.md). `.github/workflows/ci.yml` is the source of truth for
what runs on a change.

The full suite needs no game and no save. The differential harnesses do:

```sh
python3 tools/harness/differential_tables.py --table clubs <save>
```

They compare this reader against `fmsave`, field by field, and need a Python virtualenv with
`fmsave` installed (`FM27_SCOUT_VENV`).

## Contributing and security

See [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`SECURITY.md`](SECURITY.md).

## License

MIT. See [LICENSE](LICENSE). The plugin's inbox reader is ported from
[MadDogFG/fm27-assistant-mcp](https://github.com/MadDogFG/fm27-assistant-mcp) (MIT); its notice is in
[`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).

Not affiliated with Sports Interactive or Sega. Football Manager is their trademark. This project
ships no game data and no save files.
