#!/bin/sh
# Build the window and put it where the desktop's launcher finds it.
#
# The launcher reads a .desktop file and an icon from the user's data directory, and the binary
# from somewhere on PATH; this is the whole of that, so an update is one command rather than a
# sequence somebody has to remember. It writes nothing inside the repository.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}
bin=${XDG_BIN_HOME:-$HOME/.local/bin}
entry=$data/applications/fm-scoutr.desktop
icon=$data/icons/hicolor/scalable/apps/fm-scoutr.svg

cargo build --release --locked -p fm-app --manifest-path "$root/Cargo.toml"

mkdir -p "$bin" "$data/applications" "$data/icons/hicolor/scalable/apps" "$data/licenses/fm-scoutr"
install -m 0755 "$root/target/release/fm-scoutr" "$bin/fm-scoutr"
install -m 0644 "$root/crates/fm-app/assets/fm-scoutr.svg" "$icon"
install -m 0644 "$root/crates/fm-app/assets/icons/LICENSE" "$data/licenses/fm-scoutr/LICENSE.lucide"

cat >"$entry" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Scoutr
GenericName=Football Manager save explorer
Comment=Explore saves, compare snapshots and manage backups
Exec=$bin/fm-scoutr
Icon=fm-scoutr
Terminal=false
Categories=Game;
Keywords=football manager;fm;save;scout;catalog;
StartupNotify=false
DESKTOP

# The app sets a window title but no WM_CLASS of its own, so a compositor rule that matches the
# binary's name is what lets a reader place it.
chmod 0644 "$entry"
if command -v desktop-file-validate >/dev/null 2>&1; then
	desktop-file-validate "$entry"
fi
if command -v update-desktop-database >/dev/null 2>&1; then
	update-desktop-database "$data/applications" >/dev/null 2>&1 || true
fi

printf 'installed %s\n' "$bin/fm-scoutr"
printf 'launcher entry %s\n' "$entry"
