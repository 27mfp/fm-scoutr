#!/usr/bin/env python3
"""List the accessibility tree of a running application through AT-SPI.

This is the portable sensor for a native Linux build: every visible control arrives with its
role, label, states and the actions it exposes, which is what an agent needs to act by identity
instead of by pixel.

    ./atspi_probe.py                 # which applications are on the bus
    ./atspi_probe.py --app Football  # dump that application's tree
    ./atspi_probe.py --app Football --filter button,menu  # only those roles
"""

from __future__ import annotations

import argparse
import sys

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402


def apps() -> list:
    desktop = Atspi.get_desktop(0)
    return [desktop.get_child_at_index(i) for i in range(desktop.get_child_count())]


def name_of(node) -> str:
    try:
        return node.get_name() or ""
    except Exception:
        return ""


def describe(node, depth: int, out: list, filters: set[str], limit: int) -> None:
    if len(out) >= limit:
        return
    try:
        role = node.get_role_name()
    except Exception:
        return
    if filters and role not in filters:
        for i in range(node.get_child_count()):
            describe(node.get_child_at_index(i), depth, out, filters, limit)
        return

    states = node.get_state_set()
    flags = [s for s in (
        "enabled", "visible", "showing", "focusable", "focused", "checked", "sensitive",
        "selectable", "selected", "editable",
    ) if states.contains(getattr(Atspi.StateType, s.upper(), -1))]

    actions = []
    try:
        action = node.get_action_iface()
        if action:
            actions = [action.get_action_name(i) for i in range(action.get_action_count())]
    except Exception:
        pass

    try:
        text = node.get_text_iface()
        content = text.get_text(0, -1) if text else ""
    except Exception:
        content = ""

    extents = node.get_extents(Atspi.CoordType.SCREEN)

    out.append({
        "depth": depth,
        "role": role,
        "name": name_of(node),
        "text": content[:400],
        "states": flags,
        "actions": actions,
        "x": extents.x, "y": extents.y, "w": extents.width, "h": extents.height,
    })

    for i in range(node.get_child_count()):
        describe(node.get_child_at_index(i), depth + 1, out, filters, limit)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--app", help="substring of the application name")
    parser.add_argument("--filter", default="", help="comma separated roles to keep")
    parser.add_argument("--limit", type=int, default=4000)
    args = parser.parse_args()

    found = apps()
    if not args.app:
        for app in found:
            print(f"{name_of(app)!r:40} children={app.get_child_count()}")
        if not found:
            print("no accessible application on the bus", file=sys.stderr)
        return

    matches = [a for a in found if args.app.lower() in name_of(a).lower()]
    if not matches:
        print(f"no application matching {args.app!r}; on the bus: "
              f"{[name_of(a) for a in found]}", file=sys.stderr)
        raise SystemExit(1)

    filters = {f.strip() for f in args.filter.split(",") if f.strip()}
    for app in matches:
        print(f"## {name_of(app)}")
        out: list[dict] = []
        describe(app, 0, out, filters, args.limit)
        for row in out:
            pad = "  " * row["depth"]
            extra = f" actions={row['actions']}" if row["actions"] else ""
            text = f" text={row['text']!r}" if row["text"] else ""
            print(f"{pad}{row['role']:<18} {row['name']!r}{text}{extra} "
                  f"[{row['x']},{row['y']} {row['w']}x{row['h']}]")


if __name__ == "__main__":
    main()
