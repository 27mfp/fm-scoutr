#!/usr/bin/env python3
"""Read the FM27 inbox from a screenshot, into JSON.

Prototype sensor for the MCP: no injection, no accessibility bridge, works on any PC where the
window can be captured. It crops the messages panel by ratio, runs tesseract in TSV mode and
clusters words into rows so each message keeps its sender line, title, tags and time together.

    ./inbox_ocr.py                  # capture the game window and read it
    ./inbox_ocr.py shot.png         # read an existing capture
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

# Geometry of the 1920x1080 layout, as ratios of the window. The messages list is the left column.
PANEL = (0.0, 0.10, 0.30, 0.95)   # x0, y0, x1, y1
TIME = re.compile(r"\b\d{2}:\d{2}\b")
ROW_GAP = 26                      # pixels between rows at 200% scale


def capture(path: Path) -> Path:
    subprocess.run(["grim", "-g", "1920,26 1920x1054", str(path)], check=True)
    return path


def prepare(source: Path, target: Path) -> tuple[int, int, int]:
    width, height = 1920, 1054
    x0, y0, x1, y1 = PANEL
    box = f"{int(width * (x1 - x0))}x{int(height * (y1 - y0))}+{int(width * x0)}+{int(height * y0)}"
    subprocess.run(
        ["convert", str(source), "-crop", box, "+repage", "-resize", "200%",
         "-colorspace", "Gray", "-normalize", str(target)],
        check=True,
    )
    out = subprocess.run(["identify", "-format", "%w %h", str(target)],
                         capture_output=True, text=True, check=True).stdout.split()
    return int(out[0]), int(out[1]), int(height * y0)


def words(image: Path) -> list[dict]:
    tsv = subprocess.run(
        ["tesseract", str(image), "stdout", "--psm", "6", "tsv"],
        capture_output=True, text=True, check=True,
    ).stdout.splitlines()
    header = tsv[0].split("\t")
    rows = []
    for line in tsv[1:]:
        fields = line.split("\t")
        if len(fields) != len(header):
            continue
        row = dict(zip(header, fields))
        text = row["text"].strip()
        if not text or row["conf"] in ("-1", ""):
            continue
        rows.append({
            "text": text,
            "x": int(row["left"]), "y": int(row["top"]),
            "w": int(row["width"]), "h": int(row["height"]),
            "conf": float(row["conf"]),
        })
    return rows


def lines_from(items: list[dict]) -> list[dict]:
    items = sorted(items, key=lambda i: (i["y"], i["x"]))
    lines: list[dict] = []
    for item in items:
        for line in lines:
            if abs(line["y"] - item["y"]) <= item["h"] * 0.6:
                line["items"].append(item)
                line["y"] = min(line["y"], item["y"])
                break
        else:
            lines.append({"y": item["y"], "items": [item]})
    for line in lines:
        line["items"].sort(key=lambda i: i["x"])
        line["text"] = " ".join(i["text"] for i in line["items"])
        line["x_max"] = max(i["x"] + i["w"] for i in line["items"])
    return sorted(lines, key=lambda l: l["y"])


def read(path: Path) -> dict:
    work = path.with_suffix(".ocr.png")
    width, height, panel_top = prepare(path, work)
    lines = lines_from(words(work))

    cleanup = lambda t: " ".join(w for w in t.split()
                                 if len(w) > 1 or w.isalnum() or w in "&/-")
    messages = []
    pending = None            # the sender line, waiting for its title
    for line in lines:
        if line["y"] < 190:      # header strip: All | New | Tasks | Unread and their icons
            continue
        text = cleanup(" ".join(line["text"].split()))
        if not text or text.upper().startswith(("MESSAGES", "ALL", "NEW", "TASKS", "UNREAD")):
            continue
        if re.fullmatch(r"(Mon|Tue|Wed|Thu|Fri|Sat|Sun)\s+\d{1,2}(st|nd|rd|th)?\s+\w+", text):
            continue
        time_match = TIME.search(text)
        right = [cleanup(i["text"]) for i in line["items"] if i["x"] > width * 0.55]
        title = TIME.sub("", " ".join(i["text"] for i in line["items"] if i["x"] <= width * 0.55))
        title = " ".join(title.split())
        tags = [t for t in right if t and not TIME.fullmatch(t) and len(t) > 2]

        if pending is None and not TIME.search(text):
            pending = {"sender": text, "tags": tags, "y": line["y"] + panel_top}
            continue
        if pending is None:
            pending = {"sender": None, "tags": tags, "y": line["y"] + panel_top}

        messages.append({
            "sender": pending["sender"],
            "tags": sorted(set(pending["tags"] + tags)),
            "title": title,
            "time": time_match.group(0) if time_match else None,
            "y": pending["y"],
        })
        pending = None

    # Rows are listed top to bottom; the selected message is the one whose row is highlighted,
    # which OCR cannot see, so it is reported separately by the caller.
    return {
        "source": str(path),
        "panel": {"width": width, "height": height, "top": panel_top},
        "count": len(messages),
        "messages": messages,
    }


def main() -> None:
    if len(sys.argv) > 1:
        shot = Path(sys.argv[1])
    else:
        shot = capture(Path("/tmp/opencode/inbox-shot.png"))
    print(json.dumps(read(shot), indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
