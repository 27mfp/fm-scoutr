#!/usr/bin/env python3
"""Run an MCP probe against an experiment save on the isolated desktop."""

import argparse
from contextlib import contextmanager
import fcntl
import json
import os
from pathlib import Path, PureWindowsPath
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from uuid import uuid4
import xml.etree.ElementTree as ET

from mcp_client import BridgeError, bridge_request


HERE = Path(__file__).resolve().parent
NAME_FIELDS = {"last_saved_game.xml", "last_saved_career.xml", "last_saved_career_like.xml"}
METHOD_FIELDS = {
    "last_save_method.xml",
    "last_saved_career_method.xml",
    "last_saved_career_like_method.xml",
}
LANGUAGE_FIELDS = {"current_language.xml", "current_db_language.xml"}
VALID_LANGUAGES = ("english", "portuguese")
GAME_PROCS = {"fm.exe", "reaper", "wineserver"}
STEAM_PROCS = {"steam", "steamwebhelper"}
ALL_SESSION_PROCS = STEAM_PROCS | GAME_PROCS


def preference_value(path):
    value = ET.parse(path).find("./*[@id='value']")
    if value is None or value.get("value") is None:
        raise ValueError(f"{path} has no preference value")
    return value


def set_preference(path, value):
    tree = ET.parse(path)
    tree.find("./*[@id='value']").set("value", value)
    write_atomic(path, ET.tostring(tree.getroot()))


def write_atomic(path, data):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as staged:
        temp = Path(staged.name)
        try:
            staged.write(data)
            staged.close()
            if path.exists():
                shutil.copymode(path, temp)
            temp.replace(path)
        finally:
            temp.unlink(missing_ok=True)


def restore_files(backup):
    manifest = json.loads((backup / "manifest.json").read_text())
    for name, kept in manifest.items():
        target = Path(name)
        if kept is None:
            target.unlink(missing_ok=True)
        else:
            write_atomic(target, (backup / kept).read_bytes())
    shutil.rmtree(backup)


def ensure_no_unrecovered_backups(root):
    for manifest in root.glob("experiment-*/backup/manifest.json"):
        raise RuntimeError(f"Originals are still kept under {manifest.parent.parent}. Use --recover")


@contextmanager
def kept_files(files, state, app_id="4530370"):
    backup = state / "backup"
    backup.mkdir()
    manifest = {}
    for number, path in enumerate(files):
        if path.is_file():
            kept = backup / str(number)
            shutil.copy2(path, kept)
            manifest[str(path)] = kept.name
        else:
            manifest[str(path)] = None
    (backup / "manifest.json").write_text(json.dumps(manifest, indent=2))
    try:
        yield
    finally:
        env_file = state / "session/mcp-env.sh"
        if env_file.is_file() and matching_processes(
            env=session_environment(env_file, {}),
            names=ALL_SESSION_PROCS,
            app_id=app_id,
        ):
            raise RuntimeError(f"The isolated game is still running. Originals are in {backup}")
        try:
            restore_files(backup)
        except OSError:
            print(f"Preference or plugin restoration failed. Originals are in {backup}", file=sys.stderr)
            raise


def wait_for(read, accept, seconds, description, interval=0.25):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        value = read()
        if accept(value):
            return value
        time.sleep(interval)
    raise RuntimeError(f"Timed out waiting for {description}")


def desktop_windows(env):
    """Query open windows on the nested Hyprland compositor directly via hyprctl."""
    try:
        run = subprocess.run(
            ["hyprctl", "-j", "clients"],
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            check=False,
            timeout=5,
        )
    except subprocess.TimeoutExpired:
        return []
    if run.returncode != 0 or not run.stdout.strip():
        return []
    try:
        return json.loads(run.stdout)
    except ValueError:
        return []


