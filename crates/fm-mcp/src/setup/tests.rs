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
        "\"AppState\"\n{\n\t\"appid\"\t\t\"4530370\"\n\t\"installdir\"\t\t\"Football Manager 27\"\n\t\"buildid\"\t\t\"26797085\"\n}\n",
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
        is_windows: false,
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
    // No localconfig.vdf at all -> Warn (not Fail) saying the file was not found (#54).
    let launch = check(&checks, "launch_options");
    assert_eq!(launch.status, Status::Warn);
    assert!(
        launch.detail.contains("localconfig.vdf"),
        "{}",
        launch.detail
    );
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

    // When localconfig.vdf IS present without WINEDLLOVERRIDES -> Fail.
    let s2 = Scratch::new();
    let (root2, _) = steam_with_game(&s2, Some("-novid"));
    let checks2 = doctor(&machine(&s2, root2), &live(), "fm-mcp");
    assert_eq!(check(&checks2, "launch_options").status, Status::Fail);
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
    scratch.write("build/FmAgent.build", "26797085\n");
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
        GameState::Closed,
    )
    .unwrap();
    assert!(
        dry.iter()
            .any(|step| step.what.contains("install the plugin") && !step.done)
    );
    assert!(!game.join(layout::PLUGIN).exists());

    let steps = setup(&machine, &options, None, GameState::Closed).unwrap();
    assert!(
        steps
            .iter()
            .any(|step| step.what.contains("install the plugin") && step.done)
    );
    assert_eq!(
        fs::read_to_string(game.join(layout::PLUGIN)).unwrap(),
        "new plugin"
    );
    assert_eq!(
        fs::read_to_string(game.join(layout::PLUGIN_BUILD)).unwrap(),
        "26797085\n"
    );
    let skill = scratch
        .0
        .join("home/.claude/skills/fm-scoutr-analysis/SKILL.md");
    assert_eq!(fs::read_to_string(skill).unwrap(), SKILL);

    let again = setup(&machine, &options, None, GameState::Closed).unwrap();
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
    let error = setup(&machine(&scratch, root), &options, None, GameState::Running).unwrap_err();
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
        GameState::Closed,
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
    let error = setup(&machine(&scratch, root), &options, None, GameState::Closed).unwrap_err();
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

    let error = setup(&machine, &SetupOptions::default(), None, GameState::Closed).unwrap_err();
    assert!(error.contains("not the game folder"), "{error}");
    assert_eq!(fs::read_dir(&wrong).unwrap().count(), 0, "nothing written");
}

/// A fake `/proc` with one process per command line.
fn fake_proc(scratch: &Scratch, cmdlines: &[&str]) -> PathBuf {
    for (pid, cmdline) in cmdlines.iter().enumerate() {
        scratch.write(
            &format!("proc/{}/cmdline", 100 + pid),
            &cmdline.replace(' ', "\0"),
        );
    }
    fs::create_dir_all(scratch.0.join("proc")).unwrap();
    scratch.0.join("proc")
}

#[test]
fn the_game_is_found_running_by_its_folder_not_its_name() {
    let scratch = Scratch::new();
    let game = Path::new("/games/MyFM/fm27");
    let other = Path::new("/games/Other");
    let linux = fake_proc(&scratch, &["bash", "wine /games/MyFM/fm27/fm.exe"]);
    assert_eq!(game_state_in(&linux, game), GameState::Running);
    assert_eq!(game_state_in(&linux, other), GameState::Closed);

    let wine = Scratch::new();
    let proc = fake_proc(&wine, &["Z:\\GAMES\\myfm\\FM27\\FM.EXE"]);
    assert_eq!(game_state_in(&proc, game), GameState::Running);

    // The name check stays as a second signal.
    let named = Scratch::new();
    let proc = fake_proc(&named, &["proton /x/Football Manager 27/fm.exe"]);
    assert_eq!(game_state_in(&proc, other), GameState::Running);
}

#[test]
fn a_game_that_cannot_be_looked_for_is_unknown() {
    let scratch = Scratch::new();
    let missing = scratch.0.join("no-proc");
    assert_eq!(game_state_in(&missing, Path::new("/g")), GameState::Unknown);
}

