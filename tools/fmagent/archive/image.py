#!/usr/bin/env python3
"""Install the fmagent winmm proxy into the FM27 guest disk image, or read its output back.

The guest image is a raw ext4 file that QEMU mounts read-write while the VM runs. Every mutating
operation refuses to run unless the VM is stopped and the image is not mounted, then mounts the image
through a loop device (sudo) and copies files with the normal filesystem. Writing the raw image with
debugfs was tried first and left group 0's block bitmap inconsistent; a loop mount does not.

Two directories matter and they are not the same one:

* the game lives in ``<prefix>/drive_c/FM27`` and holds ``winmm.dll`` (the payload slot);
* ``chdir`` uses ``/root/prefix/drive_c/FM27`` but the launcher exports ``WINEPREFIX=/root/ge-check``,
  so the payload's ``C:\\fmagent`` lands in ``/root/ge-check/drive_c/fmagent``.

Both are found automatically.

    ./image.py install            # copy winmm.dll into every game directory (keeps a host backup)
    ./image.py modules            # repair the virtio-gpu modules after a kernel update
    ./image.py read               # print what the payload wrote, from every prefix
    ./image.py restore <backup>   # put a previous winmm.dll back
"""

from __future__ import annotations

import argparse
import hashlib
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
LAB = Path.home() / "Games" / "FM27-test" / "lab"
DEFAULT_IMAGE = LAB / "game-root.ext4"
GAME_DIRS = "root/*/drive_c/FM27"
AGENT_DIRS = "root/*/drive_c/fmagent"
MODULES = {
    "virtio_dma_buf.ko": "kernel/drivers/virtio/virtio_dma_buf.ko.zst",
    "virtio_gpu.ko": "kernel/drivers/gpu/drm/virtio/virtio-gpu.ko.zst",
    # Without this one Xorg has no keyboard or pointer at all: the guest boots,
    # /dev/dri works, the game renders, and nothing can be clicked.
    "virtio_input.ko": "kernel/drivers/virtio/virtio_input.ko.zst",
}
OUT_FILES = (
    "status.txt",
    "api-probes.txt",
    "api-classes.tsv",
    "api-methods.tsv",
    "heartbeat.txt",
    "api-fields.tsv",
    "api-statics.tsv",
    "api-instances.tsv",
)


def run(args: list[str], check: bool = True, **kwargs) -> subprocess.CompletedProcess:
    result = subprocess.run(args, capture_output=True, text=True, **kwargs)
    if check and result.returncode != 0:
        sys.exit(f"{' '.join(args)} failed: {result.stderr or result.stdout}")
    return result


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def copy_to(source: Path, target: Path) -> None:
    """Copy a host file into the image, owned by root as the guest expects."""
    run(["sudo", "-n", "install", "-m", "0644", "-o", "0", "-g", "0", str(source), str(target)])


def copy_from(source: Path, target: Path) -> None:
    """Copy a file out of the image and give it back to this user."""
    run(["sudo", "-n", "cp", "-p", str(source), str(target)])
    run(["sudo", "-n", "chown", f"{os.getuid()}:{os.getgid()}", str(target)])


def vm_running() -> str | None:
    for name in ("game-vm.pid", "game-launcher.pid"):
        try:
            pid = int((LAB / name).read_text().strip())
        except (OSError, ValueError):
            continue
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            continue
        except PermissionError:
            return f"{name}: pid {pid} exists but belongs to another user"
        return f"{name}: pid {pid} is alive"
    qemu = run(["pgrep", "-x", "qemu-system-x86"], check=False)
    if qemu.stdout.strip():
        return "a qemu-system process is running"
    return None


def mounted_at(image: Path) -> bool:
    resolved = str(image.resolve())
    try:
        with open("/proc/mounts", encoding="utf-8") as mounts:
            return any(resolved in line.split() for line in mounts)
    except OSError:
        return False


class Mounted:
    """Loop-mount the guest image read-write for the duration of a block."""

    def __init__(self, image: Path):
        self.image = image
        self.point = Path(tempfile.mkdtemp(prefix="fmagent-image-"))

    def __enter__(self) -> Path:
        if not self.image.is_file():
            sys.exit(f"no image at {self.image}")
        running = vm_running()
        if running:
            sys.exit(f"refusing to touch the image while the guest may use it ({running})")
        if mounted_at(self.image):
            sys.exit(f"refusing to touch {self.image}: it is mounted")
        run(["sudo", "-n", "mount", "-o", "loop,rw", str(self.image), str(self.point)])
        return self.point

    def __exit__(self, *exc) -> None:
        run(["sync"], check=False)
        run(["sudo", "-n", "umount", str(self.point)], check=False)
        shutil.rmtree(self.point, ignore_errors=True)


def game_dirs(root: Path, selector: str) -> list[Path]:
    if selector == "auto":
        return sorted(root.glob(GAME_DIRS))
    return [root / selector]


