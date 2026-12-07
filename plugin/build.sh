#!/bin/sh
# Build FmAgent.dll and print where it landed.
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)

if ! command -v dotnet >/dev/null 2>&1; then
    echo "error: 'dotnet' was not found on PATH." >&2
    echo "       Install the .NET 6 SDK, e.g. https://dotnet.microsoft.com/download/dotnet/6.0" >&2
    echo "       or run: dotnet-install.sh --channel 6.0 --install-dir \"\$HOME/.dotnet\"" >&2
    exit 1
fi

if [ -n "${FM_GAME_DIR-}" ]; then
    dotnet build "$here/FmAgent.csproj" -c Release -o "$here/dist" -p:FmGameDir="$FM_GAME_DIR"
else
    dotnet build "$here/FmAgent.csproj" -c Release -o "$here/dist"
fi

dll="$here/dist/FmAgent.dll"
if [ ! -f "$dll" ]; then
    echo "error: build finished but $dll is missing" >&2
    exit 1
fi

echo
echo "built: $dll"
echo "copy it to:"
echo "  <Football Manager 27>/BepInEx/plugins/FmAgent/FmAgent.dll"