#[test]
fn setup_fails_closed_when_the_game_state_is_unknown() {
    let scratch = Scratch::new();
    let (root, game) = steam_with_game(&scratch, None);
    install_bepinex_files(&game, BEPINEX_VERSION);
    let dll = scratch.write("build/FmAgent.dll", "plugin");
    let mut options = SetupOptions {
        plugin: Some(dll),
        ..SetupOptions::default()
    };
    let machine = machine(&scratch, root);
    let error = setup(&machine, &options, None, GameState::Unknown).unwrap_err();
    assert!(error.contains("--game-closed"), "{error}");
    assert!(!game.join(layout::PLUGIN).exists());

    options.dry_run = true;
    assert!(setup(&machine, &options, None, GameState::Unknown).is_ok());
    options.dry_run = false;
    options.game_closed = true;
    setup(&machine, &options, None, GameState::Unknown).unwrap();
    assert!(game.join(layout::PLUGIN).is_file());
}

#[test]
fn a_merge_keeps_the_users_settings_and_replaces_the_rest() {
    let scratch = Scratch::new();
    let game = scratch.0.join("game");
    scratch.write("game/BepInEx/config/BepInEx.cfg", "mine");
    scratch.write("game/doorstop_config.ini", "mine");
    scratch.write("game/winhttp.dll", "old");
    scratch.write("new/BepInEx/config/BepInEx.cfg", "default");
    scratch.write("new/BepInEx/config/Fresh.cfg", "default");
    scratch.write("new/doorstop_config.ini", "default");
    scratch.write("new/winhttp.dll", "new");
    scratch.write("new/BepInEx/core/BepInEx.Unity.IL2CPP.dll", "core");

    let mut kept = Vec::new();
    merge_tree(&scratch.0.join("new"), Path::new(""), &game, &mut kept).unwrap();
    let read = |path: &str| fs::read_to_string(game.join(path)).unwrap();
    assert_eq!(read("BepInEx/config/BepInEx.cfg"), "mine");
    assert_eq!(read("doorstop_config.ini"), "mine");
    assert_eq!(read("BepInEx/config/Fresh.cfg"), "default");
    assert_eq!(read("winhttp.dll"), "new");
    assert_eq!(read("BepInEx/core/BepInEx.Unity.IL2CPP.dll"), "core");
    kept.sort();
    assert_eq!(kept, ["BepInEx/config/BepInEx.cfg", "doorstop_config.ini"]);
}

#[test]
fn a_broken_archive_leaves_the_game_folder_untouched() {
    let scratch = Scratch::new();
    let game = scratch.0.join("game");
    fs::create_dir_all(&game).unwrap();
    let zip = scratch.write("bad.zip", "not a zip");
    // The SHA-256 check refuses it first; either way nothing reaches the game folder.
    assert!(install_bepinex(&game, Some(&zip)).is_err());
    assert_eq!(fs::read_dir(&game).unwrap().count(), 0);
}

#[test]
fn missing_tools_are_named_before_anything_is_created() {
    let scratch = Scratch::new();
    let bin = scratch.0.join("bin");
    fs::create_dir_all(&bin).unwrap();
    // Native Rust SHA-256 + ZIP extraction mean only curl is needed when downloading BepInEx.
    let error = check_tools(bin.as_os_str(), false).unwrap_err();
    assert!(error.contains("curl"), "{error}");
    assert!(!error.contains("unzip"), "{error}");
    assert!(!error.contains("sha256sum"), "{error}");

    // With --bepinex-zip, no external tools are required at all!
    check_tools(bin.as_os_str(), true).unwrap();
}

#[test]
fn the_scratch_folder_is_private_and_unique() {
    use std::os::unix::fs::PermissionsExt as _;
    let a = PrivateDir::new().unwrap();
    let b = PrivateDir::new().unwrap();
    assert_ne!(a.0, b.0);
    assert_eq!(
        fs::metadata(&a.0).unwrap().permissions().mode() & 0o777,
        0o700
    );
}

#[test]
fn a_failed_write_leaves_no_temporary_file() {
    let scratch = Scratch::new();
    // The target is a non-empty folder, so the final rename fails.
    scratch.write("dir/target/inner", "x");
    let target = scratch.0.join("dir/target");
    assert!(write_file(&target, b"bytes").is_err());
    assert!(!scratch.0.join("dir/.target.fm-mcp-new").exists());
}

#[test]
fn the_client_check_reads_the_servers_not_any_mention() {
    let json = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
    assert!(registers_fm_mcp(&json(
        r#"{"mcpServers":{"fm":{"command":"/home/me/bin/fm-mcp"}}}"#
    )));
    assert!(registers_fm_mcp(&json(
        r#"{"projects":{"/p":{"mcpServers":{"x":{"command":"sh","args":["-c","C:\\tools\\fm-mcp.exe"]}}}}}"#
    )));
    assert!(!registers_fm_mcp(&json(
        r#"{"note":"fm-mcp is great","mcpServers":{"other":{"command":"fm-mcp-notes"}}}"#
    )));
    assert!(!registers_fm_mcp(&json("{}")));
}

