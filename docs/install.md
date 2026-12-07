# Installing the live bridge

Both the desktop app's **Manage** view and the MCP server use the FmAgent plugin inside
Football Manager 27 for live actions. Save browsing and the MCP save tools work with local
saves. `fm-mcp setup` and `fm-mcp doctor` support **Linux (Steam + Proton, including Flatpak
Steam)** and **Windows (native Steam)**.

## What `fm-mcp` does for you

| Command | What it does |
|---|---|
| `fm-mcp doctor` | Checks each link in order: game folder, BepInEx, the launch option, the interop assemblies, the plugin, the bridge, the saves, the Claude Code skill and the MCP registration. Each failure names its fix. It changes nothing and exits non-zero only on a `FAIL` |
| `fm-mcp setup` | Installs BepInEx 6.0.0-be.793 (download pinned by SHA-256), the `FmAgent` plugin and the `fm-scoutr-analysis` skill, then prints the steps only you can take. `--dry-run` shows the plan without changing anything |
| `fm-mcp` | Serves MCP over stdio. This is what the MCP client runs |

`setup` finds the game through Steam's own library and app manifests (any library, including a
second disk, Flatpak Steam under `~/.var/app/com.valvesoftware.Steam/.local/share/Steam`, and the
Windows Steam registry / `Program Files (x86)\Steam`); `--game-dir` or `FM_GAME_DIR` names it
instead. It refuses to write into the game folder while the game runs (checking `/proc` on Linux
and `tasklist` on Windows). Where it cannot tell, it refuses to write until you pass
`--game-closed`. `--dry-run` is always allowed. It never edits Steam's files: Steam rewrites them
from memory while it runs.

SHA-256 verification and ZIP extraction run natively inside `fm-mcp` (no `unzip`, `sha256sum`, or
`shasum` required). `setup` only needs `curl` when downloading BepInEx (and needs no external
tools at all when `--bepinex-zip` is passed). It extracts BepInEx in a private scratch folder, then
copies the files in. It keeps your `BepInEx/config/*.cfg` and `doorstop_config.ini`, even with
`--reinstall-bepinex`, and keeps any edited Claude Code `SKILL.md` unless you pass `--force-skill`
(or pass `--no-skill` to leave the skill untouched altogether), reporting every file it kept.

## Steps

1. **Install the binaries** from a [Linux x86_64 release or from source](../README.md#install).
   The standard tarball contains the three Rust binaries. If the release has an
   `fm-agent-steam-*.zip` companion for your Steam build, extract `FmAgent.dll` and
   `FmAgent.build` beside the executable, or pass the DLL with `--plugin`. A prebuilt DLL
   can be installed without the .NET SDK.
2. **Run `fm-mcp setup`** (or `fm-mcp.exe setup` on Windows). It installs BepInEx, the skill, and
   the plugin when it finds one (`--plugin <FmAgent.dll>`, then `FmAgent.dll` beside the binary,
   then the source tree's `plugin/dist`).
3. **Linux only — set the launch option** in Steam (Football Manager 27 → Properties → General →
   Launch Options):

   ```
   WINEDLLOVERRIDES="winhttp=n,b" %command%
   ```

   Without it, Proton loads its own `winhttp.dll` and BepInEx never starts. **On Windows, skip this
   step**: Windows loads `winhttp.dll` from the game folder natively, and `fm-mcp doctor` skips the
   `launch_options` check. (On Linux, if no `localconfig.vdf` is readable, `doctor` warns instead
   of failing.)
4. **Start the game once** and wait for the start screen. The first start with BepInEx generates
   the interop assemblies and loads a compatible prebuilt `FmAgent.dll` if installed. Allow extra
   time for this first launch.
5. **Build the plugin if needed.** Follow the [plugin build instructions](../plugin/README.md#build).
   Close the game and run `fm-mcp setup --plugin plugin/dist/FmAgent.dll` from the checkout.
6. **For MCP clients, register the server.** `setup` prints the command for Claude Code:

   ```sh
   claude mcp add --scope user fm-scoutr -- /path/to/fm-mcp
   ```

   For other clients, configure a stdio server whose command is the `fm-mcp` binary with no
   arguments. See the [MCP guide](mcp.md).
7. **Start the game, load a career, and run `fm-mcp doctor`.** The bridge check should report
   `ok`. Follow the fix listed with each failure. A Steam build mismatch against an installed
   `FmAgent.build` sidecar is reported as a warning.

## Setup from the desktop app

Open **Settings → Live Game Bridge** and choose **Preview Plugin Setup** or **Install / Update
Plugin**. The app searches for `FmAgent.dll` beside its own executable or in `plugin/dist` in
the source tree it was built from. Use the CLI for an explicit plugin path or a local BepInEx
archive. Copy the Steam launch option from Settings on Linux, then open a career and press
**Check State** in **Manage**.

## Claude Code analysis skill

`fm-mcp setup` installs its bundled copy of the skill when `~/.claude` exists. The skill
documents analysis, write previews and read-back, with recipes for scouting and planning.
See [`fm-scoutr-analysis`](../skills/fm-scoutr-analysis/SKILL.md).

## Prebuilt plugin compatibility (verified 2026-12-05)

Tested on Steam `buildid 26797085` (Unity `6000.3.18f1-custom`, BepInEx `6.0.0-be.793`):
with `BepInEx/interop/` removed completely and a prebuilt `FmAgent.dll` already placed in
`BepInEx/plugins/FmAgent/`, a single cold launch ran Cpp2IL (13.1 s) and Il2CppInteropGen to
generate 179 fresh interop assemblies, loaded the prebuilt `FmAgent.dll` against them at 48.1 s,
and answered both `ping` and `game_state` (`phase: "main_menu"`, `last_save_loadable: true`) at
105.1 s — with no .NET SDK or rebuild required.

Releases can therefore ship a locally built `FmAgent.dll` alongside an `FmAgent.build` sidecar
containing the Steam `buildid` it was built against. `fm-mcp setup` installs both from beside the
binary, and `fm-mcp doctor` compares `FmAgent.build` against Steam's `appmanifest_4530370.acf`
`buildid` and warns if a game patch bumped the build.

## Packaging the plugin for a release

Build the companion ZIP from the same commit as the Rust binaries on a machine with FM27
and the generated BepInEx interop assemblies:

```sh
tools/dev/package-plugin.sh "$FM_GAME_DIR"
```

The script verifies the Steam manifest and writes a ZIP under `plugin/dist/` with the DLL,
the Steam build ID, and the licence files. For releases built from a tag, upload this ZIP as a
separate asset alongside the Rust tarball. Smoke-test installation with the extracted DLL and
sidecar before attaching it.

Set the Linux Steam launch option once in Steam. Steam owns `localconfig.vdf` and rewrites
it from memory while running.
