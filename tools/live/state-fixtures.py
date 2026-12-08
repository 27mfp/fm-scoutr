#!/usr/bin/env python3
"""Play an experiment career forward and save a fixture each time a rare state first appears.

The states are the ones partial rows in docs/progress.md wait for:

- callup: a squad player is called up and game_internationals_manage lists restrictions for him;
- cash: another club's cash offer for one of our players (a game_trade_offer blocker whose card
  reads as a transfer);
- interview: a club invites the manager to a job interview;
- youth: the youth intake message is in the inbox;
- window: the transfer window reads open after it was seen closed.

Each fixture is written with game_save_as under PREFIX + the state's suffix, and the career then
goes on under a working name, so later autosaves never write over a fixture. After saving, a cash
offer is rejected and an interview declined, so the days can pass. Other decisions are answered
as offer-fixture.py answers them (postponed, declined or free), each printed. Run it through
experiment-session.py on a disposable copy.
"""

import argparse
import json
import os
from pathlib import Path
import runpy

from mcp_client import McpSession

smoke = runpy.run_path(str(Path(__file__).with_name("career-smoke.py")))
fixture = runpy.run_path(str(Path(__file__).with_name("offer-fixture.py")))
checked_call, advance_through_busy = smoke["checked_call"], smoke["advance_through_busy"]
answer_other = fixture["answer_other"]

SUFFIX = {
    "callup": "convocatoria",
    "cash": "proposta em dinheiro",
    "interview": "entrevista",
    "youth": "juniores",
    "window": "janela aberta",
}
YOUTH = ("juniores", "youth intake", "captação", "jovens da formação")
OPEN = ("open", "aberta", "aberto")


def show(tag, value):
    print(tag, json.dumps(value, ensure_ascii=False)[:2500], flush=True)


class Hunter:
    def __init__(self, mcp, prefix, wanted):
        self.mcp, self.prefix, self.wanted = mcp, prefix, set(wanted)
        self.saved, self.work = {}, 0
        self.window_closed_seen = False

    def save(self, state, detail):
        name = f"{self.prefix} {SUFFIX[state]}"
        reply = checked_call(self.mcp, "game_save_as", {"name": name, "apply": True})
        self.saved[state] = {"name": name, "path": reply.get("path"), "detail": detail}
        show(f"FIXTURE {state}", self.saved[state])
        self.work += 1
        working = f"{self.prefix} caca {self.work}"
        checked_call(self.mcp, "game_save_as", {"name": working, "apply": True})
        print(f"Playing on as {working}", flush=True)

    def want(self, state):
        return state in self.wanted and state not in self.saved

    def check_callup(self):
        if not self.want("callup"):
            return
        read = self.mcp.call("game_internationals_read", {})
        # A call-up alone is not enough: on 2026-12-08 Lyle Foster (borrowed, called up by RSA for
        # September's matches) had no international instructions entry. Save only once the
        # restrictions can be set for one of them.
        for player in (read.get("players") or [])[:6]:
            name = player.get("player") or player.get("name")
            dry = self.mcp.call("game_internationals_manage", {"player": name}) if name else {}
            show("CALLUP", {"player": name, "options": dry.get("options"), "error": dry.get("error")})
            if dry.get("options"):
                self.save("callup", {"player": name, "options": dry["options"]})
                return

    def check_youth(self):
        if not self.want("youth"):
            return
        inbox = self.mcp.call("game_inbox_list", {"limit": 15})
        titles = [m.get("title") or m.get("subject") or "" for m in inbox.get("messages") or []]
        hit = [t for t in titles if any(word in t.lower() for word in YOUTH)]
        if hit:
            self.save("youth", hit)

    def check_window(self):
        if not self.want("window"):
            return
        read = self.mcp.call("game_recruitment_read", {})
        texts = [str(t) for t in read.get("transfer_window") or []]
        is_open = any(t.strip().lower() in OPEN for t in texts)
        show("WINDOW", texts)
        if not is_open:
            self.window_closed_seen = True
        elif self.window_closed_seen:
            self.save("window", texts)

    def offer(self, blocker):
        card = self.mcp.call("game_trade_offer", {"message_id": blocker["id"]})
        show("OFFER", {k: card.get(k) for k in ("kind", "title", "club", "player", "transfer_cost", "terms", "error")})
        if card.get("kind") == "transfer" and self.want("cash"):
            self.save("cash", {k: card.get(k) for k in ("club", "player", "transfer_cost")})
        reply = self.mcp.call("game_trade_offer", {"message_id": blocker["id"], "action": "reject", "apply": True})
        show("REJECTED", {k: reply.get(k) for k in ("pressed", "closed", "error")})
        return not reply.get("error")

    def interview(self, blocker):
        if self.want("interview"):
            self.save("interview", blocker.get("title"))
        reply = self.mcp.call("game_job_interview", {"index": blocker.get("index"), "action": "reject", "apply": True})
        show("DECLINED", {k: reply.get(k) for k in ("pressed", "declined", "error")})
        return not reply.get("error")

    def blocked(self, blocker):
        tool = blocker.get("tool")
        if tool == "game_trade_offer" and blocker.get("id"):
            return self.offer(blocker)
        if tool == "game_job_interview":
            return self.interview(blocker)
        return answer_other(self.mcp, blocker)

    def run(self, steps, days, window_every):
        for step in range(steps):
            if not self.wanted - set(self.saved):
                break
            advanced = advance_through_busy(self.mcp, {"days_or_times": days, "answer": "press_conference"})
            stopped, blocker = advanced.get("stopped"), advanced.get("blocker") or {}
            print(f"Step {step}: {stopped} {blocker.get('title') or ''}", flush=True)
            if stopped == "match_day":
                result = checked_call(self.mcp, "game_match_play", {"apply": True})
                print(f"Played: {result.get('score')}", flush=True)
            elif stopped == "blocked" and not self.blocked(blocker):
                raise RuntimeError(f"Advance stopped on a decision this hunter cannot answer: {json.dumps(blocker, ensure_ascii=False)}")
            elif stopped not in ("blocked", "match_day", "max_continues", "busy"):
                raise RuntimeError(f"Advance stopped on {stopped}: {advanced.get('next_step')}")
            self.check_callup()
            self.check_youth()
            if step % window_every == 0:
                self.check_window()
        show("SAVED", self.saved)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("prefix", help="fixture names start with it, e.g. \"Tiago Ramos - Houston\"")
    parser.add_argument("--want", action="append", choices=sorted(SUFFIX), help="states to save (default all)")
    parser.add_argument("--steps", type=int, default=200, help="advances before giving up")
    parser.add_argument("--days", type=int, default=2, help="days per advance")
    parser.add_argument("--window-every", type=int, default=5, help="read the transfer window every N advances")
    args = parser.parse_args()
    path = os.environ.get("FM_EXPERIMENT_SAVE")
    if not path or not os.environ.get("FM_LIVE_ENV") or not Path(path).name.startswith("scoutr-experiment-"):
        parser.error("run through experiment-session.py so the source save is a disposable copy")
    with McpSession(env=dict(os.environ), default_timeout=900.0) as mcp:
        Hunter(mcp, args.prefix, args.want or SUFFIX).run(args.steps, args.days, args.window_every)


if __name__ == "__main__":
    main()
