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
Property values arrive on later game frames and the streamed list materialises rows
progressively, so a request is completed by the main-thread driver (batching a few rows per
frame) while the socket waits. A field the game does not expose is `null`, never guessed.
A request that cannot even open the inbox (no save loaded, unknown property, no manager)
fails as `{"ok":false,"error":"<Type>: <message>"}`; an interrupted page is a success with
`"partial": true`.

`inbox_list` (complete inbox; index 0 is the list's head row):

```json
{"count": 12, "returned": 12, "unread": 9, "partial": false, "messages": [
  {"index": 0, "id": "1970170212:451", "title": "Regras de Selecção do Plantel",
   "body": "Estão aqui as regras em vigor para a MLS desta época.",
   "read": false, "important": false, "priority": false,
   "can_respond": false, "responded": false,
   "time": "08:53", "age": "Agora mesmo", "deadline": "Agora", "action": 117,
   "has_attachments": false, "speak_to": null,
   "sender": {"identity": "1970170212:123", "name": "…", "job": "…"}}
]}
```

- `count` is the real total (re-read from the live list at the end); `messages` holds at
  most the first 200 rows and `returned` says how many came back.
- `partial` is true when the page ended early: the 15 s deadline expired, or rows the game
  had counted never materialised (a streamed list) within ~3 s. It is never a failure.
- `title` is `ManagerTaskTitle`, falling back to `DynamicTitle`, then `NewsTitleString`
  (the `News*String` properties return templates with embedded serialized arguments).
- `body` is `NewsFirstBubbleSpeechString`, falling back to `NewsBodyString`.
- `action` is `NewsItemAction` as an int; `has_attachments` is `AttachmentsNewsItem`
  non-empty; `speak_to` is the identity of the `SpeakTo` reference or null.
- `sender` is the `NewsPersonSender` person: its persistent identity plus `name`/`job`,
  which are discovered at runtime by enumerating the sender's own properties and opening
  the best name-/job-looking candidates (the settled property names are logged to the
  BepInEx log per distinct sender). `sender` is null when the row has no sender reference.

`inbox_fields` (discovery: every property the first message exposes, capped at 100):

```json
{"count": 50, "partial": false, "properties": [{"name": "NewsTitleString", "value": "…"}, …]}
```

Values are rendered as strings: scalars verbatim, references as `Type@identity`, records
as `{0x<key>=value,…}` and lists as `[value,…]` (truncated). This is how the field mapping
above was found; use it again after a game update before trusting the row fields.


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

