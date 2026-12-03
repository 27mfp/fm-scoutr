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


HERE = Path(__file__).resolve().parent
NAME_FIELDS = {"last_saved_game.xml", "last_saved_career.xml", "last_saved_career_like.xml"}
METHOD_FIELDS = {
    "last_save_method.xml",
    "last_saved_career_method.xml",
    "last_saved_career_like_method.xml",
}
LANGUAGE_FIELDS = {"current_language.xml", "current_db_language.xml"}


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


@contextmanager
def kept_files(files, state):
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
        if env_file.is_file() and processes(session_environment(env_file, {})):
            raise RuntimeError(f"The isolated game is still running. Originals are in {backup}")
        try:
            restore_files(backup)
        except OSError:
            print(f"Preference or plugin restoration failed. Originals are in {backup}", file=sys.stderr)
            raise


def call(env, tool, arguments=None, timeout=30):
    request = {
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": tool, "arguments": arguments or {}},
    }
    run = subprocess.run(
        [env["FM_MCP"]], input=json.dumps(request) + "\n", text=True, env=env,
        stdout=subprocess.PIPE, check=True, timeout=timeout,
    )
    reply = json.loads(run.stdout)["result"]
    result = json.loads(reply["content"][0]["text"])
    if reply.get("isError"):
        raise RuntimeError(f"{tool}: {result}")
    return result


def wait_for(read, accept, seconds, description):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        value = read()
        if accept(value):
            return value
        time.sleep(1)
    raise RuntimeError(f"Timed out waiting for {description}")


def processes(env=None):
    """Match this app or Steam by executable name; restrict cleanup to our test port."""
    owned = []
    for proc in Path("/proc").iterdir():
        if not proc.name.isdecimal():
            continue
        try:
            if proc.stat().st_uid != os.getuid():
                continue
            name = (proc / "comm").read_text().strip()
            if name not in ("steam", "fm.exe"):
                continue
            fields = (proc / "environ").read_bytes().split(b"\0")
        except (FileNotFoundError, ProcessLookupError, PermissionError):
            continue
        if env is None or f"HYPRLAND_INSTANCE_SIGNATURE={env['HYPRLAND_INSTANCE_SIGNATURE']}".encode() in fields:
            owned.append(int(proc.name))
    return owned


def session_environment(path, base):
    # The launcher emits one shell export per line. Parse these assignments without executing them.
    return base | dict(line.removeprefix("export ").split("=", 1) for line in path.read_text().splitlines())


def stop_session(directory, base):
    env_file = directory / "session/mcp-env.sh"
    if env_file.is_file():
        env = session_environment(env_file, base)
        # Close only Steam and FM processes belonging to the nested compositor.
        for pid in processes(env):
            try:
                os.kill(pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
        wait_for(lambda: processes(env), lambda pids: not pids, 45, "the isolated game to exit")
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


def remove_experiment_save(copy):
    for rotated in copy.parent.glob(f"{copy.stem} (*.fm"):
        rotated.unlink()
    copy.unlink(missing_ok=True)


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

    copy = games / f"scoutr-experiment-{uuid4().hex[:12]}.fm"
    fields = NAME_FIELDS | METHOD_FIELDS
    if args.language:
        fields |= LANGUAGE_FIELDS
    files = sorted(preferences / name for name in fields)
    env = os.environ.copy()
    env["FM_LIVE_DIR"] = str(state)
    env["FM_MCP"] = str(Path(env.get("FM_MCP", HERE.parent.parent / "target/debug/fm-mcp")).resolve())
    env["FM_EXPERIMENT_SAVE"] = str(copy)

    installed = None
    if args.plugin:
        if not env.get("FM_GAME_DIR"):
            raise ValueError("Set FM_GAME_DIR to install a candidate plugin")
        game_dir = Path(env["FM_GAME_DIR"])
        installed = game_dir / "BepInEx/plugins/FmAgent/FmAgent.dll"
        if not installed.parent.is_dir():
            raise ValueError(f"Plugin directory missing: {installed.parent}")
        files.append(installed)

    (state / "experiment-save").write_text(str(copy))
    with kept_files(files, state):
        try:
            with source.open("rb") as original, copy.open("xb") as experiment:
                shutil.copyfileobj(original, experiment)
            for path in files:
                if path.name in LANGUAGE_FIELDS:
                    set_preference(path, args.language)
            if installed:
                write_atomic(installed, args.plugin.read_bytes())

            app_id = env.get("FM_STEAM_APP_ID", "4530370")
            subprocess.run([HERE / "isolated-session.sh", "-offline", "-applaunch", app_id], check=True, env=env)
            env_file = state / "session/mcp-env.sh"
            nested = session_environment(env_file, env | {"FM_LIVE_ENV": str(env_file)})
            wait_for(lambda: call(nested, "desktop_window_list"),
                     lambda result: any("Football Manager" in window.get("title", "")
                                        for window in result["value"]),
                     150, "Football Manager on the isolated desktop")
            def main_menu():
                try:
                    return call(nested, "game_state").get("phase") == "main_menu"
                except RuntimeError as error:
                    if "BackendUnavailable" not in str(error) and "backend_unavailable" not in str(error):
                        raise
                    return False

            wait_for(main_menu, bool, 180, "the main menu and test bridge")
            dispatch = call(nested, "game_load_career", {"experiment": copy.stem})
            if not dispatch.get("dispatched") or dispatch.get("save_name") != copy.stem:
                raise RuntimeError(f"The bridge did not verify {copy.name}: {dispatch}")
            wait_for(lambda: call(nested, "game_state"),
                     lambda game: game.get("phase") == "in_game" and game.get("is_processing") is False,
                     180, "the experiment save")
            wait_for(lambda: preference_value(preferences / "last_saved_game.xml").get("value"),
                     lambda name: PureWindowsPath(name).name == copy.name,
                     20, "the game to confirm the loaded save path")
            print(f"Loaded experiment save {copy.name}", flush=True)
            return subprocess.run(args.command, env=nested, check=False).returncode
        finally:
            stop_session(state, env)
            remove_experiment_save(copy)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--recover", type=Path, help="restore originals from an interrupted session directory")
    parser.add_argument("--preferences", type=Path)
    parser.add_argument("--games", type=Path)
    parser.add_argument("--language", choices=("english", "portuguese"))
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
    with (root / "experiment.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if args.recover:
            state = args.recover.resolve()
            if state.parent != root.resolve() or not state.name.startswith("experiment-"):
                parser.error("--recover must name an experiment directory under the live state directory")
            if processes():
                raise RuntimeError("Close Steam and Football Manager before restoring preferences")
            stop_session(state, os.environ.copy())
            file = state / "experiment-save"
            if file.is_file():
                remove_experiment_save(Path(file.read_text()))
            restore_files(state / "backup")
            shutil.rmtree(state)
            return 0
        for manifest in root.glob("experiment-*/backup/manifest.json"):
            raise RuntimeError(f"Originals are still kept under {manifest.parent.parent}. Use --recover")
        # A persistent private directory retains the originals even after an uncatchable failure.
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
