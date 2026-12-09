#!/usr/bin/env python3
"""Borrow a player with an option to buy, follow the deal until he joins, and look at ending it.

Run through experiment-session.py on a save whose transfer window is open. For each target it
previews a loan whose optional future fee (the option to buy) is set, then sends it, and reads
the transfer activity. It advances a day at a time with no answers; a decision naming the
borrowed player is shown with its options and answered with its accept or confirm option, and
another club's offer is rejected, and any other decision is postponed or declined as offer-fixture.py does. Once the player is in the
squad it reads his Actions menu and game_loan_recall's dry run, and with --save NAME writes the
career with game_save_as.
"""

import argparse
import json
import os
from pathlib import Path
import runpy

from mcp_client import McpSession

fixture = runpy.run_path(str(Path(__file__).with_name("offer-fixture.py")))
answer_other, label_has = fixture["answer_other"], fixture["label_has"]

OPTION_TO_BUY = ("opcional", "optional")
ACCEPT = ("aceitar", "confirmar", "concluir", "accept", "confirm", "complete")


def show(tag, value):
    print(tag, json.dumps(value, ensure_ascii=False)[:4000], flush=True)


def option_row(card):
    rows = card.get("loan_terms") or []
    return next((row["type"] for row in rows if label_has({"label": row.get("type")}, OPTION_TO_BUY)), None)


def offer_loan(mcp, name, fee):
    card = mcp.call("game_transfer_offer", {"name": name, "kind": "loan", "apply": False})
    row = option_row(card)
    show("CARD", {k: card.get(k) for k in ("player", "club", "kind", "loan_terms", "error")})
    if not row:
        return False
    terms = [{"type": row, "amount": fee}]
    preview = mcp.call("game_transfer_offer", {"name": name, "kind": "loan", "loan_terms": terms, "apply": False})
    show("PREVIEW", {k: preview.get(k) for k in ("terms_set", "undone", "loan_terms", "error")})
    reread = mcp.call("game_transfer_offer", {"name": name, "kind": "loan", "apply": False})
    show("AFTER PREVIEW", [r for r in reread.get("loan_terms") or [] if r.get("type") == row])
    sent = mcp.call("game_transfer_offer", {"name": name, "kind": "loan", "loan_terms": terms, "apply": True})
    show("SENT", {k: sent.get(k) for k in ("terms_set", "submitted", "pressed", "dialog", "response", "error")})
    show("ACTIVITY", mcp.call("game_transfer_activity_read", {}))
    return bool(sent.get("submitted"))


def answer_deal(mcp, blocker, surname):
    if surname.lower() not in json.dumps(blocker, ensure_ascii=False).lower():
        return False
    show("DEAL", blocker)
    if blocker.get("index") is not None:
        show("DEAL OPTIONS", mcp.call("game_inbox_options", {"index": blocker["index"], "chain": True}))
    options = [o for o in blocker.get("options", []) if o.get("dispatchable") and not o.get("needs_navigation")]
    chosen = [o for o in options if label_has(o, ACCEPT)]
    if blocker.get("index") is None or not chosen:
        return False
    reply = mcp.call("game_inbox_respond", {
        "index": blocker["index"], "option_index": chosen[0]["index"], "apply": True,
        "accept_confirmation": True,
    })
    show("ANSWERED", reply)
    return True


def reject_trade(mcp, blocker):
    """Reject another club's pending offer, so the days can pass."""
    if blocker.get("tool") != "game_trade_offer" or blocker.get("index") is None:
        return False
    show("OFFER OPTIONS", mcp.call("game_inbox_options", {"index": blocker["index"], "chain": True}))
    reply = mcp.call("game_trade_offer", {"index": blocker["index"], "action": "reject", "apply": True})
    show("REJECTED", {k: reply.get(k) for k in ("pressed", "responded", "closed", "error")})
    return not reply.get("error")


def joined(mcp, name):
    menu = mcp.call("game_player_action", {"player": name})
    text = json.dumps(menu, ensure_ascii=False).lower()
    return menu, ("houston" in text and "empréstimo" in text) or "terminar" in text or "end loan" in text or "cancel loan" in text


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("targets", nargs="+", help="players to borrow, tried in order")
    parser.add_argument("--fee", type=int, default=600000, help="the option to buy's future fee in euros")
    parser.add_argument("--days", type=int, default=6)
    parser.add_argument("--save", help="write the career with game_save_as once a player has joined")
    args = parser.parse_args()
    with McpSession(env=dict(os.environ), default_timeout=900.0) as mcp:
        sent = [name for name in args.targets if offer_loan(mcp, name, args.fee)]
        show("OFFERED", sent)
        if not sent:
            return
        for day in range(args.days):
            advanced = mcp.call("game_advance", {"days_or_times": 1, "answer": "none", "apply": True})
            blocker = advanced.get("blocker") or {}
            show(f"DAY {day + 1}", {"stopped": advanced.get("stopped"), "blocker": blocker})
            for _ in range(6):
                if advanced.get("stopped") == "match_day":
                    played = mcp.call("game_match_play", {"apply": True})
                    show("PLAYED", {k: played.get(k) for k in ("score", "result", "error")})
                elif advanced.get("stopped") != "blocked":
                    break
                elif not (any(answer_deal(mcp, blocker, n.split()[-1]) for n in sent)
                        or reject_trade(mcp, blocker) or answer_other(mcp, blocker)):
                    break
                advanced = mcp.call("game_advance", {"days_or_times": 1, "answer": "none", "apply": True})
                blocker = advanced.get("blocker") or {}
                show("AGAIN", {"stopped": advanced.get("stopped"), "blocker": blocker})
            show("ACTIVITY", mcp.call("game_transfer_activity_read", {}))
            for name in sent:
                menu, here = joined(mcp, name)
                show(f"MENU {name}", [a for a in menu.get("actions") or [] if a.get("children") and a["action"] in ("Transferência", "Transfer", "Contrato", "Contract")] or menu.get("error"))
                if here:
                    show("RECALL DRY RUN", mcp.call("game_loan_recall", {"name": name}))
                    if args.save:
                        show("SAVED", mcp.call("game_save_as", {"name": args.save, "apply": True}))
                    return


if __name__ == "__main__":
    main()
