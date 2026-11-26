#!/usr/bin/env python3
"""Index the artwork shipped inside Football Manager itself as a Scoutr graphics source.

The game keeps its licensed club crests and player portraits in Unity Addressables
bundles under ``fm_Data/StreamingAssets/AddrData``. Each texture is named after the
club or person, not after an id, so this tool reads the app's own catalog to turn
those names into the FM UIDs the window looks up.

The result is written as a normal ``config.xml`` pack below the app's data
directory. ``graphics::roots`` indexes ``base-graphics`` before any downloaded
pack, so the game's own crest and portrait win whenever both exist.

Requirements: ``pip install UnityPy`` (3.10+). The game install is never modified.
"""

from __future__ import annotations

import argparse
import collections
import os
import re
import sys
import unicodedata
from pathlib import Path


def norm(value: str | None) -> str:
    """Match the way names are compared: no accents, case or punctuation."""
    text = unicodedata.normalize("NFKD", value or "")
    text = "".join(char for char in text if not unicodedata.combining(char))
    text = re.sub(r"[^a-z0-9 ]", " ", text.lower())
    return " ".join(text.split())


def data_home() -> Path:
    xdg = os.environ.get("XDG_DATA_HOME")
    if xdg:
        return Path(xdg)
    home = Path(os.environ.get("HOME", "~")).expanduser()
    return home / ".local" / "share"


def default_catalog() -> Path:
    data = data_home()
    for name in ("fm-scoutr", "fm-scout"):
        candidate = data / name / "catalog.sqlite3"
        if candidate.is_file():
            return candidate
    return data / "fm-scoutr" / "catalog.sqlite3"


def default_output() -> Path:
    data = data_home()
    for name in ("fm-scoutr", "fm-scout"):
        if (data / name).is_dir():
            return data / name / "base-graphics"
    return data / "fm-scoutr" / "base-graphics"


def find_game(explicit: str | None) -> Path:
    if explicit:
        return Path(explicit).expanduser()
    home = Path.home()
    candidates = [home / ".local/share/Steam/steamapps/common/Football Manager 27"]
    compatdata = home / ".local/share/Steam/steamapps/compatdata"
    if compatdata.is_dir():
        candidates.extend(sorted(compatdata.glob("*/pfx/drive_c/FM27")))
    for candidate in candidates:
        if (candidate / "fm_Data/StreamingAssets/AddrData").is_dir():
            return candidate
    raise SystemExit(
        "game not found; pass --game with the folder that holds fm_Data "
        "(for example .../common/Football Manager 27)"
    )


def load_lines(catalog: Path):
    import sqlite3

    connection = sqlite3.connect(f"file:{catalog}?mode=ro", uri=True)
    clubs = collections.defaultdict(set)
    shorts = collections.defaultdict(set)
    for uid, name, short in connection.execute(
        "select distinct uid, name, short_name from clubs"
    ):
        clubs[norm(name)].add(uid)
        if short:
            shorts[norm(short)].add(norm(name))
    players = collections.defaultdict(set)
    for unique_id, name in connection.execute(
        "select distinct unique_id, name from players where unique_id is not null"
    ):
        players[norm(name)].add(unique_id)
    squad = collections.Counter()
    for club_uid, count in connection.execute(
        "select club_uid, count(*) from players where club_uid is not null group by club_uid"
    ):
        squad[club_uid] = count
    return clubs, shorts, players, squad


def pick(clubs, squad, names: set[str]) -> set[int]:
    """The uids of one name group, or the group with the most players when a short
    name such as "benfica" also belongs to a duplicate or a smaller namesake."""
    if len(names) == 1:
        return clubs[next(iter(names))]
    def strength(name: str) -> int:
        return sum(squad.get(uid, 0) for uid in clubs[name])
    ranked = sorted(names, key=strength, reverse=True)
    if strength(ranked[0]) > strength(ranked[1]) if len(ranked) > 1 else True:
        return clubs[ranked[0]]
    return set()


