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
}

impl Machine {
    pub fn from_env(game_dir: Option<PathBuf>) -> Self {
        let game_dir = game_dir.or_else(|| {
            std::env::var_os("FM_GAME_DIR")
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from)
        });
        Self {
            steam_roots: fm_core::saves::steam_roots(),
            game_dir,
            app_id: steam::app_id(),
            home: std::env::var_os("HOME").map(PathBuf::from),
        }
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

    let options = steam::launch_options(&machine.steam_roots, &machine.app_id);
    checks.push(if options.iter().any(|(_, set)| steam::loads_bepinex(set)) {
        Check::ok("launch_options", LAUNCH_OPTION)
    } else {
        let seen = if options.is_empty() {
            "no launch options set".to_string()
        } else {
            format!("launch options are {:?}", options[0].1)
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
    checks.push(match (plugin, legacy) {
        (true, false) => Check::ok("plugin", layout::PLUGIN),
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
        .is_some_and(|config| config.contains("fm-mcp"));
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
    game_running: bool,
) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    let game = machine.find_game().ok_or_else(|| {
        format!(
            "Football Manager 27 (Steam app {}) was not found; name its folder with --game-dir",
            machine.app_id
        )
    })?;
    if let Some(why) = Machine::not_the_game(&game) {
        return Err(format!(
            "{why}: that is not the game folder; name the right one with --game-dir"
        ));
    }
    steps.push(Step {
        what: format!("game folder: {}", game.display()),
        done: true,
    });

    let need_bepinex = options.reinstall_bepinex
        || !(game.join(layout::LOADER).is_file() && game.join(layout::BEPINEX_CORE).is_file());
    let plugin = plugin_source(options.plugin.as_deref(), exe);
    let need_plugin = match &plugin {
        Some(source) => !same_bytes(source, &game.join(layout::PLUGIN)),
        None => false,
    };
    if (need_bepinex || need_plugin) && game_running && !options.dry_run {
        return Err("the game is running: close it, then run fm-mcp setup again".into());
    }

    if need_bepinex {
        let what = format!("install BepInEx {BEPINEX_VERSION} into the game folder");
        if !options.dry_run {
            install_bepinex(&game, options.bepinex_zip.as_deref())?;
        }
        steps.push(Step {
            what,
            done: !options.dry_run,
        });
    } else {
        steps.push(Step {
            what: "BepInEx already installed".into(),
            done: true,
        });
    }

    match plugin {
        Some(source) if need_plugin => {
            let target = game.join(layout::PLUGIN);
            if !options.dry_run {
                copy_atomically(&source, &target)?;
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
            what: if game.join(layout::INTEROP).is_file() {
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
        let stale = machine
            .skill_path()
            .filter(|_| claude.is_some_and(|claude| claude.is_dir()))
            .filter(|path| fs::read_to_string(path).ok().as_deref() != Some(SKILL));
        if let Some(path) = stale {
            if !options.dry_run {
                write_file(&path, SKILL.as_bytes())?;
            }
            steps.push(Step {
                what: format!("install the {SKILL_NAME} skill → {}", path.display()),
                done: !options.dry_run,
            });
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
    let mut file =
        fs::File::create(&temporary).map_err(|e| format!("write {}: {e}", temporary.display()))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("write {}: {e}", temporary.display()))?;
    // A rename replaces the file whole: a reader never sees half a DLL.
    fs::rename(&temporary, target).map_err(|e| format!("replace {}: {e}", target.display()))
}

fn copy_atomically(source: &Path, target: &Path) -> Result<(), String> {
    let bytes = fs::read(source).map_err(|e| format!("read {}: {e}", source.display()))?;
    write_file(target, &bytes)
}

fn install_bepinex(game: &Path, zip: Option<&Path>) -> Result<(), String> {
    let scratch = std::env::temp_dir().join(format!("fm-mcp-bepinex-{}", std::process::id()));
    fs::create_dir_all(&scratch).map_err(|e| format!("create {}: {e}", scratch.display()))?;
    let result = (|| {
        let archive = match zip {
            Some(zip) => zip.to_path_buf(),
            None => {
                let archive = scratch.join("bepinex.zip");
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
        let digest = sha256(&archive)?;
        if digest != BEPINEX_SHA256 {
            return Err(format!(
                "{} is not BepInEx {BEPINEX_VERSION}: its SHA-256 is {digest}, expected {BEPINEX_SHA256}",
                archive.display()
            ));
        }
        run(Command::new("unzip")
            .args(["-o", "-q"])
            .arg(&archive)
            .arg("-d")
            .arg(game))
    })();
    let _ = fs::remove_dir_all(&scratch);
    result
}

fn sha256(path: &Path) -> Result<String, String> {
    let output = Command::new("sha256sum")
        .arg(path)
        .output()
        .map_err(|e| format!("sha256sum: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "sha256sum {}: {}",
            path.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .next()
        .map(str::to_string)
        .ok_or_else(|| "sha256sum printed nothing".into())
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

/// Whether a Proton `fm.exe` of Football Manager is running.
pub fn game_running() -> bool {
    let Ok(processes) = fs::read_dir("/proc") else {
        return false;
    };
    processes.flatten().any(|process| {
        fs::read(process.path().join("cmdline")).is_ok_and(|cmdline| {
            let cmdline = String::from_utf8_lossy(&cmdline);
            cmdline.contains("Football Manager") && cmdline.contains("fm.exe")
        })
    })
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
  --no-skill              leave the Claude Code skill alone";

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
            match setup(&machine, &options, exe.as_deref(), game_running()) {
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
