#!/bin/sh
# Start the isolated desktop for live tests: a nested Hyprland and, inside it, Steam with the
# BepInEx override and the test bridge port. See docs/game/README.md#isolated-desktop-for-live-tests.
#
#   tools/live/isolated-session.sh [steam arguments...]
#
# Writes the session's variables to $FM_LIVE_DIR/session/mcp-env.sh and names that folder in
# /tmp/fm-scoutr-isolated-current, which is where mcp-call.sh looks for them.
set -eu
dir=${FM_LIVE_DIR:-"${XDG_STATE_HOME:-$HOME/.local/state}/fm-scoutr/live"}
port=${FM_BRIDGE_PORT:-27128}

if pgrep -f steamrt64/steam >/dev/null; then
    echo "Steam is already running (on the host or in an earlier session); quit it first with steam -shutdown." >&2
    exit 1
fi

mkdir -p "$dir/session"
rm -f "$dir/session/mcp-env.sh"

# Runs inside the nested session: records its display variables once Xwayland is up.
cat >"$dir/write-env.sh" <<ENV
#!/bin/sh
for _ in \$(seq 1 100); do [ -n "\${DISPLAY-}" ] && break; sleep 0.1; done
cat >"$dir/session/mcp-env.sh.tmp" <<VARS
export WAYLAND_DISPLAY=\$WAYLAND_DISPLAY
export DISPLAY=\${DISPLAY-:1}
export HYPRLAND_INSTANCE_SIGNATURE=\$HYPRLAND_INSTANCE_SIGNATURE
export FM_BRIDGE_ADDR=127.0.0.1:$port
export FM_BRIDGE_PORT=$port
VARS
mv "$dir/session/mcp-env.sh.tmp" "$dir/session/mcp-env.sh"
echo "$dir/session" >/tmp/fm-scoutr-isolated-current
ENV
chmod +x "$dir/write-env.sh"

# Hyprland 0.57 reads a Lua config (the Lua manager silently ignores a hyprlang .conf, so
# write-env.sh never ran and the session looked stuck, live 2026-12-08).
rm -f "$dir/hyprland.conf"
cat >"$dir/hyprland.lua" <<CONF
hl.monitor({ output = "", mode = "1920x1080@60", position = "0x0", scale = 1 })
hl.config({
  general = { gaps_in = 0, gaps_out = 0, border_size = 0 },
  xwayland = { enabled = true, force_zero_scaling = true },
  misc = { disable_hyprland_logo = true, disable_splash_rendering = true },
})
-- Keep Steam and the BepInEx console off workspace 1 so Football Manager 27
-- always starts in true 1920x1080 fullscreen without being half-tiled.
hl.window_rule({ match = { class = "^(steam)$" }, workspace = "2 silent" })
hl.window_rule({ match = { title = "^(BepInEx.*)$" }, workspace = "2 silent" })
hl.window_rule({ match = { initial_title = "(.*fm\\\\.exe.*)$" }, workspace = "2 silent" })
hl.window_rule({ match = { title = "^(Football Manager.*)$" }, workspace = "1", fullscreen = true })
hl.on("hyprland.start", function()
  hl.exec_cmd("$dir/write-env.sh")
end)
CONF

setsid env -u DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE Hyprland -c "$dir/hyprland.lua" </dev/null >"$dir/hyprland.log" 2>&1 &
echo "$!" >"$dir/session/hyprland.pid"
for _ in $(seq 1 300); do [ -f "$dir/session/mcp-env.sh" ] && break; sleep 0.1; done
[ -f "$dir/session/mcp-env.sh" ] || {
    echo "the nested session did not start; tail of $dir/hyprland.log:" >&2
    tail -n 20 "$dir/hyprland.log" >&2 || true
    kill "$(cat "$dir/session/hyprland.pid")" 2>/dev/null || true
    exit 1
}
# Some Omarchy installs place nested windows on the hidden ghost workspace. Move
# only the compositor we just started, and verify isolation before starting Steam.
nested_pid=$(cat "$dir/session/hyprland.pid")
placement=$(hyprctl clients -j | jq -r --argjson pid "$nested_pid" '
    .[] | select(.pid == $pid and .class == "aquamarine") | .workspace.name
')
if [ "$placement" = "special:ghost" ]; then
    hyprctl eval "
for _, w in ipairs(hl.get_workspace_windows('special:ghost')) do
  if w.pid == $nested_pid and w.class == 'aquamarine' then
    hl.dispatch(hl.dsp.window.move({ workspace = 'name:fm-agent', follow = false, window = w }))
  end
end
" >/dev/null 2>&1 || true
fi
if ! hyprctl clients -j | jq -e --argjson pid "$nested_pid" '
    any(.[]; .pid == $pid and .class == "aquamarine" and .workspace.name == "fm-agent")
' >/dev/null; then
    echo "The nested compositor must open on the host's fm-agent workspace." >&2
    kill "$nested_pid"
    exit 1
fi
# Ensure the host aquamarine window is fullscreen (1920x1080, zero gaps/borders)
# and force the nested WAYLAND-1 output to exact 1920x1080@60 before Steam starts.
hyprctl eval "
for _, w in ipairs(hl.get_workspace_windows('name:fm-agent')) do
  if w.pid == $nested_pid and w.class == 'aquamarine' then
    hl.dispatch(hl.dsp.window.fullscreen({ mode = 'fullscreen', action = 'set', window = w }))
  end
end
" >/dev/null 2>&1 || true
. "$dir/session/mcp-env.sh"
hyprctl keyword monitor "WAYLAND-1,1920x1080@60,0x0,1" >/dev/null 2>&1 || true

# Steam runs inside the nested session so the game opens there and inherits FM_BRIDGE_PORT;
# WINEDLLOVERRIDES loads BepInEx (the winhttp proxy) only for this Steam, not the host's.
# FM_AGENT_SKIP_INTRO=1 skips splash videos and the photosensitivity pause in live test sessions
# (override with FM_AGENT_SKIP_INTRO=0 if testing startup itself).
# Strip Electron/Ozone overrides and reset TMPDIR to /tmp so steamwebhelper (X11 CEF inside
# Steam's container) does not hang when this script is started from an Electron/agent harness.
env -u OZONE_PLATFORM -u ELECTRON_OZONE_PLATFORM_HINT -u ELECTRON_RUN_AS_NODE -u CHROME_DESKTOP \
    TMPDIR=/tmp FM_AGENT_SKIP_INTRO="${FM_AGENT_SKIP_INTRO:-1}" WINEDLLOVERRIDES="winhttp=n,b" \
    setsid steam "$@" </dev/null >"$dir/steam.log" 2>&1 &
# An agent harness may reap a background child when this script returns, and Steam writes its
# own log to console-linux.txt (steam.log stays empty even when Steam is fine), so wait until the
# client process exists rather than report a session without Steam (live 2026-12-09, #165).
for _ in $(seq 1 300); do pgrep -f steamrt64/steam >/dev/null && break; sleep 0.1; done
pgrep -f steamrt64/steam >/dev/null || {
    echo "Steam did not start in the nested session; see $dir/steam.log and" >&2
    echo "$HOME/.local/share/Steam/logs/console-linux.txt. game_launch can start it instead." >&2
    exit 1
}
echo "isolated session ready ($dir/session/mcp-env.sh):"
cat "$dir/session/mcp-env.sh"
