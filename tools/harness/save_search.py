"""The official Football Manager save folders the verification tools search.

Mirrors `crates/fm-core/src/saves.rs` and `crates/fm-app/src/saves.rs`: walks the discovered
official save roots (or the explicit `FM_SCOUTR_SAVES` / `FM_SCOUT_SAVES` override), up to four
folders deep, skipping dot-folders and listing each file once. `--discover` in the differential
harnesses and the app agree on where saves live.

Only the standard library is used.
"""

from __future__ import annotations

import os
from pathlib import Path

# How deep below a save root to look, as `crates/fm-app/src/saves.rs` does. Saves are copied one
# or two folders deep by the game and by hand; an unbounded walk would wander into a Proton prefix.
MAX_DEPTH = 4


def _dedupe_paths(paths: list[Path]) -> list[Path]:
    unique: list[Path] = []
    seen: set[Path] = set()
    for path in paths:
        try:
            key = path.resolve()
        except OSError:
            key = path
        if key in seen:
            continue
        seen.add(key)
        unique.append(path)
    return unique


def _parse_vdf_quoted(text: str) -> tuple[str, str] | None:
    rest = text.lstrip()
    if not rest.startswith('"'):
        return None
    out: list[str] = []
    i = 1
    while i < len(rest):
        ch = rest[i]
        if ch == "\\":
            if i + 1 >= len(rest):
                return None
            nxt = rest[i + 1]
            if nxt in ("\\", '"'):
                out.append(nxt)
            else:
                out.append("\\")
                out.append(nxt)
            i += 2
            continue
        if ch == '"':
            return "".join(out), rest[i + 1 :]
        out.append(ch)
        i += 1
    return None


def _parse_libraryfolders_vdf(contents: str) -> list[Path]:
    paths: list[Path] = []
    for line in contents.splitlines():
        first = _parse_vdf_quoted(line)
        if first is None:
            continue
        key, rest = first
        second = _parse_vdf_quoted(rest)
        if second is None:
            continue
        value, _ = second
        if key.lower() == "path" and value:
            paths.append(Path(value))
    return paths


def _steam_libraries(home: Path | None, xdg: Path | None, steam_dir: Path | None) -> list[Path]:
    primary: list[Path] = []
    if xdg is not None:
        primary.append(xdg / "Steam")
    if home is not None:
        primary.extend(
            [
                home / ".local/share/Steam",
                home / ".steam/steam",
                home / ".var/app/com.valvesoftware.Steam/.local/share/Steam",
                home / ".var/app/com.valvesoftware.Steam/.steam/steam",
                home / ".var/app/com.valvesoftware.Steam",
            ]
        )
    if steam_dir is not None:
        primary.append(steam_dir)

    libraries: list[Path] = []
    for root in _dedupe_paths(primary):
        libraries.append(root)
        vdf = root / "steamapps/libraryfolders.vdf"
        try:
            contents = vdf.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        libraries.extend(_parse_libraryfolders_vdf(contents))
    return _dedupe_paths(libraries)


def _games_roots(sports: Path) -> list[Path]:
    try:
        versions = sorted(sports.iterdir())
    except OSError:
        return []
    found: list[Path] = []
    for version in versions:
        for rel in ("games", "cloud/games"):
            candidate = version / rel
            if candidate.is_dir():
                found.append(candidate)
    return found


def _cloud_games(sports: Path) -> list[Path]:
    try:
        versions = sorted(sports.iterdir())
    except OSError:
        return []
    found: list[Path] = []
    for version in versions:
        candidate = version / "cloud/games"
        if candidate.is_dir():
            found.append(candidate)
    return found


def _wine_games(users: Path) -> list[Path]:
    try:
        names = sorted(users.iterdir())
    except OSError:
        return []
    found: list[Path] = []
    for user in names:
        found.extend(_games_roots(user / "Documents/Sports Interactive"))
        found.extend(_cloud_games(user / "AppData/Local/Sports Interactive"))
    return found


def _proton_games(library: Path) -> list[Path]:
    try:
        prefixes = sorted((library / "steamapps/compatdata").iterdir())
    except OSError:
        return []
    found: list[Path] = []
    for prefix in prefixes:
        found.extend(_wine_games(prefix / "pfx/drive_c/users"))
    return found


def roots() -> list[Path]:
    """Official save roots to search, or the explicit FM_SCOUTR_SAVES override."""
    override = os.environ.get("FM_SCOUTR_SAVES") or os.environ.get("FM_SCOUT_SAVES")
    if override:
        return [Path(p) for p in override.split(os.pathsep) if p]

    home = Path.home()
    xdg_raw = os.environ.get("XDG_DATA_HOME")
    xdg = Path(xdg_raw) if xdg_raw else None
    steam_raw = os.environ.get("STEAM_DIR")
    steam_dir = Path(steam_raw) if steam_raw else None
    userprofile_raw = os.environ.get("USERPROFILE")
    userprofile = Path(userprofile_raw) if userprofile_raw else None
    localappdata_raw = os.environ.get("LOCALAPPDATA")
    localappdata = Path(localappdata_raw) if localappdata_raw else None

    found: list[Path] = []
    for library in _steam_libraries(home, xdg, steam_dir):
        found.extend(_proton_games(library))

    found.extend(_wine_games(home / ".wine/drive_c/users"))
    found.extend(_games_roots(home / "Documents/Sports Interactive"))
    found.extend(_games_roots(home / ".local/share/Sports Interactive"))
    found.extend(_games_roots(home / "Library/Application Support/Sports Interactive"))
    if xdg is not None:
        found.extend(_games_roots(xdg / "Sports Interactive"))
    if userprofile is not None:
        found.extend(_games_roots(userprofile / "Documents/Sports Interactive"))
        found.extend(_games_roots(userprofile / "OneDrive/Documents/Sports Interactive"))
        found.extend(_cloud_games(userprofile / "AppData/Local/Sports Interactive"))
    if localappdata is not None:
        found.extend(_cloud_games(localappdata / "Sports Interactive"))

    return _dedupe_paths(found)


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
    for root in roots():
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
