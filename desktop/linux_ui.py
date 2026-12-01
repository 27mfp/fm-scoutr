#!/usr/bin/env python3
"""Drive the Football Manager window on this Hyprland desktop.

The Linux path has no accessibility bridge for a Wine game, so this is the sensor and the hand:
`grim` captures a window, `vptr` sends pointer input, and `wtype` sends keyboard input.
Everything refuses to act unless the target window is visible on
its monitor and the point is inside it — a stray click lands in whatever the user has in front.

    ./linux_ui.py windows
    ./linux_ui.py capture --title Football --out /tmp/fm.png
    ./linux_ui.py click --title Football --x 478 --y 490
    ./linux_ui.py key --title Football --key Return
    ./linux_ui.py type --title Football --text "hello"
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
import time
from pathlib import Path

BUTTON = "mouse:272"  # BTN_LEFT
VPTR = Path(__file__).with_name("vptr")  # virtual pointer, built from vptr.c


def hyprctl(*args: str) -> str:
    result = subprocess.run(["hyprctl", *args], capture_output=True, text=True, check=True)
    return result.stdout


def eval_lua(expression: str) -> str:
    return subprocess.run(
        ["hyprctl", "eval", expression], capture_output=True, text=True
    ).stdout.strip()


def windows() -> list[dict]:
    return json.loads(hyprctl("-j", "clients"))


def monitors() -> list[dict]:
    return json.loads(hyprctl("-j", "monitors"))


def find(title: str) -> dict:
    matches = [w for w in windows() if title.lower() in w.get("title", "").lower()]
    if not matches:
        sys.exit(f"no window matching {title!r}")
    if len(matches) > 1:
        names = ", ".join(w["title"] for w in matches)
        sys.exit(f"{title!r} matches several windows: {names}")
    return matches[0]


def active_workspace(monitor_id: int) -> int:
    for monitor in monitors():
        if monitor["id"] == monitor_id:
            return monitor["activeWorkspace"]["id"]
    return -1


def focus_window(address: str) -> None:
    """Focus a window by address under either config manager.

    The compositor this runs against may be the session's own (a Lua config, where
    `hyprctl eval` is the way to reach `hl.dsp.focus`) or a plain nested one started
    with a `.conf` (no Lua config manager, so `eval` is refused and only the legacy
    `focuswindow` dispatcher exists). Each refuses the other's form, so both are
    sent and whatever applies answers; the caller waits for `activewindow`.
    """
    subprocess.run(
        ["hyprctl", "dispatch", f"focuswindow address:{address}"],
        capture_output=True, text=True,
    )
    subprocess.run(
        ["hyprctl", "eval", f'hl.dispatch(hl.dsp.focus({{window="address:{address}"}}))'],
        capture_output=True, text=True,
    )


def ensure_visible(window: dict) -> None:
    """Bring the window's workspace to its monitor and focus the window."""
    address = window["address"]
    focus_window(address)
    for _ in range(20):
        if active_workspace(window["monitor"]) == window["workspace"]["id"]:
            current = json.loads(hyprctl("-j", "activewindow"))
            if current.get("address") == address:
                return
        time.sleep(0.15)
    sys.exit(f"could not bring {window['title']!r} to the front")


def inside(window: dict, x: int, y: int) -> bool:
    left, top = window["at"]
    width, height = window["size"]
    return left <= x < left + width and top <= y < top + height


def layout_extent() -> tuple[int, int]:
    width = height = 0
    for monitor in monitors():
        width = max(width, monitor["x"] + monitor["width"])
        height = max(height, monitor["y"] + monitor["height"])
    return width, height


GUEST = (1920, 1080)  # the resolution the game renders at


def guest_to_window(window: dict, gx: int, gy: int) -> tuple[int, int]:
    """Map a point of the game's own screen onto the window, honouring the letterbox bars."""
    width, height = window["size"]
    scale = min(width / GUEST[0], height / GUEST[1])
    offset_x = (width - GUEST[0] * scale) / 2
    offset_y = (height - GUEST[1] * scale) / 2
    return int(offset_x + gx * scale), int(offset_y + gy * scale)