def matching_processes(env=None, names=None, app_id=None):
    """Return PIDs owned by this user matching executable name (and optional session/app_id)."""
    wanted = names if names is not None else ("steam", "fm.exe")
    sig_needle = (
        f"HYPRLAND_INSTANCE_SIGNATURE={env['HYPRLAND_INSTANCE_SIGNATURE']}".encode()
        if env is not None
        else None
    )
    app_needle = f"SteamAppId={app_id}".encode() if app_id is not None else None
    owned = []
    uid = os.getuid()
    for proc in Path("/proc").iterdir():
        if not proc.name.isdecimal():
            continue
        try:
            if proc.stat().st_uid != uid:
                continue
            name = (proc / "comm").read_text().strip()
            if name not in wanted and app_needle is None:
                continue
            fields = (proc / "environ").read_bytes().split(b"\0")
        except (FileNotFoundError, ProcessLookupError, PermissionError):
            continue
        if sig_needle is not None and sig_needle not in fields:
            continue
        if name in wanted or (app_needle is not None and app_needle in fields):
            owned.append(int(proc.name))
    return owned


def processes(env=None):
    """Match this app or Steam by executable name; restrict cleanup to our test session."""
    return matching_processes(env=env, names=("steam", "fm.exe"))


def session_environment(path, base):
    # The launcher emits one shell export per line. Parse these assignments without executing them.
    return base | dict(line.removeprefix("export ").split("=", 1) for line in path.read_text().splitlines())


def _send_sigterm(pids, signalled):
    for pid in pids:
        if pid in signalled:
            continue
        signalled.add(pid)
        try:
            os.kill(pid, signal.SIGTERM)
        except ProcessLookupError:
            pass


def stop_game(env, app_id="4530370", seconds=35):
    """Stop FM 27 and wait for fm.exe, reaper, wineserver and any SteamAppId process to exit."""
    signalled = set()

    def poll():
        fm_pids = matching_processes(env=env, names=("fm.exe",))
        if fm_pids:
            _send_sigterm(fm_pids, signalled)
        remaining = matching_processes(env=env, names=GAME_PROCS, app_id=app_id)
        if remaining and not fm_pids:
            # Handle Ctrl-C or failure during Proton startup before fm.exe has spawned.
            _send_sigterm(remaining, signalled)
        return remaining

    wait_for(poll, lambda pids: not pids, seconds, "Football Manager and Proton processes to exit", interval=0.25)


def mapped_shm_names(proc_root=Path("/proc"), uid=None):
    """Collect /dev/shm filenames currently mapped or open by any process owned by uid."""
    active = set()
    uid = os.getuid() if uid is None else uid
    for proc in proc_root.iterdir():
        if not proc.name.isdecimal():
            continue
        try:
            if proc.stat().st_uid != uid:
                continue
            with (proc / "maps").open("r", encoding="utf-8", errors="ignore") as maps:
                for line in maps:
                    if "/dev/shm/" in line:
                        active.add(line.split("/dev/shm/", 1)[1].strip().split()[0])
        except OSError:
            pass
        try:
            for fd in (proc / "fd").iterdir():
                try:
                    target = os.readlink(fd)
                    if target.startswith("/dev/shm/"):
                        active.add(target.removeprefix("/dev/shm/").split()[0])
                except OSError:
                    pass
        except OSError:
            pass
    return active


def cleanup_orphan_shm(shm_dir=Path("/dev/shm"), proc_root=Path("/proc"), uid=None):
    """Unlink orphaned Steam shared-memory segments when no Steam/FM/Proton process is running.

    Steam killed on session exit leaks ~50 MB of u<uid>-Shm_* files per run; left unchecked they
    fill /dev/shm and trigger SIGBUS (BUS_ADRERR) in steam-runtime-launch-client and Hyprland.
    """
    uid = os.getuid() if uid is None else uid
    if proc_root == Path("/proc") and matching_processes(names=ALL_SESSION_PROCS):
        return 0
    if not shm_dir.is_dir():
        return 0
    active = mapped_shm_names(proc_root, uid=uid)
    prefix = f"u{uid}-Shm_"
    ipc_name = f"u{uid}-ValveIPCSharedObj-Steam"
    removed = 0
    for entry in shm_dir.iterdir():
        name = entry.name
        if not (name.startswith(prefix) or name == ipc_name):
            continue
        if name in active:
            continue
        try:
            if entry.stat().st_uid != uid:
                continue
            entry.unlink()
            removed += 1
        except OSError:
            pass
    return removed


