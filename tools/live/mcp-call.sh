#!/usr/bin/env bash
# Call one fm-mcp tool against the isolated test game and print its text result.
#
#   tools/live/mcp-call.sh TOOL [JSON_ARGS]
#
# The isolated session's display and bridge variables are sourced from FM_LIVE_ENV (default: the
# mcp-env.sh of the session named in /tmp/fm-scoutr-isolated-current); see
# docs/game/README.md#isolated-desktop-for-live-tests. FMCALL_TIMEOUT bounds the call (90 s).
set -u
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
env_file=${FM_LIVE_ENV:-"$(cat /tmp/fm-scoutr-isolated-current 2>/dev/null)/mcp-env.sh"}
[ -f "$env_file" ] && . "$env_file"
args=${2:-'{}'}
printf '%s\n' "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"$1\",\"arguments\":$args}}" \
  | timeout "${FMCALL_TIMEOUT:-90}" "${FM_MCP:-$root/target/debug/fm-mcp}" \
  | jq -r '.result.content[0].text // .'
