#!/usr/bin/env python3
"""Play an experiment career on until an incoming offer is pending, then save it as a fixture.

Advance sends the assistant to press conferences and match days are played with the game's
instant result. On the disposable copy, a decision no game tool handles (a player asking to
talk, deadline day, an injury) gets a silent answer that postpones it, declines it or costs
nothing, and each choice is printed. A decision with a tool, an offer above all, is never
answered. Before writing, the fixture is checked to stop on the same offer with no answers
sent, as the career smoke test advances. It is written with game_save_as, which refuses a name
already on this machine.
"""

import argparse
import json
import os
from pathlib import Path
import runpy
import time

from mcp_client import McpSession

smoke = runpy.run_path(str(Path(__file__).with_name("career-smoke.py")))
checked_call, advance_through_busy = smoke["checked_call"], smoke["advance_through_busy"]


NEUTRAL = ("mais tarde", "adiar", "later", "postpone", "delay")
# Accepting can open a flow Advance does not drive: "Participar" on deadline day left the inbox
# undelivered (live 2026-12-07).
DECLINE = ("rejeitar", "recusar", "reject", "decline", "ignore", "ignorar")
# A decision with neither, such as an injury ("Deixar para fisioterapeuta (gratuito)" or an
# injection that costs money), takes the free option.
FREE = ("gratuito", "free of charge", "(free)")


def label_has(option, words):
    return any(word in str(option.get("label", "")).lower() for word in words)


def answer_other(mcp, blocker):
    """Answer a decision no game tool handles by postponing it, else declining it, else for free.

    Only for building a fixture from a disposable copy: the choice shapes that career, so each
    one is printed for the record. A blocker naming a tool (game_trade_offer and the rest) is
    refused.
    """
    options = [
        option for option in blocker.get("options", [])
        if option.get("dispatchable") and not option.get("needs_navigation")
    ]
    print(f"Decision: {json.dumps(blocker, ensure_ascii=False)}", flush=True)
    if blocker.get("tool") or blocker.get("index") is None or not options:
        return False
    chosen = next(
        (match for words in (NEUTRAL, DECLINE, FREE) if (match := [o for o in options if label_has(o, words)])),
        [],
    )
    if not chosen:
        return False
    option = chosen[0]
    checked_call(mcp, "game_inbox_respond", {
        "index": blocker["index"], "option_index": option["index"], "apply": True,
        "accept_confirmation": True,
    })
    print(f"Answered {blocker.get('title')!r} with {option.get('label')!r}", flush=True)
    return True


def list_players(mcp, transfer, loan):
    """Invite offers: transfer-list players at an asking price, loan-list others."""
    for spec in transfer:
        player, _, price = spec.partition(":")
        args = {"name": player, "transfer_status": "Na lista de transferências", "apply": True}
        if price:
            args["asking_price"] = int(price)
        reply = checked_call(mcp, "game_transfer_status", args)
        print(f"Transfer-listed {player}: {reply.get('transfer_status') or reply}", flush=True)
    for player in loan:
        reply = checked_call(mcp, "game_transfer_status", {
            "name": player, "loan_status": "Disponível para empréstimo", "apply": True,
        })
        print(f"Loan-listed {player}: {reply.get('loan_status') or reply}", flush=True)


def confirm_offer_first(mcp, blocker):
    """Check that Advance with no answers stops on the same offer, as the career smoke test runs it."""
    again = checked_call(mcp, "game_advance", {"days_or_times": 1, "answer": "none", "apply": True})
    if again.get("stopped") != "blocked" or (again.get("blocker") or {}).get("id") != blocker.get("id"):
        raise RuntimeError(f"Advance with no answers did not stop on the offer first: {again.get('stopped')}")


def report_state(mcp):
    """Print where the game is and whether its inbox reads now, to tell a late game from a stuck one."""
    for _ in range(6):
        state = mcp.call("game_state")
        inbox = mcp.call("game_inbox_list", {})
        print(
            f"State: flow {state.get('flow_state')}, processing {state.get('is_processing')}, "
            f"panels {state.get('open_panels')}; inbox "
            f"{(inbox.get('error') or {}).get('message') or len(inbox.get('messages', []))}",
            flush=True,
        )
        time.sleep(10)


def build_fixture(mcp, name, matches, days=5, max_answers=12, max_busy=5, transfer=(), loan=()):
    state = checked_call(mcp, "game_state")
    if state.get("phase") != "in_game" or state.get("is_live_match") is not False:
        raise RuntimeError("The experiment career must be loaded outside a live match.")
    list_players(mcp, transfer, loan)

    played = answered = busy = 0
    while True:
        try:
            advanced = advance_through_busy(mcp, {"days_or_times": days, "answer": "press_conference"})
        except RuntimeError:
            report_state(mcp)
            raise
        if advanced.get("inbox_error"):
            print(f"Inbox late: {advanced['inbox_error']}", flush=True)
        stopped, blocker = advanced.get("stopped"), advanced.get("blocker") or {}
        if stopped == "blocked" and blocker.get("tool") == "game_trade_offer":
            print(f"Offer pending: {blocker.get('title')} (message id {blocker.get('id')})", flush=True)
            confirm_offer_first(mcp, blocker)
            break
        if stopped == "match_day":
            if played >= matches:
                raise RuntimeError(f"No incoming offer after {played} matches.")
            result = checked_call(mcp, "game_match_play", {"apply": True})
            played += 1
            print(f"Played match {played}: {result.get('score') or result.get('result') or 'done'}", flush=True)
            continue
        if stopped == "max_continues":
            busy = 0
            continue
        if stopped == "busy":
            busy += 1
            if busy > max_busy:
                report_state(mcp)
                raise RuntimeError(f"Advance stopped busy {busy} times in a row.")
            continue
        if stopped == "blocked" and answered < max_answers and answer_other(mcp, blocker):
            answered += 1
            continue
        raise RuntimeError(
            f"Advance stopped on {stopped}: {blocker.get('title') or advanced.get('next_step')}"
        )

    saved = checked_call(mcp, "game_save_as", {"name": name, "apply": True})
    print(f"Fixture saved as {name}: {saved.get('path') or saved}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("name", help="the new save's name; refused if a save already has it")
    parser.add_argument("--matches", type=int, default=6, help="matches to play before giving up")
    parser.add_argument("--transfer-list", action="append", default=[], metavar="NAME[:PRICE]",
                        help="put a player on the transfer list first (Portuguese labels)")
    parser.add_argument("--loan-list", action="append", default=[], metavar="NAME",
                        help="make a player available for loan first (Portuguese labels)")
    args = parser.parse_args()
    path = os.environ.get("FM_EXPERIMENT_SAVE")
    if not path or not os.environ.get("FM_LIVE_ENV") or not Path(path).name.startswith("scoutr-experiment-"):
        parser.error("run through experiment-session.py so the source save is a disposable copy")
    try:
        with McpSession(env=dict(os.environ), default_timeout=600.0) as mcp:
            build_fixture(mcp, args.name, args.matches,
                          transfer=args.transfer_list, loan=args.loan_list)
    except (OSError, RuntimeError) as error:
        parser.exit(1, f"offer-fixture: {error}\n")


if __name__ == "__main__":
    main()