#[test]
fn an_install_dir_that_leaves_the_library_is_refused() {
    let scratch = Scratch::new();
    let library = scratch.0.join("lib");
    fs::create_dir_all(library.join("steamapps/common")).unwrap();
    fs::create_dir_all(scratch.0.join("outside")).unwrap();
    for (installdir, found) in [
        ("../../../outside", false),
        ("/tmp", false),
        ("", false),
        ("Game", true),
    ] {
        fs::create_dir_all(library.join("steamapps/common/Game")).unwrap();
        scratch.write(
            "lib/steamapps/appmanifest_1.acf",
            &format!("\"AppState\"\n{{\n\t\"installdir\"\t\t\"{installdir}\"\n}}\n"),
        );
        let dir = steam::game_dir(std::slice::from_ref(&library), "1");
        assert_eq!(dir.is_some(), found, "{installdir:?}");
    }
}

#[test]
fn setup_keeps_user_edited_skill_unless_force_skill_is_passed() {
    let scratch = Scratch::new();
    let (root, game) = steam_with_game(&scratch, Some(LAUNCH_OPTION));
    install_bepinex_files(&game, BEPINEX_VERSION);
    let skill_path = scratch.write(
        "home/.claude/skills/fm-scoutr-analysis/SKILL.md",
        "# my customized skill\n",
    );
    let machine = machine(&scratch, root);

    let kept = setup(&machine, &SetupOptions::default(), None, GameState::Closed).unwrap();
    assert!(
        kept.iter()
            .any(|s| s.what.contains("kept your edited") && s.what.contains("--force-skill")),
        "{kept:?}"
    );
    assert_eq!(
        fs::read_to_string(&skill_path).unwrap(),
        "# my customized skill\n"
    );

    let forced = setup(
        &machine,
        &SetupOptions {
            force_skill: true,
            ..SetupOptions::default()
        },
        None,
        GameState::Closed,
    )
    .unwrap();
    assert!(
        forced.iter().any(|s| s.what.contains("install the")),
        "{forced:?}"
    );
    assert_eq!(fs::read_to_string(&skill_path).unwrap(), SKILL);
}

#[test]
fn doctor_skips_launch_options_on_windows_and_warns_on_build_mismatch() {
    let scratch = Scratch::new();
    let (root, game) = steam_with_game(&scratch, None);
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
    scratch.write(
        &format!(
            "disk2/SteamLibrary/steamapps/common/Football Manager 27/{}",
            layout::PLUGIN_BUILD
        ),
        "99999999\n",
    );
    let mut win_machine = machine(&scratch, root);
    win_machine.is_windows = true;
    let checks = doctor(&win_machine, &live(), "fm-mcp.exe");
    assert!(
        checks.iter().all(|c| c.name != "launch_options"),
        "Windows doctor should skip launch_options: {checks:?}"
    );
    let manual = manual_steps(&win_machine, "fm-mcp.exe");
    assert!(
        manual.iter().all(|s| !s.contains("WINEDLLOVERRIDES")),
        "Windows manual_steps should omit WINEDLLOVERRIDES: {manual:?}"
    );
    let plugin = check(&checks, "plugin");
    assert_eq!(plugin.status, Status::Warn);
    assert!(plugin.detail.contains("99999999"), "{}", plugin.detail);
    assert!(plugin.detail.contains("26797085"), "{}", plugin.detail);
}

#[test]
fn flatpak_steam_root_and_windows_helpers_work() {
    let roots = fm_core::saves::steam_roots_from(Some(Path::new("/home/u")), None, None);
    assert!(
        roots.contains(&PathBuf::from(
            "/home/u/.var/app/com.valvesoftware.Steam/.local/share/Steam"
        )),
        "{roots:?}"
    );
    let reg = "\r\nHKEY_CURRENT_USER\\Software\\Valve\\Steam\r\n    SteamPath    REG_SZ    c:/program files (x86)/steam\r\n";
    assert_eq!(
        fm_core::saves::parse_windows_reg_steam_path(reg),
        Some(PathBuf::from("c:/program files (x86)/steam"))
    );
    assert_eq!(
        parse_windows_tasklist("\"fm.exe\",\"1234\",\"Console\",\"1\",\"450,000 K\"\r\n"),
        GameState::Running
    );
    assert_eq!(
        parse_windows_tasklist(
            "INFO: No tasks are running which match the specified criteria.\r\n"
        ),
        GameState::Closed
    );
}
