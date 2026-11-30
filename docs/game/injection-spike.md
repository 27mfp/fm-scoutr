# The injection spike (retired)

The record of the original injection spike. Its files were deleted when the repository was
reorganised; they are in git history under `tools/fmagent/archive/` (and `tools/fmagent/build.sh`
for the `winmm.dll` proxy) before that commit. ADR 0008 is the decision this spike led to.

`agent.c` was the C payload loaded through the `version.dll` proxy: it resolved the IL2CPP exports,
dumped the managed API to TSV files, and answered `ping`, `dump_ui`, `list_objects` and `call` over
loopback from a window-message hook; it is retired because reaching IL2CPP from a thread the
runtime does not own hangs or breaks save loads, and a BepInEx 6 C# plugin now hosts the bridge
inside the game's own managed runtime. `winmm.c` and `winmm.def` were the proxy that put a payload
in the `winmm.dll` slot; they are retired because the shipped `winmm.dll` is the crack's loader,
and replacing it removes the bypass, so injection moved to (`version.def`, the forwarder list for
the `version.dll` slot) and then to BepInEx, which needs neither. `image.py` managed the QEMU lab's
disk image — installing the DLL, repairing guest kernel modules and reading the payload's output
back — and is retired with the lab itself; the save reader and the game's own files replace that
channel. `inbox_ocr.py` read the inbox from screenshots and was already unreliable (it mispaired a
row and lost a timestamp digit); it is replaced by the bridge, with the save reader as the offline
source. `unityfs.py` was a first attempt at decoding UnityFS layout bundles, never finished (it did
not decode the blocks-info table), and is replaced by runtime inspection through BepInEx.
`atspi_probe.py` looked for an AT-SPI accessibility tree, which a Wine game does not expose; the
Linux desktop driver (`linux_ui.py`) remains only as the screenshot-and-click fallback.
