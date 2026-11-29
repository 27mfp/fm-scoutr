# Handoff — the in-game bridge, after the reading phase

State: the tree is clean at `c228d94`, 28 Rust tests pass, and the game is not running. Everything
below was verified against a real save (Inter Miami, 27.1.1, Proton).

## What works, verified in the game

| Tool | Result |
|---|---|
| `game_inbox` | 12 messages, 9 unread; title, body, sender **name and club job**, time, age, deadline, read, `can_respond`, `responded` |
| `game_inbox_message` | one message in full: body, deadline, `has_suggestions` with `["attachment","actions"]`, attachment reference, all 48 properties |
| `game_inbox_fields` | every property the game exposes for a message, by index |
| `game_bridge_ping`, `game_ui_dump` | the UI tree of the 7 `UIDocument`s (shell only: the game renders content in runtime panels) |

Safety properties in place: a 4 ms wall-clock budget per tick (plus 8 actions), a 10 s / 600 frame
watchdog, every channel the job opened closed before the reply, and
`BepInEx/plugins/FmAgent/off` disabling the plugin at load.

## `game_inbox_options` was removed, not shipped

The op was withdrawn from both sides. Whatever its state, a request that can block the game's main
thread has no place in a build people use, and the chain was doing exactly that: calling the op at the
main menu (no save) hung the process and stopped the bridge from answering `ping` at all.

The three safety guards added alongside the removal stay: `Tick` catches an exception and fails the
job instead of leaving it pending, `Begin` abandons a job older than 15 s, and the wall-clock budget
per tick is 4 ms. After the removal, verified: at the menu `ping` answers, `game_inbox` fails fast
with "no active manager", `ping` still answers; in the save, 12 messages with sender and job, partial
false, `ping` healthy.

## The chain, as it stood

The chain is `row → SpeakTo → Actions → PrimaryNpcWithActions → Actions → RequiredActions`.
Progress and the exact failure modes, in order:

1. `SpeakTo` did not deliver — **fixed**: the chain's state fields must come from the row's own
   enumerated property ids, not from a name lookup in the global registry. The fields reader was
   already doing this.
2. `Actions` then failed with *the value is not a reference*: `ReferenceOf(channel)` returns null.
3. Chaining the next channel by **binding path** (root = the parent channel's node) **froze the
   game** and was reverted. Do not try it again.
4. The Options job **hangs instead of erroring** when a link never arrives: the watchdog does not
   complete its task, so the bridge reports "the game did not run the request in time" and the game
   is left with an unfinished job. This is a bug, not a limitation.

## The plan, in order

1. **Make the Options job abort properly.** A job that reaches 10 s or 600 frames must complete its
   task with `Error` (and clean up), exactly like `inbox_list` does. Nothing else can be trusted
   until a failing chain fails fast.
2. **Port `Raw` and `ResolveValue` from the upstream verbatim.** Ours differs:
   `Raw(value)` there returns null for `SI.Core.DynamicNumber` and `FM.GamePlugin.GameDate`, and
   `ResolveValue(handle, path)` walks **into** records and lists by path (`PrimaryNpcWithActions` may
   be reached that way). If `Actions` is not a reference in our reading, the difference is in this
   pair of functions, not in the chain.
3. **Instrument one line per link** before resolving: the value's `DataType.FullName` and the raw
   object's IL2CPP type. One cycle of that answers what four cycles of guessing did not.
4. **Only then dispatch**: the offered record carries `ActionResponseId` and `ActionResponseValue`;
   reply is the native event `27`. After dispatching, re-read the message and require
   `responded: true` before reporting success.

Keep the chain behind a flag (`{"chain": true}`) until it is proven, so a bad build cannot stall the
game again; the default must stay the read-only path that already works.

## Build, deploy, test

```sh
cd tools/fmagent/plugin
PATH=/tmp/opencode/dotnet:$PATH \
FM_GAME_DIR="$HOME/.local/share/Steam/steamapps/common/Football Manager 27" \
  dotnet build -c Release -o dist
cp dist/FmAgent.dll "$HOME/.local/share/Steam/steamapps/common/Football Manager 27/BepInEx/plugins/FmAgent/"

steam -applaunch 4530370          # first run generates BepInEx/interop, ~2 min
cd ../                        # load the career by clicking the Inter Miami card
./linux_ui.py click --title Football --x <x> --y <y>
cd /home/miguel/Code/fm-scoutr && printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"game_inbox","arguments":{}}}' \
  | ./target/debug/fm-mcp
```

The game needs `WINEDLLOVERRIDES="winhttp=n,b" %command%` in its Steam launch options, and BepInEx
6 (`Unity.IL2CPP-win-x64`) unpacked into the game root.

## Rules learned the expensive way

- `winmm.dll` in the game directory is the crack's loader; the legit install needs no injection at all.
- IL2CPP from a thread that is not the game's UI thread breaks the session load: the plugin runs
  everything from `Update` through a queue.
- Calling the game's own `Bindings.Update()` from our `Update` stalls the UI. Never do it.
- A channel opened by a job must be closed by that job, every time, in every path.
- Clicks compete with the physical pointer; `vptr` (a virtual pointer) is the only reliable way to
  click, and it is a fallback, not the plan.
- The game defaults to Steam Cloud: saves live under `AppData/Local/Sports Interactive/.../cloud/games`
  as well as `Documents/.../games`.

## Reference

Upstream (MIT) to study for the chain: <https://github.com/MadDogFG/fm27-assistant-mcp> —
`bepinex-plugin/FMAssistant/LiveTools.cs` (`Open`, `Raw`, `ResolveValue`, `ResolveReference`) and
`NewsCommands.cs` (`Offered`, `Prepare`). Notes already in this repo: `tools/fmagent/BEPINEX-NOTES.md`
and `tools/fmagent/INBOX-PLAN.md`.
