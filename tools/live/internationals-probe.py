#!/usr/bin/env python3
"""Live proof, on a disposable copy: set a called-up player's international participation restrictions.

Reads the called-up internationals, runs game_internationals_manage's dry run for PLAYER (or the
first called-up player), sets the option INSTRUCTION (a label, or an index; default the last
option), then runs the dry run again and reads the internationals panel back. Every write is on
the experiment copy only. Run it through experiment-session.py on a save with an active call-up,
such as "Tiago Ramos - Houston convocatoria".

usage: internationals-probe.py [PLAYER] [INSTRUCTION]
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
    with McpSession(env=dict(os.environ), default_timeout=300.0) as mcp:
        called = call(mcp, "game_internationals_read", {})
        players = called.get("players") or []
        player = sys.argv[1] if len(sys.argv) > 1 else ((players[0].get("player") or players[0].get("name")) if players else None)
        if not player:
            sys.exit("no called-up player")
        dry = call(mcp, "game_internationals_manage", {"player": player})
        options = dry.get("options") or []
        if not options:
            sys.exit("the dry run listed no options")
        choice = sys.argv[2] if len(sys.argv) > 2 else len(options) - 1
        if isinstance(choice, str) and choice.isdigit():
            choice = int(choice)
        call(mcp, "game_internationals_manage", {"player": player, "instruction": choice})
        call(mcp, "game_internationals_manage", {"player": player, "instruction": choice, "apply": True})
        call(mcp, "game_internationals_manage", {"player": player})
        call(mcp, "game_internationals_read", {})


if __name__ == "__main__":
    main()
