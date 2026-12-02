#!/usr/bin/env bash
# Cold start through MCP alone: game_launch -> game_state -> game_load_career -> game_state ->
# game_open_panel FullScreenTeamSelection -> game_lineup_read. With --deploy it first stops the test
# game and copies plugin/dist/FmAgent.dll into FM_GAME_DIR (setup, not MCP).
set -u
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(CDPATH= cd -- "$here/../.." && pwd)
call="$here/mcp-call.sh"
game=${FM_GAME_DIR:-"$HOME/.local/share/Steam/steamapps/common/Football Manager 27"}
app=${FM_STEAM_APP_ID:-4530370}
if [ "${1:-}" = --deploy ]; then
  pkill -f 'Football Manager 27\\fm.exe'
  for _ in $(seq 1 60); do pgrep -f "SteamLaunch AppId=$app" >/dev/null || break; sleep 2; done
  cp "$root/plugin/dist/FmAgent.dll" "$game/BepInEx/plugins/FmAgent/FmAgent.dll"
fi
t0=$(date +%s); el() { echo "[+$(( $(date +%s) - t0 ))s]"; }
wait_phase() {
  local want=$1 last= s p
  for _ in $(seq 1 100); do
    s=$("$call" game_state); p=$(echo "$s" | jq -r '.phase // empty' 2>/dev/null)
    [ "$p" != "$last" ] && echo "$(el) game_state: $(echo "$s" | head -c 300)"; last=$p
    [ "$p" = "$want" ] && return 0; sleep 3
  done
  return 1
}
echo "$(el) game_launch: $(FMCALL_TIMEOUT=400 "$call" game_launch | head -c 300)"
wait_phase main_menu || { echo "the menu never became ready"; exit 1; }
echo "$(el) game_load_career: $("$call" game_load_career | head -c 200)"
wait_phase in_game || { echo "the career never opened"; exit 1; }
# Wait on what the game reports rather than a fixed delay: the career is idle, then the panel is open.
wait_until() {
  for _ in $(seq 1 "$2"); do "$call" game_state | jq -e "$1" >/dev/null 2>&1 && return 0; sleep 1; done
  return 1
}
wait_until '.is_processing == false' 30 || { echo "the career stayed busy"; exit 1; }
echo "$(el) game_open_panel: $("$call" game_open_panel '{"panel":"FullScreenTeamSelection"}' | head -c 150)"
wait_until '.open_panels | index("FullScreenTeamSelection")' 30 || { echo "the team selection never opened"; exit 1; }
echo "$(el) game_lineup_read: $("$call" game_lineup_read | jq -c '.pitch|{filled,total,verified}')"