def stop_session(directory, base, app_id="4530370"):
    env_file = directory / "session/mcp-env.sh"
    if env_file.is_file():
        env = session_environment(env_file, base)
        # Stage 1: stop FM 27 and its Proton wrapper first so preferences flush cleanly.
        try:
            stop_game(env, app_id=app_id, seconds=25)
        except RuntimeError:
            pass
        # Stage 2: ask Steam to exit gracefully so it unlinks its own /dev/shm segments;
        # bound to 15 s before falling back to SIGTERM on any remaining session process.
        if matching_processes(env=env, names=STEAM_PROCS):
            try:
                subprocess.run(
                    ["steam", "-shutdown"],
                    env=env,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    timeout=10,
                    check=False,
                )
            except (OSError, subprocess.SubprocessError):
                pass
            try:
                wait_for(
                    lambda: matching_processes(env=env, names=ALL_SESSION_PROCS, app_id=app_id),
                    lambda pids: not pids,
                    15,
                    "isolated Steam and game to shut down",
                    interval=0.25,
                )
            except RuntimeError:
                pass
        # Stage 3: unconditional fallback SIGTERM + wait if ANY Steam/FM/Proton process remains.
        remaining = matching_processes(env=env, names=ALL_SESSION_PROCS, app_id=app_id)
        if remaining:
            signalled = set()

            def terminate_remaining():
                pids = matching_processes(env=env, names=ALL_SESSION_PROCS, app_id=app_id)
                _send_sigterm(pids, signalled)
                return pids

            wait_for(
                terminate_remaining,
                lambda pids: not pids,
                30,
                "all isolated Steam and game processes to exit",
                interval=0.25,
            )
    pid_file = directory / "session/hyprland.pid"
    if pid_file.is_file():
        pid = int(pid_file.read_text())
        config = str(directory / "hyprland.conf").encode()
        try:
            if config in Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0"):
                os.kill(pid, signal.SIGTERM)
        except (FileNotFoundError, ProcessLookupError):
            pass
    marker = Path("/tmp/fm-scoutr-isolated-current")
    if marker.is_file() and marker.read_text().strip() == str(directory / "session"):
        marker.unlink()
    cleanup_orphan_shm()


def remove_experiment_save(copy):
    for rotated in copy.parent.glob(f"{copy.stem} (*.fm"):
        rotated.unlink()
    copy.unlink(missing_ok=True)


def record_experiment_save(state, copy):
    record = state / "experiment-save"
    with record.open("a", encoding="utf-8") as handle:
        handle.write(f"{copy}\n")


def recorded_experiment_saves(state):
    record = state / "experiment-save"
    if not record.is_file():
        return []
    return [Path(line.strip()) for line in record.read_text(encoding="utf-8").splitlines() if line.strip()]


def parse_languages(language, languages_csv):
    """Return ordered list of languages to run ([None] when no override was requested)."""
    if language and languages_csv:
        raise ValueError("Pass either --language or --languages, not both")
    if languages_csv:
        parsed = []
        for item in languages_csv.split(","):
            lang = item.strip().lower()
            if not lang:
                continue
            if lang not in VALID_LANGUAGES:
                raise ValueError(f"Unsupported language {lang!r}; choose from {VALID_LANGUAGES}")
            if lang not in parsed:
                parsed.append(lang)
        if not parsed:
            raise ValueError("--languages needs at least one language")
        return parsed
    return [language]


