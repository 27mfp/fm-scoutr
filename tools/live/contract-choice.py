#!/usr/bin/env python3
"""Live proof, on a disposable copy: contract bonuses and clauses whose type asks a further choice.

Opens a renewal for an own player, signs the promises stage, reads the card with each type's
`choices`, then adds each requested type with its `choice` through `game_contract_negotiate` and
reads the rows back. A type left without `choice` must be refused with the choices listed. The
negotiation is cancelled at the end: nothing is signed.

usage: contract-choice.py PLAYER|auto [bonuses|clauses=TYPE=CHOICE[=AMOUNT]]...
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
        card = mcp.call("game_contract_negotiate", {"player": player})
        if card.get("promise_types") is not None or not card.get("clause_types"):
            show("SIGN promises", mcp.call("game_contract_negotiate", {"action": "sign", "apply": True}))
            card = mcp.call("game_contract_negotiate", {})
        for key in ("bonus_types", "clause_types"):
            show(key, card.get(key))
        failed = 0
        for spec in specs:
            menu, kind, *rest = spec.split("=")
            item = {"type": kind}
            if rest and rest[0]:
                item["choice"] = rest[0]
            if len(rest) > 1:
                item["amount"] = int(rest[1])
            reply = mcp.call("game_contract_negotiate", {menu: [item] })
            show(f"ADD {spec}", {k: reply.get(k) for k in ("error", "added", "term_rows", "next_step")})
            failed += "error" in reply
        show("ROWS", mcp.call("game_contract_negotiate", {}).get("term_rows"))
        show("CANCEL", mcp.call("game_contract_negotiate", {"action": "cancel", "apply": True}))
        return failed


if __name__ == "__main__":
    main()
