#!/usr/bin/env bash
# Run as the probe command of experiment-session.py with the candidate plugin installed.
set -euo pipefail

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
call="$here/mcp-call.sh"
: "${FM_EXPERIMENT_SAVE:?Run through experiment-session.py}"
: "${FM_LIVE_ENV:?The isolated display and bridge are required}"

test -f "$FM_LIVE_ENV"
. "$FM_LIVE_ENV"

wait_card() {
    local expected=$1
    for _ in {1..15}; do
        if "$call" game_state | jq -e --argjson expected "$expected" '
            .phase == "in_game" and ((.open_panels | index("GoOnHolidayCard") != null) == $expected)
        ' >/dev/null; then
            return
        fi
        sleep 1
    done
    "$call" game_state >&2
    echo "The holiday card did not reach open=$expected" >&2
    return 1
}

cancel_card() {
    local card cancel
    card=$("$call" game_ui_find '{"name":"GoOnHolidayCard","limit":5}' |
        jq -er '[.matches[] | select(.shown and .name == "GoOnHolidayCard") | .path]
            | if length == 1 then .[0] else error("Expected one holiday card") end')
    cancel=$("$call" game_ui_find "$(jq -nc --arg card "$card" '{name:"CancelButton",under:$card}')" |
        jq -er '[.matches[] | select(.shown and .enabled and .name == "CancelButton") | .path]
            | if length == 1 then .[0] else error("Expected one cancel button") end')
    "$call" game_ui_press "$(jq -nc --arg path "$cancel" '{path:$path,expect:"CancelButton"}')" >/dev/null
    wait_card false
}

stop_log() {
    "$call" game_event_log '{"action":"stop"}' >/dev/null
}

"$call" game_state | jq -e '.phase == "in_game" and .is_processing == false'
"$call" game_open_panel '{"panel":"PortalScreen"}' | jq -e '.dispatched == true'
"$here/bridge.py" '{"op":"open_secondary_tab","panel":"GoOnHolidayCard","asset_guid":"7ee51df42b0a89646a12ba40c2446ee5"}' |
    jq -e 'if .ok and .result.dispatched and .result.event == "FM.UI.SelectSubtabEvent"
        then .result else error(tostring) end'
wait_card true
cancel_card

"$call" game_event_log '{"action":"start","ui":true,"writes":true}' |
    jq -e '.recording and (.failed | length == 0)'
trap stop_log EXIT

"$call" game_holiday_go '{"days":3,"confirm":false}' |
    jq -e '.started == false and .days == 3'
"$call" game_event_log '{"action":"read"}' | jq -e '
    any(.entries[];
        .event == "FM.UI.SelectSubtabEvent" and .payload.panel == "GoOnHolidayCard"
        and .payload.secondary and .payload.object_id == -1)
    and any(.entries[];
        .stream == "write" and .property == "ReturnNumberDays" and .value == "3")
'
cancel_card
