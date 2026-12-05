//! `fm-mcp doctor` and `fm-mcp setup`: check and install what the game bridge needs on Linux.
//!
//! The chain is Steam → the game folder → BepInEx (its `winhttp.dll` loader, which Proton only
//! loads with the `WINEDLLOVERRIDES` launch option) → the interop assemblies BepInEx generates on
//! the game's first start → the `FmAgent` plugin → the bridge answering. `doctor` names the
//! first broken link and its fix; `setup` installs BepInEx, the plugin and the analysis skill,
//! and prints the steps only the user can take (Steam's launch options, the MCP client).
//!
//! Nothing here writes into Steam's own files, and nothing writes into the game folder while the
//! game runs.

pub mod archive;
pub mod steam;
pub mod vdf;

use std::fmt;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use crate::instructions::{SKILL, SKILL_NAME};

/// The BepInEx build the bridge is proven on.
pub const BEPINEX_VERSION: &str = "6.0.0-be.793";
pub const BEPINEX_URL: &str = "https://builds.bepinex.dev/projects/bepinex_be/793/BepInEx-Unity.IL2CPP-win-x64-6.0.0-be.793%2Bdbc82f0.zip";
pub const BEPINEX_SHA256: &str = "5b63d7d0e92a2448ccd13b738ff95ff1cc1026c6d718555d4df8e6c824953ac4";

/// The Steam launch option that makes Proton load BepInEx.
pub const LAUNCH_OPTION: &str = "WINEDLLOVERRIDES=\"winhttp=n,b\" %command%";

/// Files inside the game folder, relative to it.
pub mod layout {
    /// The game's executable: a folder without it is not the game folder.
    pub const GAME_EXE: &str = "fm.exe";
    pub const LOADER: &str = "winhttp.dll";
    pub const BEPINEX_CORE: &str = "BepInEx/core/BepInEx.Unity.IL2CPP.dll";
    pub const BEPINEX_LOG: &str = "BepInEx/LogOutput.log";
    pub const INTEROP: &str = "BepInEx/interop/FM.UI.dll";
    pub const PLUGIN: &str = "BepInEx/plugins/FmAgent/FmAgent.dll";
    /// Optional sidecar recording the game `buildid` the installed `FmAgent.dll` was built against.
    pub const PLUGIN_BUILD: &str = "BepInEx/plugins/FmAgent/FmAgent.build";
    /// Where older instructions put the plugin; a second copy there loads it twice.
    pub const LEGACY_PLUGIN: &str = "BepInEx/plugins/FmAgent.dll";
}

/// The machine as `doctor` and `setup` see it.
#[derive(Clone, Debug)]
pub struct Machine {
    pub steam_roots: Vec<PathBuf>,
    pub game_dir: Option<PathBuf>,
    pub app_id: String,
    pub home: Option<PathBuf>,
    /// True on Windows, where `winhttp.dll` loads natively without Steam `WINEDLLOVERRIDES`.
    pub is_windows: bool,
}

impl Machine {
    pub fn from_env(game_dir: Option<PathBuf>) -> Self {
        let game_dir = game_dir.or_else(|| {
            std::env::var_os("FM_GAME_DIR")
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from)
        });
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from);
        Self {
            steam_roots: fm_core::saves::steam_roots(),
            game_dir,
            app_id: steam::app_id(),
            home,
            is_windows: cfg!(target_os = "windows"),
        }
    }

    /// The installed Steam `buildid` of the game, if readable from `appmanifest_<id>.acf`.
    pub fn game_build_id(&self) -> Option<String> {
        steam::game_build_id(&steam::libraries(&self.steam_roots), &self.app_id)
    }

    /// The game folder: the one named, else the one Steam's manifests point at.
    pub fn find_game(&self) -> Option<PathBuf> {
        self.game_dir
            .clone()
            .or_else(|| steam::game_dir(&steam::libraries(&self.steam_roots), &self.app_id))
    }

    /// Why `game` is not the game folder, if it is not.
    fn not_the_game(game: &Path) -> Option<String> {
        (!game.join(layout::GAME_EXE).is_file())
            .then(|| format!("{} has no {}", game.display(), layout::GAME_EXE))
    }

    fn skill_path(&self) -> Option<PathBuf> {
        self.home.as_ref().map(|home| {
            home.join(".claude/skills")
                .join(SKILL_NAME)
                .join("SKILL.md")
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    Warn,
    Fail,
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Status::Ok => "ok",
            Status::Warn => "warn",
            Status::Fail => "FAIL",
        })
    }
}

