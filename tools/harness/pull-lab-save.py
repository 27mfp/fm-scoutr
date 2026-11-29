#!/usr/bin/env python3
"""Copy the newest save out of the game lab's guest image, verify it, and put it where the window
watches.

This is a quirk of this machine and of nothing else: the game runs inside a QEMU guest whose disk
is a raw ext4 image, so a save written in the game lives inside that image until something takes
it out. A normal install writes its saves to a Documents folder the window already reads.

The image is read with `debugfs` in read-only mode, which is safe while the guest runs but can
produce a torn copy if the game is writing at that moment — so the copy is verified with `fm
info` before it is put anywhere, and a copy that does not open is deleted instead of kept.
"""
import argparse
import re
import subprocess
import sys
from datetime import datetime
from pathlib import Path

LAB = Path.home() / "Games" / "FM27-test" / "lab"
GAMES = ("/root/ge-check/drive_c/users/steamuser/Documents/Sports Interactive/"
         "Football Manager 27/games")


def guest_saves(image: Path) -> list[tuple[str, int, str]]:
    """The image's saves as (name, bytes, modified), from debugfs's own listing."""
    listing = subprocess.run(["debugfs", "-R", f'ls -l "{GAMES}"', str(image)],
                             capture_output=True, text=True, check=True).stdout
    # <inode> <mode> (<links>) <uid> <gid> <size> <date> <time> <name with spaces>
    shape = re.compile(r"^\s*(\d+)\s+(\S+)\s+\(\d+\)\s+\d+\s+\d+\s+"
                       r"(\d+)\s+(\d{2}-\w{3}-\d{4})\s+(\d{2}:\d{2})\s+(.+)$")
    saves = []
    for line in listing.splitlines():
        match = shape.match(line)
        if not match or not match.group(6).endswith(".fm"):
            continue
        _, _, size, date, time, name = match.groups()
        saves.append((name, int(size), f"{date} {time}"))
    return saves


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--image", type=Path, default=LAB / "game-root.ext4")
    parser.add_argument("--out", type=Path,
                        default=Path.home() / "Games" / "FM27-test" / "saves",
                        help="where the verified copy lands; the window watches this folder")
    parser.add_argument("--name", help="the save to take; newest when omitted")
    parser.add_argument("--fm", default=str(Path(__file__).resolve().parent.parent.parent
                                           / "target/release/fm"),
                        help="the CLI used to verify the copy opens")
    parser.add_argument("--force", action="store_true",
                        help="take the copy even with the guest running (it is verified either way)")
    arguments = parser.parse_args()

    if not arguments.image.is_file():
        print(f"no image at {arguments.image}", file=sys.stderr)
        return 2
    running = subprocess.run(["pgrep", "-c", "qemu-system"], capture_output=True, text=True)
    if running.stdout.strip() not in ("", "0") and not arguments.force:
        print("the guest is running: the image is mounted, so a copy taken now can be torn.\n"
              "It is verified before it is kept — pass --force to take it anyway.", file=sys.stderr)
        return 2

    saves = guest_saves(arguments.image)
    if not saves:
        print(f"no .fm files in {GAMES}", file=sys.stderr)
        return 1
    if arguments.name:
        chosen = [save for save in saves if save[0] == arguments.name]
        if not chosen:
            print(f"no save named {arguments.name}; the image holds "
                  + ", ".join(name for name, _, _ in saves), file=sys.stderr)
            return 1
        name = chosen[0][0]
    else:
        name = max(saves, key=lambda save: save[2])[0]

    scratch = Path("/tmp") / f"pull-lab-save-{datetime.now():%Y%m%d%H%M%S}.fm"
    subprocess.run(["debugfs", "-R", f'dump "{GAMES}/{name}" {scratch}', str(arguments.image)],
                   capture_output=True, check=True, text=True)

    opened = subprocess.run([arguments.fm, "info", str(scratch)], capture_output=True, text=True)
    if opened.returncode != 0:
        scratch.unlink(missing_ok=True)
        print("the copy does not open as a save, so it was deleted rather than kept:\n"
              + opened.stderr.strip(), file=sys.stderr)
        return 1
    date = re.search(r"In-game date\s+(\S+)", opened.stdout)

    arguments.out.mkdir(parents=True, exist_ok=True)
    stem = Path(name).stem
    target = arguments.out / f"{stem} (lab {datetime.now():%Y-%m-%d %H-%M}).fm"
    scratch.replace(target)
    print(f"{target}")
    print(f"{target.stat().st_size} bytes, in-game date {date.group(1) if date else 'unreadable'}"
          f" — the window picks it up within a few seconds")
    return 0


if __name__ == "__main__":
    sys.exit(main())
