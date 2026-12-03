use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

/// A fresh folder under the system temp dir, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "fm-mcp-setup-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const LOCALCONFIG: &str = r#"
"UserLocalConfigStore"
{
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				"apps"
				{
					"4530370"
					{
						"LaunchOptions"		"WINEDLLOVERRIDES=\"winhttp=n,b\" %command%"
					}
					"347990"
					{
						"LaunchOptions"		"-novid"
					}
				}
			}
		}
	}
}
"#;

/// A Steam root with the game in a second library, and one user's launch options.
fn steam_with_game(scratch: &Scratch, options: Option<&str>) -> (PathBuf, PathBuf) {
    let root = scratch.0.join("Steam");
    let second = scratch.0.join("disk2/SteamLibrary");
    scratch.write(
        "Steam/steamapps/libraryfolders.vdf",
        &format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
            root.display(),
            second.display()
        ),
    );
    scratch.write(
        "disk2/SteamLibrary/steamapps/appmanifest_4530370.acf",
        "\"AppState\"\n{\n\t\"appid\"\t\t\"4530370\"\n\t\"installdir\"\t\t\"Football Manager 27\"\n}\n",
    );
    let game = second.join("steamapps/common/Football Manager 27");
    fs::create_dir_all(&game).unwrap();
    fs::write(game.join(layout::GAME_EXE), "MZ").unwrap();
    if let Some(options) = options {
        scratch.write(
            "Steam/userdata/123/config/localconfig.vdf",
            &LOCALCONFIG.replace(
                r#""WINEDLLOVERRIDES=\"winhttp=n,b\" %command%""#,
                &format!("\"{}\"", options.replace('"', "\\\"")),
            ),
        );
    }
    (root, game)
}

fn machine(scratch: &Scratch, root: PathBuf) -> Machine {
    Machine {
        steam_roots: vec![root],
        game_dir: None,
        app_id: steam::DEFAULT_APP_ID.into(),
        home: Some(scratch.0.join("home")),
    }
}

fn live() -> Live {
    Live {
        bridge: Err("connection refused".into()),
        saves: 0,
        newest_save: None,
    }
}

fn check<'a>(checks: &'a [Check], name: &str) -> &'a Check {
    checks
        .iter()
        .find(|check| check.name == name)
        .unwrap_or_else(|| panic!("no {name} check in {checks:?}"))
}

fn install_bepinex_files(game: &Path, version: &str) {
    for file in [layout::LOADER, layout::BEPINEX_CORE] {
        let path = game.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"dll").unwrap();
    }
    fs::write(
        game.join(layout::BEPINEX_LOG),
        format!("[Message: Preloader] BepInEx {version} - fm (11/28/2026 9:57:30 PM)\n"),
    )
    .unwrap();
}

#[test]
fn keyvalues_read_nesting_escapes_and_comments() {
    let document = vdf::parse(
        "// a comment\n\"a\"\n{\n\t\"B\"\t\"x \\\"y\\\" \\\\ z\"\n\t\"c\" { \"d\" \"1\" }\n}\n",
    )
    .unwrap();
    assert_eq!(
        document.at(&["a", "b"]).unwrap().text(),
        Some("x \"y\" \\ z")
    );
    assert_eq!(document.at(&["A", "c", "d"]).unwrap().text(), Some("1"));
    assert!(vdf::parse("\"a\" {").is_err());
    assert!(vdf::parse("\"a\"").is_err());
}

#[test]
fn the_game_is_found_through_a_second_library() {
    let scratch = Scratch::new();
    let (root, game) = steam_with_game(&scratch, None);
    let libraries = steam::libraries(std::slice::from_ref(&root));
    assert!(libraries.contains(&root));
    assert_eq!(steam::game_dir(&libraries, "4530370"), Some(game));
    assert_eq!(steam::game_dir(&libraries, "1"), None);
}

