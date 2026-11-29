#!/bin/sh
# Build the fmagent winmm.dll proxy for Football Manager 27.
#
# The proxy must export every forwarder the shipped winmm.dll exports, or
# UnityPlayer fails to load it. winmm.def was generated from the game's own
# file; pass a reference DLL to regenerate it after a game update:
#
#   ./build.sh                      # use the committed winmm.def
#   ./build.sh /path/to/winmm.dll   # regenerate winmm.def first
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
cc=${CC:-x86_64-w64-mingw32-gcc}
reference=${1-}

if [ -n "$reference" ]; then
    [ -f "$reference" ] || { echo "no such file: $reference" >&2; exit 1; }
    objdump -p "$reference" |
        sed -n 's/.*Forwarder RVA -- \(.*\)$/\1/p' |
        awk 'BEGIN { print "LIBRARY winmm"; print "EXPORTS" }
             { n = split($0, a, "."); printf "%s = \"%s\" @%d\n", a[n], $0, NR + 2 }' \
        > "$here/winmm.def"
    echo "regenerated winmm.def from $reference"
fi

"$cc" -O2 -shared -Wall -Wextra -D__USE_MINGW_ANSI_STDIO=1 \
    -o "$here/winmm.dll" "$here/winmm.c" "$here/winmm.def" -lshlwapi

expected=$(grep -c ' = "' "$here/winmm.def")
got=$(objdump -p "$here/winmm.dll" | grep -c 'Forwarder RVA')
if [ "$got" -ne "$expected" ]; then
    echo "export mismatch: def has $expected, binary has $got" >&2
    exit 1
fi

echo "built $here/winmm.dll ($got forwarders, $(stat -c%s "$here/winmm.dll") bytes)"
sha256sum "$here/winmm.dll"