/// One link of the chain.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub name: &'static str,
    pub status: Status,
    pub detail: String,
    /// What to do about it, when it is not ok.
    pub next: Option<String>,
}

impl Check {
    fn ok(name: &'static str, detail: impl Into<String>) -> Self {
        Self {
            name,
            status: Status::Ok,
            detail: detail.into(),
            next: None,
        }
    }

    fn bad(
        name: &'static str,
        status: Status,
        detail: impl Into<String>,
        next: impl Into<String>,
    ) -> Self {
        Self {
            name,
            status,
            detail: detail.into(),
            next: Some(next.into()),
        }
    }
}

/// What only a running system can answer: the bridge and the save search.
#[derive(Clone, Debug)]
pub struct Live {
    pub bridge: Result<String, String>,
    pub saves: usize,
    pub newest_save: Option<String>,
}

/// Check every link of the chain, in order.
pub fn doctor(machine: &Machine, live: &Live, exe: &str) -> Vec<Check> {
    let mut checks = Vec::new();
    match machine.find_game() {
        Some(game) => match Machine::not_the_game(&game) {
            Some(why) => checks.push(Check::bad(
                "game",
                Status::Fail,
                why,
                "name the folder that holds fm.exe with --game-dir or FM_GAME_DIR",
            )),
            None => {
                checks.push(Check::ok("game", game.display().to_string()));
                checks.extend(game_checks(machine, &game));
            }
        },
        None => checks.push(Check::bad(
            "game",
            Status::Fail,
            format!(
                "Steam app {} not found in the libraries of {}",
                machine.app_id,
                list(&machine.steam_roots)
            ),
            "install Football Manager 27 through Steam, or name its folder with --game-dir or FM_GAME_DIR",
        )),
    }
    checks.push(match &live.bridge {
        Ok(reply) => Check::ok("bridge", reply.clone()),
        Err(error) => Check::bad(
            "bridge",
            Status::Warn,
            // The bridge's own error ends in its MCP next step; the doctor gives its own.
            error.split(" Next:").next().unwrap_or(error).to_string(),
            "start the game from Steam; the plugin listens once the game's start screen is up",
        ),
    });
    checks.push(if live.saves > 0 {
        Check::ok(
            "saves",
            format!(
                "{} found, newest {}",
                live.saves,
                live.newest_save.as_deref().unwrap_or("?")
            ),
        )
    } else {
        Check::bad(
            "saves",
            Status::Warn,
            "no .fm save found",
            "save a career in the game, or name the folder with FM_SCOUTR_SAVES",
        )
    });
    checks.push(skill_check(machine));
    checks.push(client_check(machine, exe));
    checks
}

