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
## Note
BepInEx 6.0.0-be.793 exposes `BasePlugin`, not `BaseUnityPlugin`, so a
MonoBehaviour driver is injected at runtime and calls `Plugin.Update()`.
## Attribution
Patterned after MadDogFG/fm27-assistant-mcp (MIT); transport, main-thread
plumbing and UI reflection are written independently.
