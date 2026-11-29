#!/usr/bin/env python3
"""Compare the Rust reader against fmsave on real saves, byte for byte.

fmsave is the reference: it is the reader these layouts were derived from. Every claim the
Rust reader makes about a save is checked here against what fmsave says about the same bytes.

    tools/harness/differential.py SAVE [SAVE ...]
    tools/harness/differential.py --discover

Runs with the virtualenv that has fmsave installed (FM27_SCOUT_VENV, by default the scout
venv beside the test saves).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent.parent
FM = ROOT / "target" / "release" / "fm"
SCOUT = Path(os.environ.get("FM27_SCOUT", Path.home() / "Games/FM27-test/scout"))
VENV_PYTHON = Path(os.environ.get("FM27_SCOUT_VENV", SCOUT / ".venv/bin/python"))
# A build measured here but not released in fmsave is registered from `tools/gen/layouts/`
# before fmsave opens a save, so a save of that build can be compared too.
MEASURED_LAYOUTS_DIRECTORY = ROOT / "tools" / "gen" / "layouts"

# The one walk both the harnesses and the window use, so a save in a sub-folder is checked.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from save_search import discover  # noqa: E402


class Checker:
    def __init__(self, save: Path):
        self.save = save
        self.checked = 0
        self.failures: list[str] = []

    def check(self, label: str, rust, reference) -> None:
        self.checked += 1
        if rust == reference:
            return
        self.failures.append(f"{label}: {describe(label, rust, reference)}")


def run_rust(*args: str) -> str:
    result = subprocess.run([str(FM), *args], capture_output=True, text=True)
    if result.returncode != 0:
        raise SystemExit(f"fm {args[0]} failed: {result.stderr.strip()}")
    return result.stdout


def reference(save: Path) -> dict:
    """Ask fmsave for the container index and the save's identity."""
    script = r"""
import hashlib, json, sys, warnings
warnings.simplefilter("ignore")
from pathlib import Path
from fmsave import _container as C
import fmsave

include_path, measured_path = sys.argv[2], sys.argv[3]
if include_path:
    sys.path.insert(0, include_path)
if measured_path:
    import measured_layouts
    measured_layouts.install(fmsave._layouts, Path(measured_path))

path = Path(sys.argv[1])
warnings.simplefilter("ignore")
from fmsave import _version as V

index = C.read_index(path)
metadata = V.read_metadata(index) if hasattr(V, "read_metadata") else None
info = fmsave.open(path, strict=False).info
sections = {}
for name in index.sections:
    data = C.read_section(index, name)
    sections[name] = [len(data), hashlib.sha256(data).hexdigest()]
print(json.dumps({
    "save_name": index.save_name,
    "file_size": index.fingerprint.file_size,
    "entries": [
        [e.name, e.extension, e.frame_offset, e.compressed_size, e.decompressed_size]
        for e in index.entries
    ],
    "info": {
        "game": info.game,
        "build": info.build,
        "db_version": info.db_version,
        "game_date": None if info.game_date is None else str(info.game_date),
        "time_slot": info.time_slot,
        "known_build": info.known_build,
        "section_schemas": dict(info.section_schemas),
    },
    "sections": sections,
}))
"""
    result = subprocess.run(
        [
            str(VENV_PYTHON),
            "-c",
            script,
            str(save),
            str(MEASURED_LAYOUTS_DIRECTORY.parent),
            str(MEASURED_LAYOUTS_DIRECTORY),
        ],
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        raise SystemExit(f"fmsave failed on {save}:\n{result.stderr.strip()}")
    return json.loads(result.stdout)


def describe(label: str, rust, reference) -> str:
    """A short, readable difference instead of two dumps of the same long list."""
    if isinstance(rust, list) and isinstance(reference, list):
        if len(rust) != len(reference):
            return f"rust has {len(rust)} entries, fmsave {len(reference)}"
        for index, (left, right) in enumerate(zip(rust, reference)):
            if left != right:
                return f"entry {index}: rust={left!r} fmsave={right!r}"
        return "lists differ but no entry does"
    if isinstance(rust, dict) and isinstance(reference, dict):
        missing = sorted(set(reference) - set(rust))
        extra = sorted(set(rust) - set(reference))
        differing = sorted(k for k in set(rust) & set(reference) if rust[k] != reference[k])
        if missing or extra or differing:
            return (
                f"missing={missing[:5]} extra={extra[:5]} "
                f"differing={[(k, rust[k], reference[k]) for k in differing[:5]]}"
            )
        return "objects differ but no key does"
    return f"rust={rust!r} fmsave={reference!r}"


def compare(save: Path) -> Checker:
    checker = Checker(save)
    expected = reference(save)
    info = json.loads(run_rust("info", str(save), "--json"))

    # Identity, exactly as fmsave reports it.
    for field in ("game", "build", "known_build", "db_version", "game_date", "time_slot"):
        checker.check(f"info.{field}", info.get(field), expected["info"][field])
    checker.check("info.save_name", info["save_name"], expected["save_name"])
    checker.check("info.file_size", info["file_size"], expected["file_size"])

    # The directory: every entry, its frame bounds and its declared size.
    sections = json.loads(run_rust("sections", str(save), "--json", "--all"))
    checker.check(
        "directory.entries",
        [[e["name"], e["extension"], e["offset"], e["compressed"], e["decompressed"]]
         for e in sections],
        expected["entries"],
    )

    # Section schemas, read from each section's own header.
    checker.check(
        "directory.schemas",
        {e["name"]: e["schema"] for e in sections if e["section"]},
        expected["info"]["section_schemas"],
    )

    # The bytes themselves: every section decompressed and hashed by both readers.
    rust_hashes = {}
    for line in run_rust("hashes", str(save)).splitlines():
        name, digest, size = line.split()
        rust_hashes[name] = [int(size), digest]
    checker.check("sections.digests", rust_hashes, expected["sections"])
    return checker


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("saves", nargs="*", type=Path)
    parser.add_argument("--discover", action="store_true", help="check every save found on this machine")
    args = parser.parse_args()

    saves = discover() if args.discover else args.saves
    if not saves:
        parser.error("give at least one save, or --discover")
    if not FM.exists():
        raise SystemExit(f"{FM} is missing; run cargo build --release")

    total = failures = 0
    for save in saves:
        try:
            checker = compare(save)
        except SystemExit as error:
            print(f"FAIL {save.name}: {error}")
            failures += 1
            continue
        total += checker.checked
        if checker.failures:
            failures += len(checker.failures)
            print(f"FAIL {save.name} ({len(checker.failures)} of {checker.checked} checks)")
            for failure in checker.failures[:12]:
                print(f"       {failure}")
        else:
            print(f"ok   {save.name} ({checker.checked} checks)")

    print(f"\n{total - failures} of {total} checks agree with fmsave across {len(saves)} saves")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