def agent_dirs(root: Path) -> list[Path]:
    return sorted(root.glob(AGENT_DIRS))


def cmd_install(args: argparse.Namespace) -> None:
    if not args.force_winmm:
        sys.exit(
            "refusing to replace winmm.dll: that file is the crack's loader (it imports "
            "artifact.dll by ordinal) and replacing it breaks the game's licence check. "
            "Pass --force-winmm only for a deliberate, short experiment."
        )
    dll = Path(args.dll).expanduser().resolve()
    if not dll.is_file():
        sys.exit(f"no DLL at {dll}; run ./build.sh first")
    backups = LAB / "backups"
    backups.mkdir(exist_ok=True)
    with Mounted(Path(args.image).expanduser()) as root:
        found = game_dirs(root, args.game_dir)
        if not found:
            sys.exit("no game directory found; pass --game-dir")
        for game in found:
            target = game / "winmm.dll"
            original = backups / f"winmm.original.{game.parent.parent.name}.dll"
            if target.exists() and not original.exists():
                copy_from(target, original)
                print(f"backed up the original ({sha256(original)[:12]}) to {original}")
            copy_to(dll, target)
            check = Path(tempfile.mkdtemp(prefix="fmagent-check-")) / "winmm.dll"
            copy_from(target, check)
            if sha256(check) != sha256(dll):
                sys.exit(f"copy verification failed for {target}")
            check.unlink()
            print(f"installed winmm.dll ({sha256(dll)[:12]}) -> {target.relative_to(root)}")


def cmd_restore(args: argparse.Namespace) -> None:
    backup = Path(args.backup).expanduser().resolve()
    if not backup.is_file():
        sys.exit(f"no backup at {backup}")
    with Mounted(Path(args.image).expanduser()) as root:
        found = game_dirs(root, args.game_dir)
        if not found:
            sys.exit("no game directory found; pass --game-dir")
        for game in found:
            copy_to(backup, game / "winmm.dll")
            print(f"restored {game.relative_to(root)}/winmm.dll from {backup}")


def cmd_modules(args: argparse.Namespace) -> None:
    release = os.uname().release
    modules = Path("/usr/lib/modules") / release
    if not modules.is_dir():
        sys.exit(f"no modules for the running kernel at {modules}")
    backups = LAB / "backups"
    backups.mkdir(exist_ok=True)
    with Mounted(Path(args.image).expanduser()) as root:
        for name, relative in MODULES.items():
            source = modules / relative
            if not source.is_file():
                sys.exit(f"missing {source}")
            target = root / name
            if target.exists() and not (backups / f"{name}.old").exists():
                copy_from(target, backups / f"{name}.old")
            shutil.copy2(source, backups / source.name)
            run(["zstd", "-d", "-f", "-q", str(backups / source.name), "-o", str(backups / name)])
            copy_to(backups / name, target)
            print(f"installed {name} for {release} ({target.stat().st_size} bytes)")
        print("the guest insmods these at boot; reboot the VM to pick them up")


def cmd_read(args: argparse.Namespace) -> None:
    out = Path(args.out).expanduser().resolve()
    running = vm_running()
    if running:
        print(f"note: the guest may still be running ({running}); the image is mounted by QEMU, "
              f"so this snapshots a filesystem that is being written.\n", file=sys.stderr)
    total = 0
    with Mounted(Path(args.image).expanduser()) as root:
        for agent in agent_dirs(root):
            print(f"## {agent.relative_to(root)}")
            for name in OUT_FILES:
                source = agent / name
                if not source.exists():
                    print(f"   {name}: absent")
                    continue
                destination = out / f"{agent.parent.parent.name}-{name}"
                destination.parent.mkdir(parents=True, exist_ok=True)
                copy_from(source, destination)
                lines = destination.read_text(errors="replace").splitlines()
                print(f"   {name}: {len(lines)} lines -> {destination}")
                total += 1
                if name in ("status.txt", "api-probes.txt"):
                    for line in lines[-25:] if name == "status.txt" else lines:
                        print("      " + line)
    if not total:
        sys.exit("no payload output found; did the game load winmm.dll?")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--image", default=str(DEFAULT_IMAGE))
    parser.add_argument("--game-dir", default="auto",
                        help="game directory relative to the image root, or 'auto'")
    sub = parser.add_subparsers(dest="command", required=True)

    install = sub.add_parser("install")
    install.add_argument("--dll", default=str(HERE / "winmm.dll"))
    install.add_argument("--force-winmm", action="store_true")
    install.set_defaults(func=cmd_install)

    restore = sub.add_parser("restore")
    restore.add_argument("backup")
    restore.set_defaults(func=cmd_restore)

    sub.add_parser("modules").set_defaults(func=cmd_modules)

    read = sub.add_parser("read")
    read.add_argument("--out", default=str(HERE / "out"))
    read.set_defaults(func=cmd_read)

    args = parser.parse_args()
    args.func(args)


if __name__ == "__main__":
    main()
