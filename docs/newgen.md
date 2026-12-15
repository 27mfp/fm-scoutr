# NewGen tools: CLI and MCP

Apply the evidence and store patches first. Read
[newgen-store.md](newgen-store.md) for the exact trusted roster JSON and
the isolated pack rules. Keep the roster out of the repo. Use an existing
catalog produced by `fm import`, not a save as the database.

```bash
export FM_SCOUTR_NEWGEN_CATALOG="$HOME/scoutr-test/catalog.sqlite3"
export FM_SCOUTR_NEWGEN_PACK="$HOME/scoutr-test/graphics/Scoutr NewGens"
export FM_SCOUTR_NEWGEN_ROSTER="$HOME/scoutr-test/confirmed.json"
id=1 # match the catalog snapshot and trusted roster
fm newgen_scan --arg snapshot="$id"
fm newgen_facepack_import --arg snapshot="$id"
fm newgen_facepack_import --arg snapshot="$id" --apply
fm newgen_facepack_status --arg snapshot="$id"
fm newgen_list --arg snapshot="$id" --arg limit=50 --arg offset=0
# Optional fixed choice for a synthetic, verified person:
fm newgen_assign --arg snapshot="$id" --arg unique_id=20 --arg face=a002.png --apply
# Optional SQLite-only staging. No XML yet:
fm newgen_assign_all --arg snapshot="$id" --apply
fm newgen_preview --arg snapshot="$id"
# Publish only after checking the preview and intended profile:
fm newgen_sync --arg snapshot="$id" --apply
# Preview recovery after a later sync that changed the XML:
fm newgen_restore --arg snapshot="$id"
```

All nine CLI forms are aliases for `fm tool save_newgen_<operation>`.
For example, `fm tool save_newgen_assign --schema` shows the exact MCP schema.
The MCP server must inherit the same trusted environment. Neither the pack
root nor a list of player IDs can be provided by a client. Only the relative
key of a previously indexed PNG is accepted for a manual choice. No scope
flag enables edits to any .fm file. Existing guard semantics apply: writes
default to previews, require `apply:true` in MCP and `--apply` in the CLI.
On a terminal the CLI shows the preview and asks for confirmation first.
Do not pass --yes until you have reviewed the plan.

To replace a manual assignment explicitly add `--arg replace=true` to
newgen_assign. To activate another career in the same folder add
`--arg activate=true` to newgen_sync. Never enable both careers' XMLs at
once. To apply a validated restore add `--apply` to newgen_restore; this
restores the XML only, not the staged database assignment. The next sync
will publish those assignments again. If exhausted, add eligible pictures
and re-import the folder before syncing.

The current phase stops short of automatic classification, live profile
collection and dedicated desktop UI. No running game is needed for these
commands, and no secret or save is sent to any external service.
