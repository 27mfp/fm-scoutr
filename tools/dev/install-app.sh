#!/bin/sh
# Build the desktop app and put it where the desktop's launcher finds it.
#
# By default this builds the Tauri v2 desktop app (`fm-desktop`, binary `fm-scoutr-next`)
# along with its embedded `ui/dist` bundle and installs it as `fm-scoutr` so the existing
# app launcher entry runs the latest version. Pass `--legacy` to build and install the
# legacy GPUI window (`fm-app`) instead. It writes nothing inside the repository.
set -eu

legacy=0
if [ "${1:-}" = "--legacy" ]; then
	legacy=1
elif [ -n "${1:-}" ]; then
	printf 'usage: %s [--legacy]\n' "$0" >&2
	exit 2
fi

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}
bin=${XDG_BIN_HOME:-$HOME/.local/bin}
target_dir=${CARGO_TARGET_DIR:-$root/target}
entry=$data/applications/fm-scoutr.desktop
icon=$data/icons/hicolor/scalable/apps/fm-scoutr.svg

if [ "$legacy" -eq 1 ]; then
	cargo build --release --locked -p fm-app --manifest-path "$root/Cargo.toml"
	built_bin=$target_dir/release/fm-scoutr
else
	if command -v bun >/dev/null 2>&1; then
		(cd "$root/ui" && bun run build)
	elif command -v npm >/dev/null 2>&1; then
		(cd "$root/ui" && npm run build)
	else
		printf 'error: bun or npm is required to build ui/dist\n' >&2
		exit 1
	fi
	cargo build --release --locked -p fm-desktop --manifest-path "$root/Cargo.toml"
	built_bin=$target_dir/release/fm-scoutr-next
fi

mkdir -p "$bin" "$data/applications" "$data/icons/hicolor/scalable/apps" "$data/licenses/fm-scoutr"
install -m 0755 "$built_bin" "$bin/fm-scoutr.new"
mv -f "$bin/fm-scoutr.new" "$bin/fm-scoutr"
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

chmod 0644 "$entry"
if command -v desktop-file-validate >/dev/null 2>&1; then
	desktop-file-validate "$entry"
fi
if command -v update-desktop-database >/dev/null 2>&1; then
	update-desktop-database "$data/applications" >/dev/null 2>&1 || true
fi

printf 'installed %s\n' "$bin/fm-scoutr"
printf 'launcher entry %s\n' "$entry"
