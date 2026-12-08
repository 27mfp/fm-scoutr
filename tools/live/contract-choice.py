#!/usr/bin/env python3
"""Live proof, on a disposable copy: contract bonuses and clauses whose type asks a further choice.

Opens a renewal for an own player, signs the promises stage, reads the card with each type's
`choices`, then adds each requested type with its `choice` through `game_contract_negotiate` and
reads the rows back. A type left without `choice` must be refused with the choices listed. The
negotiation is cancelled at the end: nothing is signed.

usage: contract-choice.py PLAYER|auto [bonuses|clauses=TYPE=CHOICE[=AMOUNT]]...

TYPE may be @choice (the first available type that asks a further choice) and CHOICE @N (that
type's Nth listed choice), so one spec runs in any client language. CONTRACT_ENTRY names the
player menu entry that opens the renewal when the default is not found.
"""

import json
import os
import sys

from mcp_client import McpSession


def show(label, value):
    print(label, json.dumps(value, ensure_ascii=False)[:2500], flush=True)


def main():
    player, specs = sys.argv[1], sys.argv[2:]
    with McpSession() as mcp:
        players = [player]
        if player == "auto":
            mcp.call("server_fog_of_war_set", {"mode": "off", "apply": True})
            squad = mcp.call("save_squad_list", {"save": os.environ["FM_EXPERIMENT_SAVE"], "limit": 40})
            indexes = [int(i) for i in os.environ.get("PROBE_INDEX", "0").split(",")]
            players = [squad["players"][i]["name"] for i in indexes]
        failed = 0
        for player in players:
            failed += one(mcp, player, specs)
        sys.exit(1 if failed and not os.environ.get("EXPECT_ERRORS") else 0)


def one(mcp, player, specs):
    if True:
        print("player", player, flush=True)
        opener = {"player": player, "apply": True}
        if os.environ.get("CONTRACT_ENTRY"):
            opener["entry"] = os.environ["CONTRACT_ENTRY"]
        card = mcp.call("game_contract_negotiate", opener)
        show("OPEN", {k: card.get(k) for k in ("error", "person", "actions", "promise_types", "bonus_types")})
        if "error" in card:
            return 1
        if card.get("promise_types") is not None or not card.get("clause_types"):
            show("SIGN promises", mcp.call("game_contract_negotiate", {"action": "sign", "apply": True}))
            card = mcp.call("game_contract_negotiate", {"apply": True})
        for key in ("bonus_types", "clause_types"):
            show(key, card.get(key))
        failed = 0
        for spec in specs:
            menu, kind, *rest = spec.split("=")
            types = card.get("bonus_types" if menu == "bonuses" else "clause_types") or []
            if kind == "@choice":
                # The first available type with a further choice, so one spec works in any language.
                kind = next((t["type"] for t in types if t.get("available") and t.get("choices")), kind)
            choices = next((t.get("choices") or [] for t in types if t["type"] == kind), [])
            if rest and rest[0].startswith("@") and rest[0][1:].isdigit() and int(rest[0][1:]) < len(choices):
                rest[0] = choices[int(rest[0][1:])]
            item = {"type": kind}
            if rest and rest[0]:
                item["choice"] = rest[0]
            if len(rest) > 1:
                item["amount"] = int(rest[1])
            reply = mcp.call("game_contract_negotiate", {menu: [item], "apply": True})
            show(f"ADD {spec}", {k: reply.get(k) for k in ("error", "added", "term_rows", "next_step")})
            failed += "error" in reply
        show("ROWS", mcp.call("game_contract_negotiate", {"apply": True}).get("term_rows"))
        show("CANCEL", mcp.call("game_contract_negotiate", {"action": "cancel", "apply": True}))
        return failed


if __name__ == "__main__":
    main()
