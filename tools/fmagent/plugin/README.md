# FmAgent (BepInEx 6 / IL2CPP)

Minimal bridge plugin for Football Manager 27: a loopback TCP socket whose
requests run on the game's main thread (`Update`), never on a foreign thread.
No Harmony hooks and no compile-time game types.

## Build
Requires the .NET 6 SDK and an installed FM27 with BepInEx in `BepInEx/core/`.
```sh
./build.sh                 # or: dotnet build -c Release -o dist
```

Set `FM_GAME_DIR` (or `-p:FmGameDir=...`) if the game lives elsewhere; all
references are `HintPath`s with `<Private>false</Private>`, no NuGet packages.

## Install
Copy `dist/FmAgent.dll` to `<Football Manager 27>/BepInEx/plugins/`.
On Linux/Proton, Wine must prefer the local proxy DLL:

```sh
WINEDLLOVERRIDES="winhttp=n,b" %command%
```
The socket is `127.0.0.1:27127` (`FM_BRIDGE_PORT` overrides), one compact JSON
object per line, one client at a time.

## Inbox (read-only)

The bridge can read the live manager inbox without sending a native event, writing a
property or touching the UI. Both ops open a property channel on the active `human`
reference (found by walking the game's Bindings tree for a `Human` node), open
`HumanPortalFilteredMessages` with the same contexts the upstream client uses
(`human`/`Human`, `team`/`Team`, `StringType: ""`, `PortalMessagesTab: 0`), and then read
each row's fields by name through `PropertyIdentifierSet` (never a hardcoded id).
Property values arrive on later game frames, so a request is completed by the main-thread
driver while the socket waits; a failure is answered as `{"ok":false,"error":"<Type>: <message>"}`.

`inbox_list` (complete inbox; index 0 is the list's head row):

```json
{"count": 37, "unread": 4, "messages": [
  {"index": 0, "id": "1970170212:12345", "title": "…", "body": "…",
   "read": false, "important": false, "can_respond": true, "responded": false}
]}
```

`count` is the real total; `messages` is capped at the first 200 rows. `id` is the item's
`GetPersistentIdentity()`. Any field the game does not expose is `null` (including
`unread` and `id`); booleans are only reported when the game returns a real boolean.

`inbox_fields` (discovery: every property the first message exposes, capped at 100):

```json
{"count": 42, "properties": [{"name": "NewsTitleString", "value": "…"}, …]}
```

Values are rendered as strings: scalars verbatim, references as `Type@identity`, records
as `{0x<key>=value,…}` and lists as `[value,…]` (truncated). This is for finding the
remaining fields (sender, tags, deadline) before promoting them into `inbox_list`.

## Note
BepInEx 6.0.0-be.793 exposes `BasePlugin`, not `BaseUnityPlugin`, so a
MonoBehaviour driver is injected at runtime and calls `Plugin.Update()`.

## Attribution
Inbox reading (`Inbox.cs`) is ported from **MadDogFG/fm27-assistant-mcp**
(<https://github.com/MadDogFG/fm27-assistant-mcp>), MIT-licensed: the property
channel/subscription model (`LiveTools.cs`), inbox enumeration and field names
(`NewsCommands.cs`, `InboxManagement.cs`) and the client contracts
(`mcp/inbox-tools.mjs`) are theirs; the TCP transport, main-thread driver and UI
reflection are written independently.