def click(window: dict, x: int, y: int) -> None:
    """Click at window-local coordinates, after proving the point is in that window."""
    ensure_visible(window)
    window = find(window["title"])  # geometry can change while the workspace switches
    global_x, global_y = window["at"][0] + x, window["at"][1] + y
    if not inside(window, global_x, global_y):
        sys.exit(f"{x},{y} is outside {window['title']!r} ({window['size']})")

    if VPTR.is_file():
        # A virtual pointer is a separate device: the physical cursor never moves, so the person
        # at the keyboard cannot steal the click between the move and the button press.
        width, height = layout_extent()
        result = subprocess.run(
            [str(VPTR), str(global_x), str(global_y), str(width), str(height), "left"],
            capture_output=True, text=True,
        )
        if result.returncode != 0:
            sys.exit(f"virtual pointer failed: {result.stderr.strip() or result.returncode}")
        return

    eval_lua(f'hl.dispatch(hl.dsp.cursor.move({{x={global_x},y={global_y}}}))')
    time.sleep(0.1)
    for state in ("down", "up"):
        eval_lua(
            f'hl.dispatch(hl.dsp.send_key_state({{mods="",key="{BUTTON}",state="{state}"}}))'
        )
        time.sleep(0.08)


def capture(window: dict, out: Path) -> Path:
    ensure_visible(window)
    window = find(window["title"])
    left, top = window["at"]
    width, height = window["size"]
    subprocess.run(
        ["grim", "-g", f"{left},{top} {width}x{height}", str(out)], check=True
    )
    return out


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["windows", "capture", "click", "key", "type"])
    parser.add_argument("--title", default="Football Manager")
    parser.add_argument("--x", type=int)
    parser.add_argument("--y", type=int)
    parser.add_argument("--guest-x", type=int, help="x in the game's own 1920x1080 screen")
    parser.add_argument("--guest-y", type=int, help="y in the game's own 1920x1080 screen")
    parser.add_argument("--key")
    parser.add_argument("--mods", default="")
    parser.add_argument("--text")
    parser.add_argument("--out", default="/tmp/fm-scoutr-capture.png")
    args = parser.parse_args()

    if args.action == "windows":
        print(json.dumps([
            {
                "address": window["address"],
                "title": window["title"],
                "workspace": window["workspace"]["id"],
                "monitor": window["monitor"],
                "x": window["at"][0], "y": window["at"][1],
                "width": window["size"][0], "height": window["size"][1],
                "hidden": window.get("hidden", False),
            }
            for window in windows()
        ]))
        return

    window = find(args.title)
    if args.action == "capture":
        path = capture(window, Path(args.out))
        window = find(window["title"])
        print(json.dumps({
            "path": str(path),
            "window": window["title"],
            "x": window["at"][0], "y": window["at"][1],
            "width": window["size"][0], "height": window["size"][1],
        }))
    elif args.action == "click":
        if args.guest_x is not None and args.guest_y is not None:
            x, y = guest_to_window(window, args.guest_x, args.guest_y)
        elif args.x is not None and args.y is not None:
            x, y = args.x, args.y
        else:
            sys.exit("click needs --x/--y or --guest-x/--guest-y")
        click(window, x, y)
        print(json.dumps({"ok": True, "x": args.x, "y": args.y}))
    elif args.action == "key":
        if not args.key:
            sys.exit("key needs --key")
        ensure_visible(window)
        command = ["wtype"]
        for modifier in args.mods.lower().split("+"):
            modifier = modifier.strip()
            if modifier:
                command.extend(["-M", {"super": "logo", "control": "ctrl"}.get(modifier, modifier)])
        subprocess.run([*command, "-k", args.key], check=True)
        print(json.dumps({"ok": True, "key": args.key, "mods": args.mods}))
    elif args.action == "type":
        if not args.text:
            sys.exit("type needs --text")
        ensure_visible(window)
        subprocess.run(["wtype", args.text], check=True)
        print(json.dumps({"ok": True, "text": args.text}))


if __name__ == "__main__":
    main()
