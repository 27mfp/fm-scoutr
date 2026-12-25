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

The trusted roster can be built from the flags the game binds instead of being attested by
hand. In the live game, `game_newgen_flags {"screen": "current"}` on a screen that lists people
(the youth candidates page returns the intake's NewGen ids) gives `{unique_id, is_newgen,
is_person_female}` rows; then:

```bash
fm newgen_roster --arg snapshot="$id" --arg profile=career-1 --arg pack_sex=female \
  --arg 'flags=[{"unique_id":2002088171,"is_newgen":true,"is_person_female":true}]'
# review the preview (newgen, female_newgen, skipped_staff, requires_replace), then:
fm newgen_roster --arg snapshot="$id" --arg profile=career-1 --arg pack_sex=female \
  --arg 'flags=[{"unique_id":2002088171,"is_newgen":true,"is_person_female":true}]' \
  --arg replace=true --apply
fm newgen_scan --arg snapshot="$id"
```

Only people the game flagged as regenerated enter the roster; a flagged person the catalog
holds as staff is reported and left out, and a flagged id the catalog does not hold is refused.

All ten CLI forms are aliases for `fm tool save_newgen_<operation>`.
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

The desktop NewGens tab and these tools share the same catalog guards.
The trusted roster can be assembled automatically from `game_newgen_flags` rows through
`save_newgen_roster`; the manually attested JSON stays the fallback when the flags cannot
be read. A truncated flag read (`truncated: true`) is refused unless `allow_truncated:
true` is passed, because a capped read can miss people. No running game is needed, and no secret or save is sent to any
external service.

## Optional discovery preview on CLI and MCP

With FM_SCOUTR_NEWGEN_PACK unset, an explicit FM_SCOUTR_GRAPHICS (or its
legacy equivalent) lets **save_newgen_facepack_import** / **fm
newgen_facepack_import** preview a single eligible pack under those
host-configured roots, using the existing catalog and verified manifest.
The response reports pack_discovered without exposing filesystem paths.
No tool argument can supply scan roots. Discovery does not apply an
import: to write, set FM_SCOUTR_NEWGEN_PACK to the intended folder and
review the normal guarded apply. Synchronization still has its own
preview/confirmation. See [the local discovery rules](newgen-store.md#find-a-local-facepack-first).
