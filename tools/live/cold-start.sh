#!/usr/bin/env bash
# Open a verified experiment save on the isolated desktop and read its team selection.
set -euo pipefail
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
exec "$here/experiment-session.py" "$@" -- bash -euo pipefail -c '
    call=$1
    "$call" game_open_panel "{\"panel\":\"FullScreenTeamSelection\"}" | jq -e ".dispatched"
    for _ in {1..30}; do
        if "$call" game_state | jq -e "(.open_panels // []) | index(\"FullScreenTeamSelection\")" >/dev/null; then
            "$call" game_lineup_read | jq -e ".pitch | select(type == \"object\" and .filled != null and .total != null) | {filled,total,verified}"
            exit
        fi
        sleep 1
    done
    echo "The team selection did not open" >&2
    exit 1
' _ "$here/mcp-call.sh"
