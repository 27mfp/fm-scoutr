#!/usr/bin/env python3
"""Live probe, on a disposable copy of an MLS career: the answers to a trade request, then a cash
offer for the same player.

Opens PLAYER's trade request ("Pedir para trocar para outras equipas da MLS"), prints the
SpeakTo bindings of its action (title and ActionResponseValue), sends it with game_trade_offer
action shop, and advances day by day, rejecting the offer already pending, until new "propose
trade" messages name the player. Once the game has finished processing, it reads those messages
again and tries game_trade_offer, game_inbox_open_action and an Advance preview on them.

Then it offers the player to clubs outside MLS and advances up to seven more days. Every trade
that blocks Advance is rejected; the first cash offer (kind transfer) is read, a counteroffer at
twice its fee is previewed (apply false) and sent (apply true). Run it through
experiment-session.py.

usage: mls-replies-probe.py [PLAYER]
"""

import json
import os
import runpy
import socket
import sys
import time
from pathlib import Path

from mcp_client import McpSession

probe = runpy.run_path(str(Path(__file__).with_name("mls-trade-probe.py")))
show, call, inbox, transfer_folder = probe["show"], probe["call"], probe["inbox"], probe["transfer_folder"]


def bridge(request, timeout=60.0):
    request = {"id": 1, **request}
    with socket.create_connection(
        ("127.0.0.1", int(os.environ.get("FM_BRIDGE_PORT", "27128"))), timeout=timeout
    ) as sock:
        sock.sendall((json.dumps(request) + "\n").encode())
        buf = b""
        while not buf.endswith(b"\n"):
            chunk = sock.recv(65536)
            if not chunk:
                break
            buf += chunk
    return json.loads(buf.decode() or "{}")


def print_bindings():
    for name in ("NewsResponseOptionalButtons", None):
        request = {"op": "ui_bindings", "record_has": ["ActionTitle", "ActionResponseValue"]}
        if name:
            request["filter"] = name
        reply = bridge(request)
        records = [
            (r.get("record", {}).get("ActionTitle"), r.get("record", {}).get("ActionResponseValue"))
            for r in reply.get("records") or []
        ]
        show(f"bindings {name}", records or reply, 3000)


def idle(mcp):
    for _ in range(120):
        if mcp.call("game_state", {}).get("is_processing") is False:
            return
        time.sleep(1)


def proposals(mcp, surname, known):
    return [
        m for m in inbox(mcp)
        if m.get("id") not in known and surname in (m.get("body") or "")
        and m.get("action") == 71
    ]


def follow_answers(mcp, surname, known):
    for day in range(6):
        advanced = call(mcp, "game_advance", {"days_or_times": 1, "answer": "none", "apply": True}, 1500)
        found = proposals(mcp, surname, known)
        if found:
            print("answers on day", day + 1, [m.get("title") for m in found], flush=True)
            idle(mcp)
            time.sleep(5)
            for message in proposals(mcp, surname, known):
                show("  again", {k: message.get(k) for k in
                                 ("index", "title", "action", "can_respond", "responded", "read")}, 600)
                call(mcp, "game_trade_offer", {"message_id": message["id"]}, 3000)
                call(mcp, "game_inbox_open_action", {"index": message["index"]}, 3000)
            call(mcp, "game_advance", {"days_or_times": 1, "answer": "none"}, 3000)
            return
        blocker = advanced.get("blocker") or {}
        if blocker.get("tool") == "game_trade_offer" and blocker.get("id"):
            call(mcp, "game_trade_offer", {"message_id": blocker["id"], "action": "reject", "apply": True}, 1500)
    print("no answers for", surname, flush=True)


def euros(offer):
    cost = offer.get("transfer_cost") or {}
    return cost.get("euros")


def hunt_cash_offer(mcp, player):
    call(mcp, "game_player_offer_to_clubs", {"name": player, "apply": True}, 1500)
    for day in range(7):
        advanced = call(mcp, "game_advance", {"days_or_times": 1, "answer": "none", "apply": True}, 1500)
        blocker = advanced.get("blocker") or {}
        if blocker.get("tool") != "game_trade_offer" or not blocker.get("id"):
            continue
        offer = call(mcp, "game_trade_offer", {"message_id": blocker["id"]}, 5000)
        if offer.get("kind") != "transfer":
            call(mcp, "game_trade_offer", {"message_id": blocker["id"], "action": "reject", "apply": True}, 1500)
            continue
        print("CASH OFFER on day", day + 1, flush=True)
        fee = euros(offer)
        if not fee:
            print("no fee read", flush=True)
            return
        counter = {"message_id": blocker["id"], "action": "counter", "fee": int(fee) * 2}
        call(mcp, "game_trade_offer", counter, 6000)
        call(mcp, "game_trade_offer", counter | {"apply": True}, 6000)
        return
    print("no cash offer", flush=True)


def main():
    path = os.environ.get("FM_EXPERIMENT_SAVE")
    if not path or not Path(path).name.startswith("scoutr-experiment-"):
        sys.exit("run through experiment-session.py so the save is a disposable copy")
    player = sys.argv[1] if len(sys.argv) > 1 else "Duncan McGuire"
    surname = player.split()[-1]
    with McpSession(env=dict(os.environ), default_timeout=300.0) as mcp:
        known = {m.get("id") for m in inbox(mcp)}
        menu = call(mcp, "game_player_action", {"player": player}, 600)
        folder, children = transfer_folder(menu)
        trade = [c.get("action") for c in children
                 if any(w in (c.get("action") or "").lower() for w in ("troca", "trade"))]
        if not trade:
            sys.exit(f"no trade entry in {folder}")
        call(mcp, "game_player_action", {"player": player, "path": [folder, trade[0]], "apply": True}, 1500)
        print_bindings()
        call(mcp, "game_trade_offer", {"action": "shop", "apply": True}, 600)
        follow_answers(mcp, surname, known)
        hunt_cash_offer(mcp, player)


if __name__ == "__main__":
    main()
