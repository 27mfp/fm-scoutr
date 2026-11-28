# fmagent — notes from the VM lab (superseded)

> **The lab is gone.** The VM, its disk image and the crack are removed; the game now runs from
> Steam under Proton (27.1.1, native GPU). Everything below is kept because it is what the
> investigation learned, not because it is the plan: the payload rode in a cracked build, and the
> plan is now Windows-first with UI Automation, which needs no injection at all. The one thing this
> folder still ships is `atspi_probe.py` and the API map.

# a control surface for Football Manager 27

FM27 is a Unity 6 game compiled with IL2CPP: the managed code lives in `GameAssembly.dll` as
native x86-64, but the class, method and field names stay in `fm_Data/il2cpp_data/Metadata/global-metadata.dat`
and the runtime keeps the full type graph in memory. That makes the game *addressable by name* at
runtime — no fixed offsets, no version-specific signatures.

This directory is the first spike towards an MCP server that can read the game state and act on it
(change tactics, pick a lineup, make offers). It proves the injection slot and the introspection, and
writes the whole managed API to disk so the tool surface can be designed from evidence.

## Why not `winmm.dll`

The game directory holds a 14 KB forwarder-only `winmm.dll` and the launcher runs with
`WINEDLLOVERRIDES='winmm=n,b'`, which makes it look like a free injection slot. It is not: that file
is the crack's loader. Its import table pulls `artifact.dll` by ordinal 1, and loading the file *is*
the DRM bypass:

```
Import Directory -> DLL Name: artifact.dll   Ordinal 1
```

Replacing it with an equivalent forwarder-only proxy (same 195 exports, verified) removes the bypass:
the game falls back to its licence check, fails to reach the server and stops at
"The server is not reachable" during loading. This was measured both with the full payload and with a
stub that has no code at all, so the file, not the payload, is what matters.

`image.py install` therefore refuses to touch `winmm.dll` unless you pass `--force-winmm`.

### The vector that works: `version.dll`

`UnityPlayer.dll` imports `VERSION.dll` and Wine only resolves it to the builtin when the load order
says so, so a `version.dll` proxy in the game directory is picked up after adding `version=n,b` to the
launcher's `WINEDLLOVERRIDES` (one line; `winmm=n,b;version=n,b`). `version.def` forwards its sixteen
exports to `C:\Windows\System32\version.<name>`, the same absolute-path trick the shipped `winmm.dll`
uses. The anti-tamper accepts the extra file: the game loads to its normal 16 KB player log while the
payload enumerates 143 assemblies, 20 004 classes and 142 649 methods.

`AppInit_DLLs` in the prefix registry does **not** work: Proton 9 accepted the two values and loaded
nothing, so the DLL never ran.

That build is `version.dll` in this directory; `build.sh` produces `winmm.dll` (same payload, kept for
the notes above).

`winmm.def` reproduces all 195 forwarders of the shipped file, pointing at
`C:\Windows\System32\winmm.<name>`. `build.sh` can regenerate it from a reference DLL after a game
update:

```sh
./build.sh                                  # committed .def
./build.sh /path/to/shipped/winmm.dll       # regenerate, then build
```

## What the payload does

