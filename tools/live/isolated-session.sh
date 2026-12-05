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

cat >"$dir/hyprland.conf" <<CONF
monitor = , 1920x1080, auto, 1
xwayland {
    enabled = true
}
misc {
    disable_hyprland_logo = true
    disable_splash_rendering = true
}
exec-once = $dir/write-env.sh
CONF

env -u DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE Hyprland -c "$dir/hyprland.conf" >"$dir/hyprland.log" 2>&1 &
echo "$!" >"$dir/session/hyprland.pid"
for _ in $(seq 1 300); do [ -f "$dir/session/mcp-env.sh" ] && break; sleep 0.1; done
[ -f "$dir/session/mcp-env.sh" ] || {
    echo "the nested session did not start; tail of $dir/hyprland.log:" >&2
    tail -n 20 "$dir/hyprland.log" >&2 || true
    kill "$(cat "$dir/session/hyprland.pid")" 2>/dev/null || true
    exit 1
}
# Require the host's window rule before starting Steam or issuing game input.
if ! hyprctl clients -j | jq -e --argjson pid "$(cat "$dir/session/hyprland.pid")" '
    any(.[]; .pid == $pid and .class == "aquamarine" and .workspace.name == "fm-agent")
' >/dev/null; then
    echo "The nested compositor must open on the host's fm-agent workspace." >&2
    kill "$(cat "$dir/session/hyprland.pid")"
    exit 1
fi
. "$dir/session/mcp-env.sh"

# Steam runs inside the nested session so the game opens there and inherits FM_BRIDGE_PORT;
# WINEDLLOVERRIDES loads BepInEx (the winhttp proxy) only for this Steam, not the host's.
# FM_AGENT_SKIP_INTRO=1 skips splash videos and the photosensitivity pause in live test sessions
# (override with FM_AGENT_SKIP_INTRO=0 if testing startup itself).
FM_AGENT_SKIP_INTRO="${FM_AGENT_SKIP_INTRO:-1}" WINEDLLOVERRIDES="winhttp=n,b" setsid steam "$@" >"$dir/steam.log" 2>&1 &
echo "isolated session ready ($dir/session/mcp-env.sh):"
cat "$dir/session/mcp-env.sh"