def wait_and_load_save(nested, copy, preferences):
    wait_for(
        lambda: desktop_windows(nested),
        lambda windows: any("Football Manager" in window.get("title", "") for window in windows),
        150,
        "Football Manager on the isolated desktop",
        interval=0.25,
    )

    last_menu = [None]

    def main_menu():
        try:
            # Poll at 1 s with timeout > TcpBridge's 20 s ReplyTimeout so cold-boot asset loads
            # are never starved by rapid Resources.FindObjectsOfTypeAll calls or abandoned requests.
            game = bridge_request("game_state", env=nested, connect_timeout=1.0, timeout=25.0)
            last_menu[0] = {
                "phase": game.get("phase"),
                "last_save_loadable": game.get("last_save_loadable"),
            }
            return game.get("phase") == "main_menu" and game.get("last_save_loadable") is True
        except (OSError, BridgeError) as exc:
            last_menu[0] = str(exc)
            return False

    try:
        wait_for(main_menu, bool, 180, "the main menu and test bridge", interval=1.0)
    except RuntimeError as exc:
        raise RuntimeError(f"{exc} (last: {last_menu[0]})") from exc

    dispatch = bridge_request(
        "load_experiment_save",
        env=nested,
        connect_timeout=2.0,
        timeout=30.0,
        experiment=copy.stem,
    )
    if not dispatch.get("dispatched") or dispatch.get("save_name") != copy.stem:
        raise RuntimeError(f"The bridge did not verify {copy.name}: {dispatch}")

    last_load = [None]

    def loaded():
        try:
            game = bridge_request("game_state", env=nested, connect_timeout=1.0, timeout=25.0)
            last_load[0] = {
                "phase": game.get("phase"),
                "is_processing": game.get("is_processing"),
            }
            return game.get("phase") == "in_game" and game.get("is_processing") is False
        except (OSError, BridgeError) as exc:
            last_load[0] = str(exc)
            return False

    try:
        wait_for(loaded, bool, 180, "the experiment save", interval=1.0)
    except RuntimeError as exc:
        raise RuntimeError(f"{exc} (last: {last_load[0]})") from exc
    wait_for(
        lambda: preference_value(preferences / "last_saved_game.xml").get("value"),
        lambda name: PureWindowsPath(name).name == copy.name,
        20,
        "the game to confirm the loaded save path",
        interval=0.15,
    )
    print(f"Loaded experiment save {copy.name}", flush=True)