#[test]
fn launch_options_are_read_per_app() {
    let scratch = Scratch::new();
    let (root, _) = steam_with_game(
        &scratch,
        Some(r#"WINEDLLOVERRIDES="winhttp=n,b" %command%"#),
    );
    let options = steam::launch_options(std::slice::from_ref(&root), "4530370");
    assert_eq!(options.len(), 1);
    assert!(steam::loads_bepinex(&options[0].1));
    let other = steam::launch_options(&[root], "347990");
    assert_eq!(other[0].1, "-novid");
    assert!(!steam::loads_bepinex("-novid"));
    assert!(steam::loads_bepinex(
        "WINEDLLOVERRIDES='winhttp=n,b' gamemoderun %command%"
    ));
}

#[test]
fn a_missing_game_fails_the_first_check() {
    let scratch = Scratch::new();
    let machine = machine(&scratch, scratch.0.join("nowhere"));
    let checks = doctor(&machine, &live(), "fm-mcp");
    let game = check(&checks, "game");
    assert_eq!(game.status, Status::Fail);
    assert!(game.next.as_deref().unwrap().contains("--game-dir"));
    assert!(checks.iter().all(|check| check.name != "plugin"));
}

#[test]
fn doctor_names_each_broken_link_of_a_fresh_install() {
    let scratch = Scratch::new();
    let (root, _) = steam_with_game(&scratch, None);
    let checks = doctor(&machine(&scratch, root), &live(), "/opt/fm mcp/fm-mcp");
    assert_eq!(check(&checks, "game").status, Status::Ok);
    assert_eq!(check(&checks, "bepinex").status, Status::Fail);
    let launch = check(&checks, "launch_options");
    assert_eq!(launch.status, Status::Fail);
    assert!(launch.next.as_deref().unwrap().contains(LAUNCH_OPTION));
    assert_eq!(check(&checks, "interop").status, Status::Warn);
    assert_eq!(check(&checks, "plugin").status, Status::Fail);
    assert_eq!(check(&checks, "bridge").status, Status::Warn);
    assert_eq!(check(&checks, "saves").status, Status::Warn);
    assert_eq!(check(&checks, "skill").status, Status::Warn);
    let client = check(&checks, "mcp_client");
    assert_eq!(
        client.next.as_deref(),
        Some("claude mcp add --scope user fm-scoutr -- '/opt/fm mcp/fm-mcp'")
    );
}

#[test]
fn doctor_passes_a_complete_install() {
    let scratch = Scratch::new();
    let (root, game) = steam_with_game(&scratch, Some(LAUNCH_OPTION));
    install_bepinex_files(&game, BEPINEX_VERSION);
    scratch.write(
        &format!(
            "disk2/SteamLibrary/steamapps/common/Football Manager 27/{}",
            layout::INTEROP
        ),
        "dll",
    );
    scratch.write(
        &format!(
            "disk2/SteamLibrary/steamapps/common/Football Manager 27/{}",
            layout::PLUGIN
        ),
        "dll",
    );
    scratch.write("home/.claude/skills/fm-scoutr-analysis/SKILL.md", SKILL);
    scratch.write(
        "home/.claude.json",
        r#"{"mcpServers":{"fm-scoutr":{"command":"/usr/local/bin/fm-mcp"}}}"#,
    );
    let live = Live {
        bridge: Ok("pong".into()),
        saves: 2,
        newest_save: Some("Career".into()),
    };
    let checks = doctor(&machine(&scratch, root), &live, "fm-mcp");
    let failing: Vec<_> = checks.iter().filter(|c| c.status != Status::Ok).collect();
    assert!(failing.is_empty(), "{failing:?}");
}

#[test]
fn another_bepinex_build_and_a_second_plugin_copy_are_warnings() {
    let scratch = Scratch::new();
    let (root, game) = steam_with_game(&scratch, None);
    install_bepinex_files(&game, "6.0.0-be.791");
    for file in [layout::PLUGIN, layout::LEGACY_PLUGIN] {
        let path = game.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"dll").unwrap();
    }
    let checks = doctor(&machine(&scratch, root), &live(), "fm-mcp");
    let bepinex = check(&checks, "bepinex");
    assert_eq!(bepinex.status, Status::Warn);
    assert!(bepinex.detail.contains("6.0.0-be.791"));
    let plugin = check(&checks, "plugin");
    assert_eq!(plugin.status, Status::Warn);
    assert!(
        plugin
            .next
            .as_deref()
            .unwrap()
            .contains(layout::LEGACY_PLUGIN)
    );
}