One worker thread, created from `DllMain`, waits for `GameAssembly.dll`, resolves 14 `il2cpp_*`
exports by name (`il2cpp_domain_get`, `il2cpp_thread_attach`, `il2cpp_domain_get_assemblies`,
`il2cpp_class_get_methods`, …), attaches to the domain and writes to `C:\fmagent\`:

| File | Contents |
|---|---|
| `api-classes.tsv` | one line per class: image, namespace, name, method count, field count |
| `api-methods.tsv` | one line per method: image, class, name, parameter count, **code pointer** |
| `api-fields.tsv` | every field: image, class, name, flags, **IL offset** |
| `api-statics.tsv` | non-null static reference fields on module-ish classes, with the concrete class |
| `api-probes.txt` | the actions named in `probe_methods[]`, resolved to class + pointer |
| `status.txt` | progress: assemblies, per-image class counts, timings, failures |
| `heartbeat.txt` | written once the dump completed |

A second loop polls `C:\fmagent\cmd.txt` and answers in `resp.txt` (`ping`, `resolve <text>`). It is
inert until the host shares a directory with the guest, and is there so the live channel does not
need a new mechanism later.

First run, on 27.0.0:

```
pid 256, GameAssembly.dll at 0x6ffff7640000
143 assemblies, 20 004 classes, 142 649 methods, 91 115 fields
dump took 617 ms
```

Probes that resolve today: `FM.UI.ContinueManagerModule.ContinueGame`,
`FM.UI.TacticInstructions.FMTacticInstructionsWidget.SetTacticInstructions`,
`FM.Match.Match.SetTacticsMode`.

The runtime also exports everything needed to *call* code later: `il2cpp_runtime_invoke`,
`il2cpp_runtime_invoke_convert_args`, `il2cpp_type_get_object` (to build a `System.Type` for
`UnityEngine.Object.FindObjectOfType`), `il2cpp_object_new`, `il2cpp_string_new`,
`il2cpp_field_set_value_object`.

## Install, run, read back

```sh
./build.sh
./image.py modules              # only needed after a kernel update, see below
./image.py install --force-winmm   # KNOWN BAD: breaks the crack, see above
# boot the guest and start the game as usual
./image.py read
```

Until the payload rides in `version.dll` or `AppInit_DLLs`, the DLL can be dropped into the guest by
hand (`game-vm.py put winmm.dll /root/prefix/drive_c/FM27/winmm.dll`) for a single experiment, and the
original must be put back afterwards:

```sh
game-vm.py put ~/Games/FM27-test/lab/backups/winmm.original.prefix.dll \
    /root/prefix/drive_c/FM27/winmm.dll
