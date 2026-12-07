#!/bin/sh
# Build the FmAgent release companion against the specified Steam installation.
set -eu

if [ "$#" -lt 1 ] || [ "$#" -gt 3 ]; then
    echo "Usage: $0 GAME_DIR [OUTPUT_DIR [APP_MANIFEST]]" >&2
    exit 2
fi

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
game_dir=$(CDPATH= cd -- "$1" && pwd -P)
output=${2:-"$root/plugin/dist"}
manifest=${3:-"$(dirname "$(dirname "$game_dir")")/appmanifest_${FM_STEAM_APP_ID:-4530370}.acf"}

# Steam writes one quoted key and value per line in the app manifest.
manifest_value() {
    awk -F '"' -v key="$1" '$2 == key { print $4 }' "$manifest"
}

if [ ! -r "$manifest" ] || [ "$(manifest_value installdir)" != "$(basename "$game_dir")" ]; then
    echo "Expected the Steam app manifest for $game_dir." >&2
    exit 1
fi

build_id=$(manifest_value buildid)
case "$build_id" in
    ''|*[!0-9]*) echo "The Steam manifest must contain a numeric buildid." >&2; exit 1 ;;
esac
revision=$(git -C "$root" rev-parse --short HEAD)
if ! git -C "$root" diff --quiet HEAD -- plugin; then
    echo "Commit the plugin source changes before packaging revision $revision." >&2
    exit 1
fi

scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
trap 'exit 1' HUP INT TERM
mkdir -p "$output"
output=$(CDPATH= cd -- "$output" && pwd)
archive="$output/fm-agent-steam-$build_id-$revision.zip"

FM_GAME_DIR="$game_dir" "$root/plugin/build.sh"
cp "$root/plugin/dist/FmAgent.dll" "$scratch/FmAgent.dll"
printf '%s\n' "$build_id" > "$scratch/FmAgent.build"
cp "$root/LICENSE" "$scratch/LICENSE"
cp "$root/THIRD_PARTY_NOTICES.md" "$scratch/THIRD_PARTY_NOTICES.md"
(
    cd "$scratch"
    zip -q fm-agent.zip FmAgent.dll FmAgent.build LICENSE THIRD_PARTY_NOTICES.md
)
mv "$scratch/fm-agent.zip" "$archive"
printf 'Plugin companion for Steam build %s: %s\n' "$build_id" "$archive"
