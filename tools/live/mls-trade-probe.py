#!/usr/bin/env python3
"""Live probe, on a disposable copy of an MLS career: the MLS-only transfer entries.

Reads PLAYER's action menu and prints the transfer folder's entries. Runs the entry asking for
a trade to other MLS teams, reads the card it opens with game_trade_offer, sends it with action
shop (apply false, then true) and reads the menu back; a card left open is closed by its
BackButton. Then sends the offer to clubs outside MLS (apply false, then true
with no club chosen) and reads the menu back; the offer removes the trade entry too, so it goes
second. Last, sets and reads back the Bolas Paradas
fields with game_set_pieces_manage. Run it through experiment-session.py.

With --follow, it stops after the trade request and advances day by day (up to six), rejecting
any offer already pending, until a message new since the start names PLAYER; it prints every new
message.

--control follows the same days without running the trade request, to tell its answers from
offers that would have come anyway.

usage: mls-trade-probe.py [PLAYER] [pt|en] [--follow | --control]
"""

import json
import os
import sys
import time
from pathlib import Path

from mcp_client import McpSession


def show(label, value, limit=5000):
    print(label, json.dumps(value, ensure_ascii=False)[:limit], flush=True)


def call(mcp, tool, arguments, limit=5000):
    reply = mcp.call(tool, arguments)
    show(f"{tool} {json.dumps(arguments, ensure_ascii=False)}", reply, limit)
    return reply


def transfer_folder(menu):
    for entry in menu.get("actions") or []:
        children = entry.get("children") or []
        if any("MLS" in (c.get("action") or "") for c in children):
            return entry.get("action"), children
    return None, []


def inbox(mcp):
    return call(mcp, "game_inbox_list", {}, 600).get("messages") or []


def follow_offers(mcp, surname, known):
    """Advance day by day until a message that was not in the inbox before the request names
    the player. Offers that were already pending (the fixture's own) are rejected to go on."""
    for day in range(6):
        advanced = call(mcp, "game_advance", {"days_or_times": 1, "answer": "none", "apply": True}, 1500)
        new = [m for m in inbox(mcp) if m.get("id") not in known]
        for message in new:
            show("  new", {k: message.get(k) for k in ("title", "body", "action", "can_respond")}, 600)
        if any(surname in (m.get("title") or "") + (m.get("body") or "") for m in new):
            print("NEW MESSAGE FOR", surname, "on day", day + 1, flush=True)
            for message in new:
                if surname in (message.get("title") or "") + (message.get("body") or ""):
                    call(mcp, "game_trade_offer", {"message_id": message["id"]}, 4000)
            return
        known.update(m.get("id") for m in new)
        blocker = advanced.get("blocker") or {}
        if blocker.get("tool") == "game_trade_offer" and blocker.get("id"):
            call(mcp, "game_trade_offer", {"message_id": blocker["id"], "action": "reject", "apply": True}, 1500)
    print("no new message for", surname, flush=True)


def main():
    path = os.environ.get("FM_EXPERIMENT_SAVE")
    if not path or not Path(path).name.startswith("scoutr-experiment-"):
        sys.exit("run through experiment-session.py so the save is a disposable copy")
    player = sys.argv[1] if len(sys.argv) > 1 else "Duncan McGuire"
    english = len(sys.argv) > 2 and sys.argv[2] == "en"
    control = "--control" in sys.argv
    follow = "--follow" in sys.argv or control
    with McpSession(env=dict(os.environ), default_timeout=300.0) as mcp:
        known = {m.get("id") for m in inbox(mcp)} if follow else set()
        menu = call(mcp, "game_player_action", {"player": player}, 8000)
        folder, children = transfer_folder(menu)
        print("folder", folder, [(c.get("action"), c.get("enabled")) for c in children], flush=True)
        if not folder:
            return
        trade = [c.get("action") for c in children
                 if "MLS" in (c.get("action") or "") and c.get("action") and
                 any(w in c["action"].lower() for w in ("troca", "trade"))]
        for entry in [] if control else trade:
            call(mcp, "game_player_action", {"player": player, "path": [folder, entry], "apply": True}, 6000)
            call(mcp, "game_state", {}, 3000)
            call(mcp, "game_trade_offer", {}, 6000)
            call(mcp, "game_trade_offer", {"action": "shop"}, 3000)
            call(mcp, "game_trade_offer", {"action": "shop", "apply": True}, 6000)
            again = call(mcp, "game_player_action", {"player": player}, 20000)
            print("transfer after shop", [c.get("action") for e in again.get("actions") or []
                  if e.get("action") == folder for c in e.get("children") or []], flush=True)
            if "TradeOfferTool" not in call(mcp, "game_state", {}, 3000).get("open_panels", []):
                continue
            back = call(mcp, "game_ui_find", {"name": "BackButton"}, 3000)
            buttons = [b for b in back.get("matches", []) if b.get("shown") and b.get("enabled")]
            if len(buttons) == 1:
                call(mcp, "game_ui_press", {"path": buttons[0]["path"], "apply": True}, 2000)
                time.sleep(3)
            call(mcp, "game_state", {}, 3000)
        if follow:
            follow_offers(mcp, player.split()[-1], known)
            return
        call(mcp, "game_player_offer_to_clubs", {"name": player}, 3000)
        call(mcp, "game_player_offer_to_clubs", {"name": player, "apply": True}, 3000)
        again = call(mcp, "game_player_action", {"player": player}, 20000)
        print("transfer after offer", [c.get("action") for e in again.get("actions") or []
              if e.get("action") == folder for c in e.get("children") or []], flush=True)
        corner, folder_type, aim = (("Corners", "Free Kicks / Wide", "Far Post") if english
                                    else ("Cantos", "Livres / Largo", "2º Poste"))
        call(mcp, "game_set_pieces_manage", {}, 6000)
        call(mcp, "game_set_pieces_manage", {"set_piece_type": corner, "scenario": "attacking",
             "delivery": "inswinging", "aim_for": aim}, 6000)
        call(mcp, "game_set_pieces_manage", {"set_piece_type": corner, "scenario": "attacking",
             "delivery": "inswinging", "aim_for": aim, "apply": True}, 6000)
        call(mcp, "game_set_pieces_manage", {}, 6000)
        call(mcp, "game_set_pieces_manage", {"set_piece_type": folder_type, "apply": True}, 6000)
        call(mcp, "game_set_pieces_manage", {}, 6000)


if __name__ == "__main__":
    main()
