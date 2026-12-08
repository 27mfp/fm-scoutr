#!/usr/bin/env python3
"""Live proof, on a disposable copy: set-piece edits that need a pointer (`ui_pointer`).

Reads the set-piece routine, switches the routine by its toggle and back, drags one instruction
slot onto another, and drags one set-piece category onto another in the priorities, printing every
reply. Every edit is a real write on the experiment copy only; each drag is followed by the drag
back when it moved something. Run it through experiment-session.py.

usage: set-piece-pointer.py [SLOT TO_SLOT]
"""

import json
import os
import sys
from pathlib import Path

from mcp_client import McpSession


def show(label, value):
    print(label, json.dumps(value, ensure_ascii=False)[:4000], flush=True)


def call(mcp, tool, arguments):
    reply = mcp.call(tool, arguments)
    show(f"{tool} {json.dumps(arguments, ensure_ascii=False)}", reply)
    return reply


def main():
    path = os.environ.get("FM_EXPERIMENT_SAVE")
    if not path or not Path(path).name.startswith("scoutr-experiment-"):
        sys.exit("run through experiment-session.py so the save is a disposable copy")
    slot, to_slot = (sys.argv[1:3] + ["A1", "C1"])[:2] if len(sys.argv) > 2 else ("A1", "C1")
    with McpSession(env=dict(os.environ), default_timeout=300.0) as mcp:
        first = call(mcp, "game_set_piece_routine", {})
        if len(first.get("routines") or []) < 2:
            call(mcp, "game_set_piece_routine", {"action": "duplicate", "apply": True})
        for routine in (1, 2, 1):
            call(mcp, "game_set_piece_routine", {"routine": routine, "apply": True})
        moved = call(mcp, "game_set_piece_routine",
                     {"action": "drag", "slot": slot, "to_slot": to_slot, "apply": True})
        if "error" not in moved:
            call(mcp, "game_set_piece_routine",
                 {"action": "drag", "slot": to_slot, "to_slot": slot, "apply": True})
        read = call(mcp, "game_set_piece_priorities", {})
        read = read.get("lists") or read
        order = read.get("category_order") or []
        names = [c.get("category") if isinstance(c, dict) else c for c in order]
        names = [n for n in names if n]
        if len(names) >= 3:
            first, second = names[1], names[2]
            dragged = call(mcp, "game_set_piece_priorities",
                           {"action": "drag", "category": first, "to_category": second,
                            "apply": True})
            if "error" not in dragged:
                call(mcp, "game_set_piece_priorities",
                     {"action": "drag", "category": first, "to_category": second,
                      "apply": True})
        players = read.get("ranking") or read.get("players") or []
        names = [p.get("player") for p in players if isinstance(p, dict) and p.get("player")]
        if len(names) >= 2:
            dragged = call(mcp, "game_set_piece_priorities",
                           {"action": "drag", "player": names[0], "to_player": names[1],
                            "apply": True})
            if "error" not in dragged:
                call(mcp, "game_set_piece_priorities",
                     {"action": "drag", "player": names[0], "to_player": names[1],
                      "apply": True})


if __name__ == "__main__":
    main()