fn game_checks(machine: &Machine, game: &Path) -> Vec<Check> {
    let mut checks = Vec::new();
    let loader = game.join(layout::LOADER).is_file() && game.join(layout::BEPINEX_CORE).is_file();
    checks.push(if loader {
        match bepinex_version(game) {
            Some(version) if version == BEPINEX_VERSION => Check::ok("bepinex", version),
            Some(version) => Check::bad(
                "bepinex",
                Status::Warn,
                format!("{version} installed; the bridge is proven on {BEPINEX_VERSION}"),
                "it may work; if the plugin does not load, reinstall BepInEx with fm-mcp setup --reinstall-bepinex",
            ),
            None => Check::ok("bepinex", "installed, not started yet"),
        }
    } else {
        Check::bad(
            "bepinex",
            Status::Fail,
            "BepInEx is not installed in the game folder",
            "fm-mcp setup",
        )
    });

    if !machine.is_windows {
        let report = steam::inspect_launch_options(&machine.steam_roots, &machine.app_id);
        checks.push(if report.options.iter().any(|(_, set)| steam::loads_bepinex(set)) {
            Check::ok("launch_options", LAUNCH_OPTION)
        } else if report.configs_read == 0 {
            Check::bad(
                "launch_options",
                Status::Warn,
                "no Steam localconfig.vdf found; could not verify launch options",
                format!(
                    "in Steam: Football Manager 27 → Properties → General → Launch Options, ensure: {LAUNCH_OPTION}"
                ),
            )
        } else {
            let seen = if report.options.is_empty() {
                "no launch options set".to_string()
            } else {
                format!("launch options are {:?}", report.options[0].1)
            };
            Check::bad(
                "launch_options",
                Status::Fail,
                seen,
                format!(
                    "in Steam: Football Manager 27 → Properties → General → Launch Options, set: {LAUNCH_OPTION}"
                ),
            )
        });
    }

    checks.push(if game.join(layout::INTEROP).is_file() {
        Check::ok("interop", "generated")
    } else {
        Check::bad(
            "interop",
            Status::Warn,
            "BepInEx has not generated the game's interop assemblies yet",
            "start the game once with BepInEx and wait for the start screen; the first start takes several minutes",
        )
    });

    let plugin = game.join(layout::PLUGIN).is_file();
    let legacy = game.join(layout::LEGACY_PLUGIN).is_file();
    let plugin_build = fs::read_to_string(game.join(layout::PLUGIN_BUILD))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let game_build = machine.game_build_id();
    checks.push(match (plugin, legacy) {
        (true, false) => match (plugin_build.as_deref(), game_build.as_deref()) {
            (Some(pb), Some(gb)) if pb != gb => Check::bad(
                "plugin",
                Status::Warn,
                format!(
                    "{} was built for game build {pb}, but installed game build is {gb}",
                    layout::PLUGIN
                ),
                "it may still work; if the bridge fails to start, update FmAgent.dll for this game build and run fm-mcp setup",
            ),
            _ => Check::ok("plugin", layout::PLUGIN),
        },
        (true, true) => Check::bad(
            "plugin",
            Status::Warn,
            format!(
                "two copies: {} and {}",
                layout::PLUGIN,
                layout::LEGACY_PLUGIN
            ),
            format!("delete {} so the plugin loads once", layout::LEGACY_PLUGIN),
        ),
        (false, true) => Check::bad(
            "plugin",
            Status::Warn,
            format!("found at the old path {}", layout::LEGACY_PLUGIN),
            "fm-mcp setup installs it at the current path; then delete the old copy",
        ),
        (false, false) => Check::bad(
            "plugin",
            Status::Fail,
            "the FmAgent plugin is not installed",
            "fm-mcp setup",
        ),
    });
    checks
}

fn skill_check(machine: &Machine) -> Check {
    let Some(path) = machine.skill_path() else {
        return Check::bad("skill", Status::Warn, "HOME is not set", "set HOME");
    };
    match fs::read_to_string(&path) {
        Ok(text) if text == SKILL => Check::ok("skill", path.display().to_string()),
        Ok(_) => Check::bad(
            "skill",
            Status::Warn,
            format!("{} differs from this build's", path.display()),
            "fm-mcp setup updates it",
        ),
        Err(_) => Check::bad(
            "skill",
            Status::Warn,
            format!("{SKILL_NAME} is not installed for Claude Code"),
            "fm-mcp setup installs it",
        ),
    }
}

fn client_check(machine: &Machine, exe: &str) -> Check {
    let registered = machine
        .home
        .as_ref()
        .and_then(|home| fs::read_to_string(home.join(".claude.json")).ok())
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .is_some_and(|config| registers_fm_mcp(&config));
    if registered {
        Check::ok("mcp_client", "Claude Code has an fm-mcp server")
    } else {
        Check::bad(
            "mcp_client",
            Status::Warn,
            "no fm-mcp server registered in Claude Code (other clients are not checked)",
            register_command(exe),
        )
    }
}

/// Whether `~/.claude.json` has an `mcpServers` entry, at the top or under a project, whose
/// command or arguments name an `fm-mcp` binary.
fn registers_fm_mcp(config: &serde_json::Value) -> bool {
    let mut tables = vec![config.get("mcpServers")];
    if let Some(projects) = config.get("projects").and_then(|p| p.as_object()) {
        tables.extend(projects.values().map(|project| project.get("mcpServers")));
    }
    tables
        .into_iter()
        .flatten()
        .filter_map(|table| table.as_object())
        .flat_map(|table| table.values())
        .any(|server| {
            let command = server.get("command").and_then(|c| c.as_str());
            let args = server
                .get("args")
                .and_then(|a| a.as_array())
                .into_iter()
                .flatten()
                .filter_map(|a| a.as_str());
            command.into_iter().chain(args).any(is_fm_mcp_binary)
        })
}