def club_uids(clubs, shorts, squad, texture: str) -> set[int]:
    """Every uid the same club is known by: FM27 keeps a classic and a 2000… id."""
    if texture in clubs:
        return clubs[texture]
    names = shorts.get(texture)
    if names:
        return pick(clubs, squad, names)
    # "parma calcio" against the short name "parma".
    matched: set[str] = set()
    for short, candidates in shorts.items():
        if len(short) >= 5 and (short in texture or texture in short):
            matched |= candidates
    if matched:
        return pick(clubs, squad, matched)
    return set()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--game", help="folder holding fm_Data (auto-detected)")
    parser.add_argument("--catalog", help="catalog.sqlite3 used for name to uid")
    parser.add_argument("--out", help="destination (default: <data>/fm-scoutr/base-graphics)")
    parser.add_argument(
        "--only", choices=("all", "clubs", "people"), default="all",
        help="re-index one kind without decoding the other again",
    )
    parser.add_argument("--include-women", action="store_true", help="also read *_w leagues")
    parser.add_argument("--include-default", action="store_true", help="also read club-default")
    parser.add_argument("--quiet", action="store_true")
    args = parser.parse_args()

    try:
        import UnityPy
    except ImportError:
        raise SystemExit("UnityPy is required: pip install UnityPy")

    game = find_game(args.game)
    catalog = Path(args.catalog).expanduser() if args.catalog else default_catalog()
    out = Path(args.out).expanduser() if args.out else default_output()
    if not catalog.is_file():
        raise SystemExit(f"catalog not found: {catalog} (run an import in Scoutr first)")

    clubs, shorts, players, squad = load_lines(catalog)
    bundles = sorted((game / "fm_Data/StreamingAssets/AddrData").glob("*.bundle"))
    wanted = []
    for bundle in bundles:
        stem = bundle.name
        if stem.startswith("club-") or stem.startswith("players-"):
            if args.only == "clubs" and not stem.startswith("club-"):
                continue
            if args.only == "people" and not stem.startswith("players-"):
                continue
            if not args.include_women and "_w_" in stem:
                continue
            if not args.include_default and "default" in stem:
                continue
            wanted.append(bundle)
    if not wanted:
        raise SystemExit(f"no club or player bundles in {game}")

    club_dir, person_dir = out / "club", out / "person"
    club_dir.mkdir(parents=True, exist_ok=True)
    person_dir.mkdir(parents=True, exist_ok=True)
    written = 0
    skipped: list[str] = []

    for index, bundle in enumerate(wanted, 1):
        is_club = bundle.name.startswith("club-")
        try:
            environment = UnityPy.load(str(bundle))
        except Exception as error:  # a partial download or an unknown build
            skipped.append(f"{bundle.name}: {error}")
            continue
        for obj in environment.objects:
            if obj.type.name != "Texture2D":
                continue
            try:
                texture = obj.read()
                uids = (
                    club_uids(clubs, shorts, squad, norm(texture.m_Name))
                    if is_club
                    else players.get(norm(texture.m_Name), set())
                )
                if not uids:
                    continue
                image = texture.image
            except Exception:
                continue
            for uid in uids:
                path = (club_dir if is_club else person_dir) / f"{uid}.png"
                if path.exists():
                    continue
                try:
                    image.save(path)
                except Exception:
                    continue
                written += 1
        if not args.quiet:
            print(f"[{index}/{len(wanted)}] {bundle.name}", flush=True)

    def write_config(folder: Path, kind: str, suffix: str) -> int:
        lines = ['<?xml version="1.0" encoding="utf-8"?>', "<record>", '  <list id="maps">']
        count = 0
        for path in sorted(folder.glob("*.png"), key=lambda item: int(item.stem)):
            lines.append(
                f'    <record from="{path.stem}" to="graphics/pictures/{kind}/{path.stem}/{suffix}"/>'
            )
            count += 1
        lines += ["  </list>", "</record>", ""]
        (folder / "config.xml").write_text("\n".join(lines), encoding="utf-8")
        return count

    clubs_written = write_config(club_dir, "club", "logo")
    people_written = write_config(person_dir, "person", "portrait")
    summary = f"clubs: {clubs_written} · people: {people_written} · written to {out}"
    print(summary)
    for line in skipped:
        print(f"skipped {line}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
