# Installing the agent

How to go from a fresh machine to an MCP client driving Football Manager 27 through `fm-mcp`. The
save tools (`save_*`) need only the binary. The game tools (`game_*`) also need BepInEx and the
`FmAgent` plugin inside the game. Both **Linux (Steam + Proton, including Flatpak Steam)** and
**Windows (native Steam)** are covered by `fm-mcp setup` and `fm-mcp doctor`.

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

1. **Install the binaries** from a release or from source (root [`README.md`](../README.md)). When
   a release includes a prebuilt `FmAgent.dll` (and optional `FmAgent.build` sidecar) beside
   `fm-mcp` / `fm-mcp.exe`, no .NET SDK is needed on the target machine.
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
   the interop assemblies (~45–105 seconds) and loads `FmAgent.dll` immediately on the same start.
5. **Build the plugin only if step 2 had no prebuilt `FmAgent.dll`**: `plugin/build.sh` (needs the
   .NET SDK and the assemblies from step 4). Close the game and run `fm-mcp setup` again.
6. **Register the server** with your client. `setup` prints the command for Claude Code:

   ```sh
   claude mcp add --scope user fm-scoutr -- /path/to/fm-mcp
   ```

   Any other client: a stdio server whose command is the `fm-mcp` binary, with no arguments.
7. **Start the game, load a career, run `fm-mcp doctor`.** Every line should read `ok`. If a game
   update changes Steam's `buildid` from the plugin's `FmAgent.build` sidecar, `doctor` warns so
   you know when to grab an updated plugin build.

## The skill and the working rules

The server's `initialize` reply carries working rules that every MCP client receives, backed by
server-side enforcement:

- ask about the fog of war and record it with `server_fog_of_war_set` — the server blocks
  full-truth `save_*` ability tools until fog is set to `"off"`;
- read before you assume;
- change only after agreement, and read the change back — every `read_only: false` tool defaults
  to `apply: false` dry-run, batch writes check `expect` against `planned_count`, and non-match-day
  `game_*` writes fail closed while `game_state.is_live_match` is true;
- name the source of every number.

The `fm-scoutr-analysis` skill (`skills/fm-scoutr-analysis/SKILL.md`) is the longer method for
Claude Code: the fog-of-war question at every invocation, the tools allowed in each mode, and
recipes for squad, tactic, next-match and recruitment work. `setup` installs the copy compiled into
the binary, and only when `~/.claude` exists.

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

## Remaining manual steps

- **Linux Steam launch option**: set by hand once in Steam, because Steam owns `localconfig.vdf`
  and overwrites it from memory while running.
- **Release packaging**: attach the locally built `FmAgent.dll` + `FmAgent.build` (with the Steam
  `buildid` noted in the release notes) when cutting a release, since CI runners do not have the
  game files.