#[test]
fn setup_installs_the_plugin_and_skill_and_is_idempotent() {
    let scratch = Scratch::new();
    let (root, game) = steam_with_game(&scratch, Some(LAUNCH_OPTION));
    install_bepinex_files(&game, BEPINEX_VERSION);
    fs::create_dir_all(scratch.0.join("home/.claude")).unwrap();
    let dll = scratch.write("build/FmAgent.dll", "new plugin");
    let machine = machine(&scratch, root);
    let options = SetupOptions {
        plugin: Some(dll),
        ..SetupOptions::default()
    };

    let dry = setup(
        &machine,
        &SetupOptions {
            dry_run: true,
            ..options.clone()
        },
        None,
        false,
    )
    .unwrap();
    assert!(
        dry.iter()
            .any(|step| step.what.contains("install the plugin") && !step.done)
    );
    assert!(!game.join(layout::PLUGIN).exists());

    let steps = setup(&machine, &options, None, false).unwrap();
    assert!(
        steps
            .iter()
            .any(|step| step.what.contains("install the plugin") && step.done)
    );
    assert_eq!(
        fs::read_to_string(game.join(layout::PLUGIN)).unwrap(),
        "new plugin"
    );
    let skill = scratch
        .0
        .join("home/.claude/skills/fm-scoutr-analysis/SKILL.md");
    assert_eq!(fs::read_to_string(skill).unwrap(), SKILL);

    let again = setup(&machine, &options, None, false).unwrap();
    assert!(
        again
            .iter()
            .any(|step| step.what == "plugin already up to date")
    );
    assert!(again.iter().all(|step| !step.what.contains("skill")));
}

#[test]
fn setup_refuses_to_write_into_a_running_game() {
    let scratch = Scratch::new();
    let (root, game) = steam_with_game(&scratch, None);
    install_bepinex_files(&game, BEPINEX_VERSION);
    let dll = scratch.write("build/FmAgent.dll", "plugin");
    let options = SetupOptions {
        plugin: Some(dll),
        ..SetupOptions::default()
    };
    let error = setup(&machine(&scratch, root), &options, None, true).unwrap_err();
    assert!(error.contains("close it"));
    assert!(!game.join(layout::PLUGIN).exists());
}

#[test]
fn setup_leaves_a_home_without_claude_code_alone() {
    let scratch = Scratch::new();
    let (root, game) = steam_with_game(&scratch, None);
    install_bepinex_files(&game, BEPINEX_VERSION);
    let steps = setup(
        &machine(&scratch, root),
        &SetupOptions::default(),
        None,
        false,
    )
    .unwrap();
    assert!(!scratch.0.join("home/.claude").exists());
    assert!(steps.iter().all(|step| !step.what.contains("skill")));
}

#[test]
fn a_zip_that_is_not_the_pinned_bepinex_is_refused() {
    let scratch = Scratch::new();
    let (root, game) = steam_with_game(&scratch, None);
    let zip = scratch.write("fake.zip", "not bepinex");
    let options = SetupOptions {
        bepinex_zip: Some(zip),
        skip_skill: true,
        ..SetupOptions::default()
    };
    let error = setup(&machine(&scratch, root), &options, None, false).unwrap_err();
    assert!(error.contains("SHA-256"), "{error}");
    assert!(!game.join(layout::LOADER).exists());
}

#[test]
fn manual_steps_name_the_launch_option_and_the_client() {
    let scratch = Scratch::new();
    let (root, game) = steam_with_game(&scratch, None);
    install_bepinex_files(&game, BEPINEX_VERSION);
    let steps = manual_steps(&machine(&scratch, root), "fm-mcp");
    assert!(steps.iter().any(|step| step.contains(LAUNCH_OPTION)));
    assert!(steps.iter().any(|step| step.starts_with("claude mcp add")));
}

#[test]
fn a_folder_without_the_game_is_refused_before_anything_is_written() {
    let scratch = Scratch::new();
    let wrong = scratch.0.join("typo/Football Manager 27");
    fs::create_dir_all(&wrong).unwrap();
    let mut machine = machine(&scratch, scratch.0.join("no-steam"));
    machine.game_dir = Some(wrong.clone());

    let checks = doctor(&machine, &live(), "fm-mcp");
    let game = check(&checks, "game");
    assert_eq!(game.status, Status::Fail);
    assert!(game.detail.contains("fm.exe"), "{}", game.detail);

    let error = setup(&machine, &SetupOptions::default(), None, false).unwrap_err();
    assert!(error.contains("not the game folder"), "{error}");
    assert_eq!(fs::read_dir(&wrong).unwrap().count(), 0, "nothing written");
}
