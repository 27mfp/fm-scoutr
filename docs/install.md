# Installing the agent

How to go from a fresh machine to an MCP client driving Football Manager 27 through `fm-mcp`. The
save tools (`save_*`) need only the binary. The game tools (`game_*`) also need BepInEx and the
`FmAgent` plugin inside the game. **Linux with Steam and Proton** is covered here. Windows is
planned: the same steps, minus the launch option.

## What `fm-mcp` does for you

| Command | What it does |
|---|---|
| `fm-mcp doctor` | Checks each link in order: game folder, BepInEx, the launch option, the interop assemblies, the plugin, the bridge, the saves, the Claude Code skill and the MCP registration. Each failure names its fix. It changes nothing and exits non-zero only on a `FAIL` |
| `fm-mcp setup` | Installs BepInEx 6.0.0-be.793 (download pinned by SHA-256), the `FmAgent` plugin and the `fm-scoutr-analysis` skill, then prints the steps only you can take. `--dry-run` shows the plan without changing anything |
| `fm-mcp` | Serves MCP over stdio. This is what the MCP client runs |

`setup` finds the game through Steam's own library and app manifests (any library, including a
second disk); `--game-dir` or `FM_GAME_DIR` names it instead. It refuses to write into the game
folder while the game runs. It finds the game by its folder, so a renamed folder still counts. Where
it cannot tell (no `/proc`), it refuses to write until you pass `--game-closed`. `--dry-run` is
always allowed. It never edits Steam's files: Steam rewrites them from memory while it
runs.

`setup` needs `curl` (unless you pass `--bepinex-zip`), `unzip`, and `sha256sum` or `shasum`. It
names any it cannot find before it creates anything. It extracts BepInEx in a private scratch
folder, then copies the files in. It keeps your `BepInEx/config/*.cfg` and `doorstop_config.ini`,
even with `--reinstall-bepinex`, and says which it kept.

## Steps

1. **Install the binaries** from a release or from source (root [`README.md`](../README.md)).
2. **Run `fm-mcp setup`.** It installs BepInEx and the skill. It installs the plugin when it finds
   one: `--plugin <FmAgent.dll>`, then a `FmAgent.dll` beside the `fm-mcp` binary, then the
   source tree's `plugin/dist`.
3. **Set the launch option** in Steam (Football Manager 27 → Properties → General → Launch Options):

   ```
   WINEDLLOVERRIDES="winhttp=n,b" %command%
   ```

   Without it, Proton loads its own `winhttp.dll` and BepInEx never starts.
4. **Start the game once** and wait for the start screen. The first start with BepInEx takes
   several minutes, because it generates the interop assemblies the plugin is built against.
5. **Build the plugin** if step 2 had none: `plugin/build.sh` (needs the .NET 6 SDK, and the
   assemblies from step 4). Close the game and run `fm-mcp setup` again.
6. **Register the server** with your client. `setup` prints the command for Claude Code:

   ```sh
   claude mcp add --scope user fm-scoutr -- /path/to/fm-mcp
   ```

   Any other client: a stdio server whose command is the `fm-mcp` binary, with no arguments.
7. **Start the game, load a career, run `fm-mcp doctor`.** Every line should read `ok`.

## The skill and the working rules

The server's `initialize` reply carries working rules that every MCP client receives:

- ask about the fog of war;
- read before you assume;
- change only after agreement, and read the change back;
- name the source of every number.

The `fm-scoutr-analysis` skill (`skills/fm-scoutr-analysis/SKILL.md`) is the longer method for
Claude Code: the fog-of-war question at every invocation, the tools allowed in each mode, and
recipes for squad, tactic, next-match and recruitment work. `setup` installs the copy compiled into
the binary, and only when `~/.claude` exists.

## Not yet plug and play

- **The plugin is built on your machine.** The release carries no `FmAgent.dll`, and CI cannot
  build one without the game's interop assemblies. A prebuilt DLL may load on other machines with
  the same game build, because the assemblies are generated from the game itself. Until that is
  tested, step 5 stays.
- **The launch option is set by hand**, because Steam owns the file it lives in.
- **Windows** is not covered by `setup` yet.
