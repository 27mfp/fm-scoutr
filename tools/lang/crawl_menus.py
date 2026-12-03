#!/usr/bin/env python3
"""Capture the translation ids of every main screen's secondary tabs and the menus they open.

    crawl_menus.py OUT_DIR [SCREEN...]

Needs the game in a career with the bridge's ShowIDs switch on (`{"op":"translations",
"show_ids":true}` before the main menu builds), so each element reports the id it was drawn from.
For each screen it opens the screen, presses each tab under SecondaryTabsList, and writes what
shows (tabs, any FloatingElement menu) as OUT_DIR/<screen>-<n>.ui.json, the shape capture.py
writes. Pressing a tab only navigates; nothing in a menu is pressed, so the career is unchanged.
"""
import json
import os
import socket
import sys
import time

SCREENS = ["PortalScreen", "SquadScreen", "TacticsScreen", "TrainingScreen", "RecruitmentScreen",
           "ClubScreen"]
PORT = int(os.environ.get("FM_BRIDGE_PORT", "27128"))


def call(op, **fields):
    fields.update(op=op, id=1)
    with socket.create_connection(("127.0.0.1", PORT), timeout=60) as s:
        s.sendall((json.dumps(fields) + "\n").encode())
        data = b""
        while not data.endswith(b"\n"):
            chunk = s.recv(1 << 22)
            if not chunk:
                break
            data += chunk
    reply = json.loads(data)
    if not reply.get("ok"):
        raise RuntimeError(reply.get("error"))
    return reply["result"]


def shown(**query):
    query.setdefault("limit", 200)
    return [m for m in call("ui_find", **query)["matches"] if m.get("shown")]


def record(elements):
    return {m["path"]: {"name": m.get("name"), "text": m.get("text"), "tid": m.get("tid"),
                        "ancestors": m.get("ancestors", [])[-4:]} for m in elements if m.get("text")}


def main():
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    for screen in sys.argv[2:] or SCREENS:
        try:
            call("open_tab", panel=screen)
        except RuntimeError as error:
            print(screen, "not opened:", error)
            continue
        time.sleep(2)
        tabs = [m for m in shown(type="SIText") if "SecondaryTabsList" in m.get("ancestors", [])]
        print(screen, len(tabs), "tabs")
        for n, tab in enumerate(tabs):
            seen = record(tabs)
            try:
                call("ui_press", path=tab["path"])
            except RuntimeError as error:
                print("  press failed:", tab.get("text"), error)
                continue
            time.sleep(1.2)
            for menu in shown(name="FloatingElement", limit=5):
                seen.update(record(shown(type="SIText", under=menu["path"])))
            seen.update(record(shown(type="SIText")))
            json.dump(seen, open(os.path.join(out, f"{screen}-{n}.ui.json"), "w"), ensure_ascii=False)
            # Back to the screen, which also closes an open menu.
            call("open_tab", panel=screen)
            time.sleep(1.2)


if __name__ == "__main__":
    main()