fn is_fm_mcp_binary(text: &str) -> bool {
    let name = text.rsplit(['/', '\\']).next().unwrap_or(text);
    name == "fm-mcp" || name.eq_ignore_ascii_case("fm-mcp.exe")
}

/// The command that registers this binary with Claude Code.
pub fn register_command(exe: &str) -> String {
    format!(
        "claude mcp add --scope user fm-scoutr -- {}",
        shell_quote(exe)
    )
}

fn shell_quote(text: &str) -> String {
    if text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c))
    {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// The BepInEx version its last start logged (`BepInEx 6.0.0-be.793 - fm`).
fn bepinex_version(game: &Path) -> Option<String> {
    let log = fs::read_to_string(game.join(layout::BEPINEX_LOG)).ok()?;
    let first = log.lines().next()?;
    let after = first.split("BepInEx ").nth(1)?;
    after.split_whitespace().next().map(str::to_string)
}

fn list(paths: &[PathBuf]) -> String {
    if paths.is_empty() {
        return "(no Steam root)".into();
    }
    paths
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// What `setup` was asked to do.
#[derive(Clone, Debug, Default)]
pub struct SetupOptions {
    pub dry_run: bool,
    pub plugin: Option<PathBuf>,
    pub bepinex_zip: Option<PathBuf>,
    pub reinstall_bepinex: bool,
    pub skip_skill: bool,
    /// Overwrite an installed skill even when the user has edited it.
    pub force_skill: bool,
    /// The user says the game is closed: write even when that cannot be checked.
    pub game_closed: bool,
}

/// One thing `setup` did, or would do.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub what: String,
    pub done: bool,
}

/// Where the plugin to install comes from: the one named, else `FmAgent.dll` beside this binary
/// (a release), else the source tree's `plugin/dist` (a build from source).
pub fn plugin_source(named: Option<&Path>, exe: Option<&Path>) -> Option<PathBuf> {
    if let Some(named) = named {
        return Some(named.to_path_buf());
    }
    let beside = exe
        .and_then(Path::parent)
        .map(|dir| dir.join("FmAgent.dll"));
    let source_tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugin/dist/FmAgent.dll");
    [beside, Some(source_tree)]
        .into_iter()
        .flatten()
        .find(|path| path.is_file())
}

/// Install what is missing. With `dry_run`, only say what would be done.
pub fn setup(
    machine: &Machine,
    options: &SetupOptions,
    exe: Option<&Path>,
    game: GameState,
) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    let game_dir = machine.find_game().ok_or_else(|| {
        format!(
            "Football Manager 27 (Steam app {}) was not found; name its folder with --game-dir",
            machine.app_id
        )
    })?;
    if let Some(why) = Machine::not_the_game(&game_dir) {
        return Err(format!(
            "{why}: that is not the game folder; name the right one with --game-dir"
        ));
    }
    steps.push(Step {
        what: format!("game folder: {}", game_dir.display()),
        done: true,
    });

    let need_bepinex = options.reinstall_bepinex
        || !(game_dir.join(layout::LOADER).is_file()
            && game_dir.join(layout::BEPINEX_CORE).is_file());
    let plugin = plugin_source(options.plugin.as_deref(), exe);
    let need_plugin = match &plugin {
        Some(source) => !same_bytes(source, &game_dir.join(layout::PLUGIN)),
        None => false,
    };
    if (need_bepinex || need_plugin) && !options.dry_run {
        match game {
            GameState::Running => {
                return Err("the game is running: close it, then run fm-mcp setup again".into());
            }
            GameState::Unknown if !options.game_closed => {
                return Err(
                    "cannot tell whether the game is running (no /proc to look in): \
                    close it, then run fm-mcp setup --game-closed"
                        .into(),
                );
            }
            _ => {}
        }
    }
    if need_bepinex && !options.dry_run {
        preflight(options.bepinex_zip.is_some())?;
    }

    if need_bepinex {
        let what = format!("install BepInEx {BEPINEX_VERSION} into the game folder");
        let mut kept = Vec::new();
        if !options.dry_run {
            kept = install_bepinex(&game_dir, options.bepinex_zip.as_deref())?;
        }
        steps.push(Step {
            what,
            done: !options.dry_run,
        });
        if !kept.is_empty() {
            steps.push(Step {
                what: format!("kept your existing settings: {}", kept.join(", ")),
                done: true,
            });
        }
    } else {
        steps.push(Step {
            what: "BepInEx already installed".into(),
            done: true,
        });
    }

    match plugin {
        Some(source) if need_plugin => {
            let target = game_dir.join(layout::PLUGIN);
            if !options.dry_run {
                copy_atomically(&source, &target)?;
                // Copy a release sidecar FmAgent.build if present beside the source DLL.
                let sidecar = source.with_extension("build");
                let build_target = game_dir.join(layout::PLUGIN_BUILD);
                if sidecar.is_file() {
                    copy_atomically(&sidecar, &build_target)?;
                } else if let Some(build_id) = machine.game_build_id() {
                    let _ = write_file(&build_target, format!("{build_id}\n").as_bytes());
                }
            }
            steps.push(Step {
                what: format!("install the plugin {} → {}", source.display(), target.display()),
                done: !options.dry_run,
            });
        }
        Some(_) => steps.push(Step {
            what: "plugin already up to date".into(),
            done: true,
        }),
        None => steps.push(Step {
            what: if game_dir.join(layout::INTEROP).is_file() {
                "no FmAgent.dll to install: build it with plugin/build.sh, then run setup again".into()
            } else {
                "no FmAgent.dll to install: start the game once with BepInEx (it generates the assemblies the plugin builds against), build it with plugin/build.sh, then run setup again".into()
            },
            done: false,
        }),
    }

    if !options.skip_skill {
        // Only for a Claude Code user: a home with no `.claude` gets no folder made for it.
        let claude = machine.home.as_ref().map(|home| home.join(".claude"));
        let skill_path = machine
            .skill_path()
            .filter(|_| claude.is_some_and(|claude| claude.is_dir()));
        if let Some(path) = skill_path {
            match fs::read_to_string(&path) {
                Ok(existing) if existing == SKILL => {}
                Ok(_) if !options.force_skill => {
                    steps.push(Step {
                        what: format!(
                            "kept your edited {SKILL_NAME} skill at {} (differs from this build's; pass --force-skill to replace it)",
                            path.display()
                        ),
                        done: true,
                    });
                }
                _ => {
                    if !options.dry_run {
                        write_file(&path, SKILL.as_bytes())?;
                    }
                    steps.push(Step {
                        what: format!("install the {SKILL_NAME} skill → {}", path.display()),
                        done: !options.dry_run,
                    });
                }
            }
        }
    }
    Ok(steps)
}

