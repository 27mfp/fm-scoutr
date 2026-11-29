"""The save folders the verification tools search, walked the way the app walks them.

`crates/fm-app/src/saves.rs` lists the saves under three roots, four folders deep, skipping
dot-folders and listing each file once. The differential harnesses used to glob only the top of
each root, so a save the game or a hand moved into a sub-folder was listed in the app and never
checked by a tool. This module is that walk, so the two cannot drift apart again: `--discover`
here and the window agree on what a save is.

Only the standard library is used.
"""

from __future__ import annotations

import os
from pathlib import Path

# How deep below a save root to look, as `saves.rs` does. Saves are copied one or two folders
# deep by the game and by hand; an unbounded walk would wander into the Proton prefix.
MAX_DEPTH = 4

SCOUT = Path(os.environ.get("FM27_SCOUT", Path.home() / "Games/FM27-test/scout"))

SEARCH = [
    SCOUT / "state",
    SCOUT.parent / "saves",
    Path.home()
    / ".local/share/Steam/steamapps/compatdata/4530370/pfx/drive_c/users/steamuser"
    / "Documents/Sports Interactive/Football Manager 27/games",
]


def _collect(folder: Path, depth: int, out: list[Path]) -> None:
    try:
        entries = list(os.scandir(folder))
    except OSError:
        return
    for entry in entries:
        try:
            if entry.is_dir():
                if depth < MAX_DEPTH and not entry.name.startswith("."):
                    _collect(Path(entry.path), depth + 1, out)
            elif Path(entry.name).suffix == ".fm":
                out.append(Path(entry.path))
        except OSError:
            continue


def discover() -> list[Path]:
    """Every save below the roots: root order, then sorted within a root, each listed once."""
    found: list[Path] = []
    seen: set[Path] = set()
    for root in SEARCH:
        if not root.is_dir():
            continue
        here: list[Path] = []
        _collect(root, 0, here)
        here.sort()
        for save in here:
            try:
                canonical = save.resolve()
            except OSError:
                canonical = save
            if canonical in seen:
                continue
            seen.add(canonical)
            found.append(save)
    return found