def run_experiment(args, state):
    source, preferences = args.save.resolve(), args.preferences.resolve()
    if not source.is_file() or source.suffix.lower() != ".fm":
        raise ValueError("Choose a .fm save")
    games = args.games.resolve()
    if not games.is_dir() or games.name != "games" or games.parent.parent.name != "Sports Interactive":
        raise ValueError("Choose the local Documents/Sports Interactive/<game>/games directory")
    if preferences.parent.name != "Preferences" or not preferences.name.startswith("version "):
        raise ValueError("Choose the active Preferences/version N directory")
    last_save = preference_value(preferences / "last_saved_game.xml").get("value")
    if PureWindowsPath(last_save).stem.startswith("scoutr-experiment-"):
        raise ValueError("The most recent save already names an experiment. Restore its preferences first")
    preference_value(preferences / "last_save_method.xml")
    if processes():
        raise RuntimeError("Steam or Football Manager is already running. The experiment requires its own Steam session")

    languages = parse_languages(args.language, args.languages)
    fields = NAME_FIELDS | METHOD_FIELDS
    if any(lang is not None for lang in languages):
        fields |= LANGUAGE_FIELDS
    files = sorted(preferences / name for name in fields)
    env = os.environ.copy()
    env["FM_LIVE_DIR"] = str(state)
    env["FM_MCP"] = str(Path(env.get("FM_MCP", HERE.parent.parent / "target/debug/fm-mcp")).resolve())
    app_id = env.get("FM_STEAM_APP_ID", "4530370")

    installed = None
    if args.plugin:
        if not env.get("FM_GAME_DIR"):
            raise ValueError("Set FM_GAME_DIR to install a candidate plugin")
        game_dir = Path(env["FM_GAME_DIR"])
        installed = game_dir / "BepInEx/plugins/FmAgent/FmAgent.dll"
        if not installed.parent.is_dir():
            raise ValueError(f"Plugin directory missing: {installed.parent}")
        files.append(installed)

    cleanup_orphan_shm()
    copies = []
    with kept_files(files, state, app_id=app_id):
        try:
            if installed:
                write_atomic(installed, args.plugin.read_bytes())

            nested = None
            for index, lang in enumerate(languages):
                copy = games / f"scoutr-experiment-{uuid4().hex[:12]}.fm"
                copies.append(copy)
                record_experiment_save(state, copy)
                with source.open("rb") as original, copy.open("xb") as experiment:
                    shutil.copyfileobj(original, experiment)

                if lang is not None:
                    for path in files:
                        if path.name in LANGUAGE_FIELDS:
                            set_preference(path, lang)
                            if preference_value(path).get("value") != lang:
                                raise RuntimeError(f"Failed to verify {path.name} = {lang}")

                if index == 0:
                    subprocess.run(
                        [HERE / "isolated-session.sh", "-offline", "-applaunch", app_id],
                        check=True,
                        env=env,
                    )
                    env_file = state / "session/mcp-env.sh"
                    nested = session_environment(env_file, env | {"FM_LIVE_ENV": str(env_file)})
                else:
                    # Verify the nested offline Steam is still running before handing off the
                    # second launch (avoid starting a fresh online Steam without WINEDLLOVERRIDES).
                    if not matching_processes(env=nested, names=("steam",)):
                        raise RuntimeError(
                            f"Isolated Steam exited before launching language {lang!r}; refusing to start a new Steam instance"
                        )
                    subprocess.run(
                        ["steam", "-applaunch", app_id],
                        env=nested,
                        stdout=subprocess.DEVNULL,
                        stderr=subprocess.DEVNULL,
                        timeout=30,
                        check=True,
                    )

                wait_and_load_save(nested, copy, preferences)
                probe_env = nested | {"FM_EXPERIMENT_SAVE": str(copy)}
                if lang is not None:
                    probe_env["FM_EXPERIMENT_LANGUAGE"] = lang
                command = [arg.replace("{language}", lang or "") for arg in args.command]
                rc = subprocess.run(command, env=probe_env, check=False).returncode
                if rc != 0:
                    return rc
                if index + 1 < len(languages):
                    stop_game(nested, app_id=app_id)
            return 0
        finally:
            stop_session(state, env, app_id=app_id)
            for copy in copies:
                remove_experiment_save(copy)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--recover", type=Path, help="restore originals from an interrupted session directory")
    parser.add_argument("--preferences", type=Path)
    parser.add_argument("--games", type=Path)
    parser.add_argument("--language", choices=VALID_LANGUAGES)
    parser.add_argument("--languages", help="comma-separated languages reusing one nested Steam session (e.g. english,portuguese)")
    parser.add_argument("--plugin", type=Path)
    parser.add_argument("save", type=Path, nargs="?")
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if args.command[:1] == ["--"]:
        args.command.pop(0)
    if not args.recover and not all((args.preferences, args.games, args.save, args.command)):
        parser.error("pass --preferences, --games, a save and a probe command")

    root = Path(os.environ.get("XDG_STATE_HOME", Path.home() / ".local/state")) / "fm-scoutr/live"
    root.mkdir(parents=True, exist_ok=True)
    app_id = os.environ.get("FM_STEAM_APP_ID", "4530370")
    with (root / "experiment.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if args.recover:
            state = args.recover.resolve()
            if state.parent != root.resolve() or not state.name.startswith("experiment-"):
                parser.error("--recover must name an experiment directory under the live state directory")
            if processes():
                raise RuntimeError("Close Steam and Football Manager before restoring preferences")
            stop_session(state, os.environ.copy(), app_id=app_id)
            for saved in recorded_experiment_saves(state):
                remove_experiment_save(saved)
            backup = state / "backup"
            if backup.is_dir():
                restore_files(backup)
            shutil.rmtree(state)
            return 0

        ensure_no_unrecovered_backups(root)
        state = Path(tempfile.mkdtemp(prefix="experiment-", dir=root))
        try:
            return run_experiment(args, state)
        finally:
            if not (state / "backup").exists():
                shutil.rmtree(state)


def interrupted(number, _frame):
    raise SystemExit(128 + number)


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGHUP, interrupted)
    try:
        sys.exit(main())
    except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