fn same_bytes(a: &Path, b: &Path) -> bool {
    match (fs::read(a), fs::read(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn write_file(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("{} has no parent folder", target.display()))?;
    fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    let temporary = parent.join(format!(
        ".{}.fm-mcp-new",
        target.file_name().unwrap_or_default().to_string_lossy()
    ));
    let written = fs::File::create(&temporary).and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_all()
    });
    if let Err(e) = written {
        let _ = fs::remove_file(&temporary);
        return Err(format!("write {}: {e}", temporary.display()));
    }
    // A rename replaces the file whole: a reader never sees half a DLL.
    fs::rename(&temporary, target).map_err(|e| {
        let _ = fs::remove_file(&temporary);
        format!("replace {}: {e}", target.display())
    })
}

fn copy_atomically(source: &Path, target: &Path) -> Result<(), String> {
    let bytes = fs::read(source).map_err(|e| format!("read {}: {e}", source.display()))?;
    write_file(target, &bytes)
}

/// A private scratch folder (mode 0700, random name), removed when dropped.
struct PrivateDir(PathBuf);

impl PrivateDir {
    fn new() -> Result<Self, String> {
        let base = std::env::temp_dir();
        for attempt in 0u32..32 {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let salt = (nanos as u64)
                .wrapping_mul(6364136223846793005)
                .wrapping_add(u64::from(std::process::id()) << 16 | u64::from(attempt));
            let path = base.join(format!("fm-mcp-bepinex-{salt:016x}"));
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt as _;
                builder.mode(0o700);
            }
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("create {}: {e}", path.display())),
            }
        }
        Err("could not create a private scratch folder".into())
    }
}