```

`image.py` refuses to touch the image while a qemu process or a pid file says the guest is up, mounts
it through a loop device with `sudo` and verifies the copy by hash. `./image.py restore
~/Games/FM27-test/lab/backups/winmm.original.prefix.dll` puts the shipped proxy back.

## Two traps that cost a run each

**The payload's `C:\` is not the prefix you chdir into.** `launch-game-1080p.sh` does
`cd /root/prefix/drive_c/FM27` and then exports `WINEPREFIX=/root/ge-check`, so `C:\fmagent` lands in
`/root/ge-check/drive_c/fmagent`. `image.py read` looks in every `*/drive_c/fmagent`.

**Never mount the image while the guest runs.** QEMU holds it read-write and its block cache
overwrites anything a second writer puts on disk; an offline `mount -o loop` that skipped the "is the
 VM up?" check produced `bad block bitmap checksum` at the next boot and silently lost the copy.
`image.py` refuses in that case for this reason.

**Do not write the raw image with `debugfs`.** `rm` + `write` in one `-f` script allocated the 65
blocks of the DLL without updating group 0's bitmap counters; the guest then reported
`ext4_validate_block_bitmap: bad block bitmap checksum` at boot and `e2fsck -fn` asked to repair
65 blocks. The files were intact, `e2fsck -fy` reconciled the counters, but a loop mount does the
same job with no risk.

## The lab state this found

* A host kernel update from `7.2.15-1-omarchy` to `7.2.15-4-omarchy` invalidated four modules at
  once: the guest's `virtio_gpu.ko` (no `/dev/dri`, Xorg never starts), `virtio_dma_buf.ko`, and
  `virtio_input.ko` (the game renders but **nothing can be clicked**: X only sees its XTEST devices),
  plus `tools/cpuid-fault-emulation-lab-v2/cpuid_fault_emulation.ko`, which makes `launch-from-menu.py`
  refuse a cold start with "The host kernel changed". `./image.py modules` now installs all three
  guest modules from `/usr/lib/modules/$(uname -r)`; the host module is rebuilt with
  `make -C tools/cpuid-fault-emulation-lab-v2`. Originals are kept as `backups/*.old`.
* `game-vm.py start` holds the qemu chardev connection for the whole boot and qemu does not accept a
  second client, so no `game-vm.py send` can attach afterwards. Drive boot and commands from one
  connection, or start qemu with `wait=off` and reconnect.

## Clicking without fighting the person at the keyboard

A click through Hyprland's dispatchers moves the *shared* cursor and then presses the button, so a
hand on the mouse lands the press wherever the human moved the pointer. That is why clicks on small
widgets "did not register" while `wtype` keys always worked: the keyboard goes through
`zwp_virtual_keyboard_v1`, a separate device.

`vptr.c` does the same for the pointer: it binds `zwlr_virtual_pointer_manager_v1` and sends
`motion_absolute` plus a button press as a virtual device, so the physical cursor never moves and
the two cannot race. Build it once:

```sh
wayland-scanner client-header wlr-virtual-pointer-unstable-v1.xml vptr-protocol.h
wayland-scanner private-code  wlr-virtual-pointer-unstable-v1.xml vptr-protocol.c
cc -O2 -o vptr vptr.c vptr-protocol.c $(pkg-config --cflags --libs wayland-client)
```

`linux_ui.py click` uses `vptr` when it is next to the script and falls back to the dispatchers
otherwise. Verified against the running game: clicking a message row opens it and the unread count
drops from 11 to 10 while the human keeps using the mouse.

## Reading the UI without OCR

Two deterministic channels exist; neither needs pixels.

**Windows UI Automation is compiled in.** `UnityPlayer.dll` imports the whole accessibility
provider surface:

```
UiaReturnRawElementProvider      UiaClientsAreListening
UiaRaiseStructureChangedEvent    UiaRaiseAutomationEvent
UiaRaiseAutomationPropertyChangedEvent   UiaRaiseNotificationEvent
UiaHostProviderFromHwnd          UiaDisconnectAllProviders
```

and the player includes `com.unity.modules.accessibility`, with
`UnityEngine.AccessibilityModule.dll` loaded at runtime (22 classes: `AccessibilityManager`,
`AccessibilityRole`, `AccessibilityState`, `AccessibilityNodeData`). The game only builds the tree
when a client is listening (`UiaClientsAreListening`), which is the normal UIA handshake. So on
Windows every visible control is reachable by name, role and pattern — the same tree a screen
reader reads.

**The layouts are a finite set of bundles.** The Addressables catalog lists six visual-tree
bundles (`init`, `intro`, `global`, `gameworld`, `fantasydraft`, `match`), so the element inventory
is fixed per build and can be enumerated offline. Decompressing those bundles needs a UnityFS
reader; a first attempt at the block format (`unityfs.py`) did not decode the blocks-info table, so
the element names are not extracted yet.

OCR (`inbox_ocr.py`) read ten messages with sender, tag, title and time, and the body of the
selected one, but it mispaired a row and lost a digit inside a timestamp. It is kept as a
cross-check, not as the sensor.

## Bisect: what kills the session load

Three builds were loaded into the same guest, each time loading a save:

| Build | Startup behaviour | Save load |
|---|---|---|
| stub (`-DFMAGENT_STUB`) | forwarders only, no code | loads |
| `-DFMAGENT_THREAD_ONLY` | one thread, writes a marker, sleeps 8 s | loads |
| full payload | thread + `il2cpp_thread_attach` + walk of every image/class/method/field | **crash** |

The crash lands inside Wine's `winmm` with `getaddrinfo() thread failed to start` in the game log
and Unity's "Check graphics drivers" dialog on top, i.e. thread creation in the process starts
failing after the walk. A bare thread does not cause it, so it is the IL2CPP work from a foreign
thread, not our code being present.

Two consequences:

* The API map is a property of the build, not of a session. It was captured once with the full
  payload (see `API-MAP.md`); the in-game payload must never re-enumerate.
* Anything that calls into the runtime (instance lookup, dispatch) has to run on the game's main
  thread. That is the frame hook below, still missing.

## What is still missing

Dispatching actions. The first dump shows the shape of the API:

* `EventFmx*` are **event ids** (strings, used by the UI and by `DoNotShowAgainDialogs`), not methods.
* Actions are ordinary methods on modules: `FM.UI.ContinueManagerModule.ContinueGame`,
  `FM.UI.TacticInstructions.FMTacticInstructionsWidget.SetTacticInstructions`,
  `FM.Match.Match.SetTacticsMode`.
* State is exposed through `*Reference` bindables (`PlayerTransferOfferReference`,
  `ContractOfferScreenValidationReference`, `NegotiationLockReference`, …) over `SI.Bindable` and
  `SI.Core.EventDispatcher`.

The next step is to find the owning instance of those modules (a singleton or a scene object reachable
from a static field) and invoke `ContinueGame` from the payload, then wrap the calls in an MCP server.
