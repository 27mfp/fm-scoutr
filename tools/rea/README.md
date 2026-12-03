# REA queries over the game's IL2CPP metadata

The evidence comes from REA (`npx -y rea-agents@6.8.0`), run against the installed game:

```sh
export FM_REA_DIR=/tmp/fm-rea   # where the evidence and the index live
G="$HOME/.local/share/Steam/steamapps/common/Football Manager 27"
npx -y rea-agents@6.8.0 inspect-il2cpp-metadata "$G/fm_Data/il2cpp_data/Metadata/global-metadata.dat" \
  --binary "$G/GameAssembly.dll" --format json > "$FM_REA_DIR/il2cpp.evidence"
npx -y rea-agents@6.8.0 execute-rizin-command "$G/GameAssembly.dll" 'pD 900 @ 0x18091aa10' --format json > rz.json
```

- `query.py TYPE_REGEX [MEMBER_REGEX]` lists a type's fields and methods with signatures and RVAs;
  `--method REGEX` searches methods across types and `--str REGEX` the string literals. The first
  run builds `idx2.pickle` beside the evidence.
- `annotate.py rz.json` prints a rizin disassembly with each call target named (image base
  0x180000000).

Ghidra decompilation through REA times out on the 60 MB `GameAssembly.dll`; rizin's `pD` is the
tool that works.
