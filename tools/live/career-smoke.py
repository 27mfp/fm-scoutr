#!/usr/bin/env python3
"""Exercise Advance, review an incoming offer, and verify a save on the experiment career."""

import argparse
import os
from pathlib import Path

from mcp_client import McpSession, wait_for


def checked_call(mcp, tool, arguments=None):
    result = mcp.call(tool, arguments)
    if "error" in result:
        error = result["error"]
        raise RuntimeError(f"{tool}: {error.get('message', error)}")
    return result


def advance_through_busy(mcp, advance_args, busy_retries=5):
    """Apply Advance, resuming when a long day outlasts the server's wait.

    A `busy` stop is not a decision: the reply asks the client to wait until `is_processing` is
    false and advance again. Each retry advances only by the days the earlier passes left over.
    """
    remaining = advance_args["days_or_times"]
    for _ in range(busy_retries + 1):
        advanced = checked_call(mcp, "game_advance", advance_args | {"days_or_times": remaining, "apply": True})
        remaining -= advanced.get("continues", 0)
        if advanced.get("stopped") != "busy" or remaining < 1:
            return advanced
        wait_for(
            lambda: checked_call(mcp, "game_state").get("is_processing") is False,
            "the game to finish processing",
            tries=180,
            delay=1.0,
        )
    return advanced


def run_smoke(mcp, save, days):
    state = checked_call(mcp, "game_state")
    if state.get("phase") != "in_game" or state.get("is_live_match") is not False:
        raise RuntimeError("The experiment career must be loaded outside a live match.")

    advance_args = {"days_or_times": days, "answer": "none"}
    preview = checked_call(mcp, "game_advance", advance_args)
    if preview.get("dry_run") is not True:
        raise RuntimeError("Advance did not return a dry-run preview.")

    advanced = advance_through_busy(mcp, advance_args)
    blocker = advanced.get("blocker") or {}
    if (
        advanced.get("stopped") != "blocked"
        or blocker.get("tool") != "game_trade_offer"
        or not blocker.get("id")
    ):
        raise RuntimeError(
            f"Choose a fixture that stops on an incoming offer. Observed "
            f"{advanced.get('stopped')}: {blocker.get('title') or advanced.get('next_step')}"
        )
    offer = checked_call(mcp, "game_trade_offer", {"message_id": blocker["id"], "action": "read"})
    if offer.get("kind") not in {"trade", "transfer", "loan"} or not offer.get("actions"):
        raise RuntimeError("The blocker did not open a pending offer.")
    print(f"Advance stopped on an offer, reviewed as {offer['kind']}.", flush=True)

    # The offer card covers the FM menu. Dismiss it using its own navigation.
    state = checked_call(mcp, "game_state")
    panels = {"TradeOfferTool", "TransferOfferTool"} & set(state.get("open_panels", []))
    if len(panels) != 1:
        raise RuntimeError("The reviewed offer did not leave exactly one offer card open.")
    panel = panels.pop()
    back = checked_call(mcp, "game_ui_find", {"name": "BackButton"})
    buttons = [
        element for element in back.get("matches", [])
        if element.get("shown") and element.get("enabled")
    ]
    if len(buttons) != 1:
        raise RuntimeError(f"Expected one enabled BackButton on {panel}.")
    checked_call(mcp, "game_ui_press", {"path": buttons[0]["path"], "apply": True})
    wait_for(
        lambda: panel not in checked_call(mcp, "game_state").get("open_panels", []),
        f"{panel} to close",
    )

    before = save.stat().st_mtime_ns
    result = checked_call(mcp, "game_save", {"apply": True})
    if (
        result.get("saved") is not True
        or save not in {Path(path).resolve() for path in result.get("updated_paths", [])}
        or save.stat().st_mtime_ns == before
    ):
        raise RuntimeError("The experiment save did not change on disk.")
    saved = checked_call(mcp, "save_list", {"root": str(save.parent), "limit": 50})
    if not any(
        Path(item["path"]).resolve() == save and item.get("game_date") and not item.get("error")
        for item in saved["saves"]
    ):
        raise RuntimeError("The save reader could not reopen the written experiment save.")
    print("Experiment save written and read back.", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--days", type=int, default=10, choices=range(1, 51), metavar="1..50")
    args = parser.parse_args()
    path = os.environ.get("FM_EXPERIMENT_SAVE")
    if not path or not os.environ.get("FM_LIVE_ENV"):
        parser.error("run through experiment-session.py with an incoming-offer fixture")
    save = Path(path).resolve()
    if not save.name.startswith("scoutr-experiment-") or not save.is_file():
        parser.error("the experiment runner must supply a disposable save")
    try:
        # Restrict MCP discovery to the directory containing the experiment copy.
        with McpSession(env={**os.environ, "FM_SCOUTR_SAVES": str(save.parent)}) as mcp:
            run_smoke(mcp, save, args.days)
    except (OSError, RuntimeError) as error:
        parser.exit(1, f"career-smoke: {error}\n")


if __name__ == "__main__":
    main()