impl Drop for PrivateDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The first of `names` that is an executable file on `path`.
fn find_tool<'a>(path: &std::ffi::OsStr, names: &[&'a str]) -> Option<&'a str> {
    names.iter().copied().find(|name| {
        std::env::split_paths(path).any(|dir| {
            fs::metadata(dir.join(name)).is_ok_and(|meta| {
                if !meta.is_file() {
                    return false;
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    meta.permissions().mode() & 0o111 != 0
                }
                #[cfg(not(unix))]
                {
                    true
                }
            })
        })
    })
}

/// Name every tool `setup` needs and cannot find on `path`, before anything is created.
///
/// SHA-256 verification and ZIP extraction run natively in Rust (`setup::archive`), so `setup`
/// only needs `curl` when downloading BepInEx (never `unzip` or `sha256sum`).
fn check_tools(path: &std::ffi::OsStr, have_zip: bool) -> Result<(), String> {
    let mut missing = Vec::new();
    let curl_names: &[&str] = if cfg!(target_os = "windows") {
        &["curl.exe", "curl"]
    } else {
        &["curl"]
    };
    if !have_zip && find_tool(path, curl_names).is_none() {
        missing.push("curl (install it, or download the archive and pass --bepinex-zip ZIP)");
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "setup needs tools that are not on PATH: {}",
            missing.join("; ")
        ))
    }
}

fn preflight(have_zip: bool) -> Result<(), String> {
    check_tools(&std::env::var_os("PATH").unwrap_or_default(), have_zip)
}

/// Install BepInEx; returns the user's files it kept instead of overwriting.
fn install_bepinex(game: &Path, zip: Option<&Path>) -> Result<Vec<String>, String> {
    let scratch = PrivateDir::new()?;
    let archive = match zip {
        Some(zip) => zip.to_path_buf(),
        None => {
            let archive = scratch.0.join("bepinex.zip");
            run(Command::new("curl")
                .args([
                    "--fail",
                    "--location",
                    "--silent",
                    "--show-error",
                    "--output",
                ])
                .arg(&archive)
                .arg(BEPINEX_URL))?;
            archive
        }
    };
    let digest = archive::sha256_file(&archive)?;
    if digest != BEPINEX_SHA256 {
        return Err(format!(
            "{} is not BepInEx {BEPINEX_VERSION}: its SHA-256 is {digest}, expected {BEPINEX_SHA256}",
            archive.display()
        ));
    }
    // Extract away from the game folder: a failure here leaves the game untouched.
    let extracted = scratch.0.join("extracted");
    fs::create_dir(&extracted).map_err(|e| format!("create {}: {e}", extracted.display()))?;
    archive::extract_zip(&archive, &extracted)?;
    let mut kept = Vec::new();
    merge_tree(&extracted, Path::new(""), game, &mut kept)?;
    Ok(kept)
}

/// Whether a BepInEx file holds the user's settings: an existing one is never replaced.
fn is_user_setting(relative: &Path) -> bool {
    let text = relative
        .to_string_lossy()
        .to_ascii_lowercase()
        .replace('\\', "/");
    text == "doorstop_config.ini" || (text.starts_with("bepinex/config/") && text.ends_with(".cfg"))
}

/// Copy `from/relative` into `game/relative`, keeping the user's settings files.
fn merge_tree(
    from: &Path,
    relative: &Path,
    game: &Path,
    kept: &mut Vec<String>,
) -> Result<(), String> {
    let dir = from.join(relative);
    let mut entries: Vec<_> = fs::read_dir(&dir)
        .map_err(|e| format!("read {}: {e}", dir.display()))?
        .flatten()
        .collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let relative = relative.join(entry.file_name());
        let target = game.join(&relative);
        let kind = entry
            .file_type()
            .map_err(|e| format!("read {}: {e}", entry.path().display()))?;
        if kind.is_dir() {
            fs::create_dir_all(&target).map_err(|e| format!("create {}: {e}", target.display()))?;
            merge_tree(from, &relative, game, kept)?;
        } else if kind.is_file() {
            if is_user_setting(&relative) && target.exists() {
                kept.push(relative.display().to_string());
                continue;
            }
            let bytes = fs::read(entry.path())
                .map_err(|e| format!("read {}: {e}", entry.path().display()))?;
            write_file(&target, &bytes)?;
        }
    }
    Ok(())
}

