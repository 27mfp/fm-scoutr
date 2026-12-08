#!/usr/bin/env python3
"""Answer one inbox decision with a chosen option on an experiment career, then record Advance.

Plays on like offer-fixture.py (press conferences to the assistant, match days by the instant
result, other decisions postponed, declined or taken for free, offers declined). When a blocker's
title contains TITLE, it answers that decision with the option whose label contains OPTION, then
calls game_advance a few more times and prints game_state between them. Only for a disposable copy:
every choice shapes that career, so each one is printed.
"""

import argparse
import json
import os
from pathlib import Path
import runpy
import time

from mcp_client import McpSession

fixture = runpy.run_path(str(Path(__file__).with_name("offer-fixture.py")))
checked_call, answer_other = fixture["checked_call"], fixture["answer_other"]
DECLINE = fixture["DECLINE"]


def state_line(mcp):
    state = mcp.call("game_state")
    return (
        f"flow {state.get('flow_state')}, processing {state.get('is_processing')}, "
        f"phase {state.get('phase')}, panels {state.get('open_panels')}"
    )


def decline_offer(mcp, blocker):
    """Turn an incoming offer down through its silent "Rejeitar" / "Reject" so the run goes on."""
    options = [
        o for o in blocker.get("options", [])
        if o.get("dispatchable") and any(w in str(o.get("label", "")).lower() for w in DECLINE)
    ]
    if blocker.get("index") is None or not options:
        return False
    checked_call(mcp, "game_inbox_respond", {
        "index": blocker["index"], "option_index": options[0]["index"], "apply": True,
        "accept_confirmation": True,
    })
    print(f"Declined offer {blocker.get('title')!r}", flush=True)
    return True


def answer_target(mcp, blocker, option_text):
    option = next(
        (o for o in blocker.get("options", [])
         if option_text.lower() in str(o.get("label", "")).lower()),
        None,
    )
    if option is None or not option.get("dispatchable") or option.get("needs_navigation"):
        raise RuntimeError(f"{blocker.get('title')!r} offers no silent {option_text!r}: {blocker.get('options')}")
    reply = mcp.call("game_inbox_respond", {
        "index": blocker["index"], "option_index": option["index"], "apply": True,
        "accept_confirmation": True,
    })
    print(f"Answered {blocker.get('title')!r} with {option.get('label')!r}: {json.dumps(reply, ensure_ascii=False)[:400]}", flush=True)


def probe(mcp, title, option_text, matches, after):
    played = answered = 0
    while True:
        advanced = checked_call(mcp, "game_advance", {"days_or_times": 5, "answer": "press_conference", "apply": True})
        stopped, blocker = advanced.get("stopped"), advanced.get("blocker") or {}
        if stopped == "blocked" and title.lower() in str(blocker.get("title", "")).lower():
            print(f"Target: {json.dumps(blocker, ensure_ascii=False)[:600]}", flush=True)
            break
        if stopped == "match_day":
            if played >= matches:
                raise RuntimeError(f"No {title!r} after {played} matches.")
            result = checked_call(mcp, "game_match_play", {"apply": True})
            played += 1
            print(f"Played match {played}: {result.get('score') or 'done'}", flush=True)
            continue
        if stopped in {"max_continues", "busy"}:
            continue
        if stopped == "blocked" and answered < 15:
            if blocker.get("tool") == "game_trade_offer" and decline_offer(mcp, blocker):
                answered += 1
                continue
            if answer_other(mcp, blocker):
                answered += 1
                continue
        raise RuntimeError(f"Advance stopped on {stopped}: {blocker.get('title') or advanced.get('next_step')}")

    answer_target(mcp, blocker, option_text)
    for step in range(after):
        print(f"Before advance {step + 1}: {state_line(mcp)}", flush=True)
        started = time.monotonic()
        advanced = mcp.call("game_advance", {"days_or_times": 1, "answer": "press_conference", "apply": True})
        took = time.monotonic() - started
        if "error" in advanced:
            print(f"Advance {step + 1} failed after {took:.0f} s: {advanced['error'].get('message')}", flush=True)
            for _ in range(6):
                time.sleep(10)
                print(f"  then: {state_line(mcp)}", flush=True)
            continue
        print(
            f"Advance {step + 1} ({took:.0f} s): stopped {advanced.get('stopped')}, "
            f"continues {advanced.get('continues')}, flow {advanced.get('flow_state')}, "
            f"blocker {(advanced.get('blocker') or {}).get('title')}, "
            f"inbox_error {advanced.get('inbox_error')}, next {advanced.get('next_step')}",
            flush=True,
        )
        if advanced.get("stopped") == "blocked":
            blocker = advanced.get("blocker") or {}
            if not (answer_other(mcp, blocker) or (blocker.get("tool") == "game_trade_offer" and decline_offer(mcp, blocker))):
                print("Stopped on a decision the probe does not answer.", flush=True)
                return
        if advanced.get("stopped") == "match_day":
            print("Reached a match day: the game went on past the decision.", flush=True)
            return
    print(f"After: {state_line(mcp)}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("title", help="part of the decision's title, e.g. 'Prazo-limite'")
    parser.add_argument("option", help="part of the option's label, e.g. 'Participar'")
    parser.add_argument("--matches", type=int, default=8, help="matches to play before giving up")
    parser.add_argument("--after", type=int, default=6, help="advances to record after the answer")
    args = parser.parse_args()
    path = os.environ.get("FM_EXPERIMENT_SAVE")
    if not path or not os.environ.get("FM_LIVE_ENV") or not Path(path).name.startswith("scoutr-experiment-"):
        parser.error("run through experiment-session.py so the source save is a disposable copy")
    try:
        with McpSession(env=dict(os.environ), default_timeout=600.0) as mcp:
            probe(mcp, args.title, args.option, args.matches, args.after)
    except (OSError, RuntimeError) as error:
        parser.exit(1, f"decision-probe: {error}\n")


if __name__ == "__main__":
    main()
