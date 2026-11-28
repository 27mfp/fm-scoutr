# fmagent — a control surface for Football Manager 27

FM27 is a Unity 6 game compiled with IL2CPP: the managed code lives in `GameAssembly.dll` as
native x86-64, but the class, method and field names stay in `fm_Data/il2cpp_data/Metadata/global-metadata.dat`
and the runtime keeps the full type graph in memory. That makes the game *addressable by name* at
runtime — no fixed offsets, no version-specific signatures.

This directory is the first spike towards an MCP server that can read the game state and act on it
(change tactics, pick a lineup, make offers). It proves the injection slot and the introspection, and
writes the whole managed API to disk so the tool surface can be designed from evidence.

## Why `winmm.dll`

The launcher already runs the game with `WINEDLLOVERRIDES='winmm=n,b'` and the game directory holds
a 14 KB forwarder-only `winmm.dll`. `UnityPlayer.dll` imports `WINMM.dll` (`waveIn*`, `waveOut*`), so
that file is loaded into the game process on every start. Replacing it is enough to get code running
inside the game — no debugger, no memory patching, no anti-tamper interaction.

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
./image.py modules      # only needed after a kernel update, see below
./image.py install      # copies winmm.dll into every <prefix>/drive_c/FM27
# boot the guest and start the game as usual
./image.py read
```

`image.py` refuses to touch the image while a qemu process or a pid file says the guest is up, mounts
it through a loop device with `sudo` and verifies the copy by hash. `./image.py restore
~/Games/FM27-test/lab/backups/winmm.original.prefix.dll` puts the shipped proxy back.

## Two traps that cost a run each

**The payload's `C:\` is not the prefix you chdir into.** `launch-game-1080p.sh` does
`cd /root/prefix/drive_c/FM27` and then exports `WINEPREFIX=/root/ge-check`, so `C:\fmagent` lands in
`/root/ge-check/drive_c/fmagent`. `image.py read` looks in every `*/drive_c/fmagent`.

**Do not write the raw image with `debugfs`.** `rm` + `write` in one `-f` script allocated the 65
blocks of the DLL without updating group 0's bitmap counters; the guest then reported
`ext4_validate_block_bitmap: bad block bitmap checksum` at boot and `e2fsck -fn` asked to repair
65 blocks. The files were intact, `e2fsck -fy` reconciled the counters, but a loop mount does the
same job with no risk.

## The lab state this found

* `virtio_gpu.ko` and `virtio_dma_buf.ko` in the image were built for `7.2.15-1-omarchy` while the
  guest boots the current `7.2.15-4-omarchy` kernel, so both failed with `invalid module format`,
  `/dev/dri` never appeared and Xorg never started (`Can't open display :99`). `./image.py modules`
  installs matching builds from `/usr/lib/modules/$(uname -r)`; the originals are kept as
  `backups/*.ko.old`.
* `game-vm.py start` holds the qemu chardev connection for the whole boot and qemu does not accept a
  second client, so no `game-vm.py send` can attach afterwards. Drive boot and commands from one
  connection, or start qemu with `wait=off` and reconnect.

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