fn run(command: &mut Command) -> Result<(), String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let output = command.output().map_err(|e| format!("{name}: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{name} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// Whether the game is running, as far as this machine can tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameState {
    Closed,
    Running,
    /// The process list could not be read: no answer, so no writes without `--game-closed`.
    Unknown,
}

/// A command line with `\` read as `/`, NUL as a space, and case folded, so a Wine path
/// (`Z:\home\me\game\fm.exe`) compares with a Linux one.
fn normalize(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\\' => '/',
            '\0' => ' ',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

/// Whether this command line is the game: it runs `fm.exe` of this game folder, or any
/// Football Manager `fm.exe`.
fn is_game_cmdline(cmdline: &str, game: &Path) -> bool {
    let cmdline = normalize(cmdline);
    let exe = normalize(&game.join(layout::GAME_EXE).to_string_lossy());
    cmdline.contains(&exe)
        || (cmdline.contains("football manager") && cmdline.contains(layout::GAME_EXE))
}

/// Look for the game among the processes under `proc`, ignoring this one.
fn game_state_in(proc: &Path, game: &Path) -> GameState {
    let Ok(processes) = fs::read_dir(proc) else {
        return GameState::Unknown;
    };
    let own = std::process::id().to_string();
    let mut readable = 0;
    for process in processes.flatten() {
        let name = process.file_name().to_string_lossy().into_owned();
        if name == own || !name.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if let Ok(cmdline) = fs::read(process.path().join("cmdline")) {
            readable += 1;
            if is_game_cmdline(&String::from_utf8_lossy(&cmdline), game) {
                return GameState::Running;
            }
        }
    }
    if readable == 0 {
        GameState::Unknown
    } else {
        GameState::Closed
    }
}

/// Parse `tasklist /FI "IMAGENAME eq fm.exe" /FO CSV /NH` output on Windows.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn parse_windows_tasklist(stdout: &str) -> GameState {
    let lower = stdout.to_ascii_lowercase();
    if lower.contains("\"fm.exe\"") {
        GameState::Running
    } else {
        GameState::Closed
    }
}

/// Whether the game in `game` is running.
pub fn game_state(game: &Path) -> GameState {
    #[cfg(target_os = "windows")]
    {
        let _ = game;
        match Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq fm.exe", "/FO", "CSV", "/NH"])
            .output()
        {
            Ok(out) if out.status.success() => {
                parse_windows_tasklist(&String::from_utf8_lossy(&out.stdout))
            }
            _ => GameState::Unknown,
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        game_state_in(Path::new("/proc"), game)
    }
}

const USAGE: &str = "\
usage: fm-mcp                 serve MCP over stdio (what an MCP client runs)
       fm-mcp doctor [--game-dir DIR]
                              check the game, BepInEx, the plugin, the bridge and the client
       fm-mcp setup [options] install BepInEx, the plugin and the analysis skill
       fm-mcp --version

setup options:
  --dry-run               say what would be done, change nothing
  --game-dir DIR          the game folder, when Steam's manifests do not lead to it
  --plugin DLL            the FmAgent.dll to install
  --bepinex-zip ZIP       a downloaded BepInEx archive instead of fetching it
  --reinstall-bepinex     install BepInEx even when one is there
  --no-skill              leave the Claude Code skill alone
  --force-skill           replace an existing Claude Code skill even if edited
  --game-closed           say the game is closed, where this machine cannot tell (no /proc)";

/// Run a command line. `None` means no command was given: serve MCP.
pub fn cli(args: &[String]) -> Option<ExitCode> {
    let (command, rest) = args.split_first()?;
    let exe = std::env::current_exe().ok();
    let exe_text = exe
        .as_ref()
        .map(|exe| exe.display().to_string())
        .unwrap_or_else(|| "fm-mcp".into());
    Some(match command.as_str() {
        "--version" | "-V" => {
            println!("fm-mcp {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        "--help" | "-h" | "help" => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        "doctor" => {
            let game_dir = match parse_doctor(rest) {
                Ok(game_dir) => game_dir,
                Err(error) => return Some(usage_error(&error)),
            };
            let machine = Machine::from_env(game_dir);
            let found = crate::save::saves::scan_in(&crate::save::saves::roots());
            let live = Live {
                bridge: crate::game::bridge::ping()
                    .map(|reply| reply.to_string())
                    .map_err(|error| error.to_string()),
                saves: found.len(),
                newest_save: found.first().map(|save| save.name.clone()),
            };
            let checks = doctor(&machine, &live, &exe_text);
            print_checks(&checks);
            if checks.iter().any(|check| check.status == Status::Fail) {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        "setup" => {
            let (options, game_dir) = match parse_setup(rest) {
                Ok(parsed) => parsed,
                Err(error) => return Some(usage_error(&error)),
            };
            let machine = Machine::from_env(game_dir);
            let state = machine
                .find_game()
                .map_or(GameState::Closed, |game| game_state(&game));
            match setup(&machine, &options, exe.as_deref(), state) {
                Ok(steps) => {
                    for step in &steps {
                        let mark = if step.done {
                            "done"
                        } else if options.dry_run {
                            "would"
                        } else {
                            "todo"
                        };
                        println!("{mark:>5}  {}", step.what);
                    }
                    println!();
                    println!("Steps only you can take:");
                    let manual = manual_steps(&machine, &exe_text);
                    if manual.is_empty() {
                        println!("  - none");
                    }
                    for next in manual {
                        println!("  - {next}");
                    }
                    println!("Then start the game and run: fm-mcp doctor");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("fm-mcp setup: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        other => usage_error(&format!("unknown command {other:?}")),
    })
}

/// The fixes `setup` cannot make: Steam's launch options, the game's first start, the MCP client.
pub fn manual_steps(machine: &Machine, exe: &str) -> Vec<String> {
    let mut checks = Vec::new();
    if let Some(game) = machine.find_game() {
        checks.extend(game_checks(machine, &game));
    }
    checks.push(client_check(machine, exe));
    checks
        .into_iter()
        .filter(|check| matches!(check.name, "launch_options" | "interop" | "mcp_client"))
        .filter(|check| check.status != Status::Ok)
        .filter_map(|check| check.next)
        .collect()
}

fn usage_error(error: &str) -> ExitCode {
    eprintln!("fm-mcp: {error}\n\n{USAGE}");
    ExitCode::from(2)
}

fn parse_doctor(args: &[String]) -> Result<Option<PathBuf>, String> {
    match args {
        [] => Ok(None),
        [flag, dir] if flag == "--game-dir" => Ok(Some(PathBuf::from(dir))),
        _ => Err(format!("doctor takes only --game-dir DIR, not {args:?}")),
    }
}

fn parse_setup(args: &[String]) -> Result<(SetupOptions, Option<PathBuf>), String> {
    let mut options = SetupOptions::default();
    let mut game_dir = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = |flag: &str| {
            args.next()
                .map(PathBuf::from)
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match arg.as_str() {
            "--dry-run" => options.dry_run = true,
            "--reinstall-bepinex" => options.reinstall_bepinex = true,
            "--no-skill" => options.skip_skill = true,
            "--force-skill" => options.force_skill = true,
            "--game-closed" => options.game_closed = true,
            "--game-dir" => game_dir = Some(value("--game-dir")?),
            "--plugin" => options.plugin = Some(value("--plugin")?),
            "--bepinex-zip" => options.bepinex_zip = Some(value("--bepinex-zip")?),
            other => return Err(format!("unknown option {other:?}")),
        }
    }
    Ok((options, game_dir))
}

fn print_checks(checks: &[Check]) {
    for check in checks {
        println!("{:>4}  {:<15} {}", check.status, check.name, check.detail);
        if let Some(next) = &check.next {
            println!("      {:<15} → {next}", "");
        }
    }
}

#[cfg(test)]
mod tests;
