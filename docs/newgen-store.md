# NewGen packs in the SQLite catalog (part of #313)

Apply after the evidence resolver. The additional library edges (png,
roxmltree, tempfile) all use versions already in the workspace lockfile.
Use `cargo test --locked -p fm-store newgen`.

The store automates **assignment**; the roster it consumes can be attested by hand
or built from the flags the game binds (`write_roster`, below). The caller
provides a trusted, complete, positively verified roster for one snapshot.
A blank roster classifies nobody. It is unsafe to build one by filtering
large IDs, missing pictures or clubs' sex. Read [the evidence notes](newgen-evidence.md).
The host, not the model or a user-supplied tool argument, selects the
catalog, dedicated isolated pack and roster paths.

## Trusted manifest

Example with fictitious observations (replace every value with verified facts):

```json
{
  "profile":"career-1",
  "career":"Synthetic",
  "snapshot":1,
  "build":"27.2.1+2536568",
  "pack_sex":"male",
  "players":[
    {"unique_id":20,"name":"Test","birth_date":"2010-01-03","is_newgen":true,"is_person_female":false},
    {"unique_id":21,"name":"Two","birth_date":"2010-01-03","is_newgen":true,"is_person_female":true}
  ]
}
```

* `career` is exactly the snapshot's save_name. Give each independent
  playthrough a distinct stable profile, even if the name is the same.
* `snapshot` and `build` must match that catalog import. Use genuine known
  positive people only. The optional portrait_address must exactly equal
  newgen_ followed by that person's UID, if given. Missing sex, ambiguity,
  conflicting catalog name, birthday or ID fail the entire operation.
  Re-confirm the roster on every subsequent snapshot. These observations
  are operator attestations, not a proof emitted by the binary reader.
* Index copies of permitted PNGs in a dedicated absolute path, **not**
  graphics itself or any licensed/DF11 folder. Use a flat `a001.png`,
  `a002.png` … pool (pack_sex male/female), or `male/` and `female/` trees,
  which override the default. Do not mix other portraits in this folder.
  Use lowercase .png, non-hidden paths, no XML special characters, no
  symlinks, no nested config.xml. Up to 16 MiB and 2048 × 2048 per PNG;
  animated files and duplicate RGBA pixel identities are refused.
* For **one-time** manual migration, put a **copy** of the legacy XML
  into this new folder as `manual-config.xml.txt`, not config.xml, and
  add `"seed_manual_config":true` to the manifest for the first import
  only. Every record must be from the same verified cohort and point to
  one distinct indexed PNG in the correct pool. Only r- targets are allowed.
  Remove the seed flag after import. A legacy XML is not origin evidence.
  Never activate a second map for the same people while an old pack is
  still active in the game. Do not remove the original before testing.

## Building the roster from the game's flags

`fm_store::newgen::write_roster` (tool `save_newgen_roster`) is the second entry point: it takes
the rows `game_newgen_flags` read from the live game (`unique_id`, `is_newgen`,
`is_person_female`), keeps only people the game flagged as regenerated, and takes each one's
name and birth date from the catalog's archived projection (cross-checked against the row).
The host's roster path is written atomically and only with `apply`; a different existing roster
needs `replace`, and the roster path may not be the catalog itself. Refusals: a duplicate
person UID (including a conflicting pair of rows), a regenerated person without the female
flag, a zero UID, no classified rows, no positive person, a flagged id absent from both the
players and the staff tables, and a roster path that is the catalog. A flagged person the
catalog holds as staff is reported in `skipped_staff` and left out, because the roster is a
player roster. The join key is the `UniqueId` the binding reports, which matched the catalog's
`unique_id` in every checked person (21 Benfica squad players and the 16 women's youth-intake
candidates); the probe `newgen_evidence` still reports `eligible_for_manifest: false` because
it is a diagnostic and never certifies a manifest.

## Behavior

`fm_store::newgen::run` is the public entry point for the pack actions. All reads and previews
use the read-only catalog. Only explicit apply creates additive SQLite
tables. The catalog keeps a per-pack, per-profile, per-career index;
an ID reused by a different name, date of birth or sex cannot inherit
the old override. Historical assignments remain reserved. If the game
recycles both the identifier and all those fields, an independent roster
review is still needed. Only verified people currently in the manifest
are published. Sync with a subset removes absent XML entries; use a
complete roster. No gameplay file is written.

Assignment is incremental and deterministic. Manual replacement requires
explicit consent. A shortage is reported (unassigned/exhausted); no face is
borrowed from another sex or an assigned player. Status is catalog data;
preview revalidates the files before publishing. Re-import after adding
images. A missing or altered assigned PNG blocks sync. No global
auto-publication on save import: every switch is a deliberate operation.

Only the selected folder's config.xml is published. Unmanaged files and
external edits are refused. SQLite serializes cooperative writers for
the same catalog. Publication uses a same-directory temporary file, fsync,
a previous-content SHA-256 backup (`scoutr-<digest>.bak`) and atomic rename.
A different career requires explicit activation. Restore checks the backup
hash, matching person fingerprints, and PNG content, and republishes only
that same career's previous **XML**. Staged SQLite overrides are unchanged:
preview before re-syncing. No previous file means nothing to restore.
On an interruption between filesystem rename and SQLite commit the next
sync refuses an unmatched hash. Keep the pack and catalog together, stop
other tools writing in that directory, and recover from copies rather than
overriding mismatches. Built for a trusted local folder, not a hostile
filesystem. Use one catalog for all profiles sharing a single pack.

## Live checks still needed

Use an isolated session and disposable graphics folder, with a pair of known
NewGens of both sexes, two real-player controls and a second career reusing one
person UID. Reload graphics and compare what FM draws before, after, and after
restore. The tests exercise SQLite and actual PNGs/XML. No redistribution of any
third-party graphics is implied. The check below covers the male pool with one
real-player control; the both-sexes pair, a second real-player control, the
second-career UID reuse and an in-session graphics reload remain outstanding.

### Real pack and in-game restore (2026-12-25)

A real subset of 5,000 `NG_Regens` PNGs (downloaded temporarily outside the
repository and deleted afterwards) imported cleanly into a flat `male` pool,
assigned the two holdout NewGens and published `config.xml`. A manual replacement
and a second sync published a changed `config.xml` (`267290b5…`) and created the
previous-XML backup (`ea657348…`), and `newgen_restore --apply` restored it. Two
isolated 1920×1080 English sessions on disposable copies of
`scoutr-tmp-benfica.fm` showed the restored portrait rendering in game (Rhys
Davies differed between the two XMLs; Felix Mattmüller and the real-player control
Mason Mount differed by 0 pixels). `NG_Regens`' own ethnicity-folder layout and its
Manager app were not used. No save was modified.

### Offline end-to-end check (2026-12-25)

Using the untouched `scoutr-tmp-benfica.fm` snapshot (save_name `Miguel Paulo -
Benfica (v02)`, build `27.1.1+2511875`, 46,966 players) in a temporary catalog,
a synthetic male pack and a roster with the two `Regenerated = true` holdout
NewGens (Rhys Davies `2002082000`, Felix Mattmüller `2002081289`):
`newgen_scan` verified 2/46,966 players (`unknown: 46,964`), facepack import
indexed 2 PNGs, `newgen_assign_all` assigned both, and `newgen_sync --apply`
wrote `config.xml` with `r-2002081289/portrait` and `r-2002082000/portrait`
(hash `1f1a1373…`). A third PNG (`a003.png`) was added and re-imported
(indexing 3 PNGs), assigned to Rhys Davies with `replace:true`; a second sync
created the previous-XML backup (`1f1a1373…`). `newgen_restore` preview and
`--apply` restored that previous XML (hash `1f1a1373…`, backup `b55ca902…`).
No save file was modified. The in-game view check with the same pack and a
real-player control is recorded in [newgen-evidence.md](newgen-evidence.md).

## Find a local facepack first

In the desktop NewGens tab, choose **Find local NewGen pack**. It searches
the same directories as the app's local FM graphics (including configured
roots and standard Proton/native locations), and offers to review one
unambiguous candidate. It does not import, assign or write a config until
you confirm the corresponding action. A verified roster/pack sex is still
required for import. Multiple matches, incomplete scans and unsupported
layouts require using the explicit trusted folder picker.

Discovery is intentionally narrow: a NewGen/NewGAN/regens-labeled folder
under a graphics root within six directory levels, a flat pool of lowercase
aNNN.png portraits and a missing or empty FM config.xml. On Unix (including
Linux/Proton), only three optional, regular, single-link files are also
allowed: `NEWGEN FACEPACK INSTRUCTIONS.txt`, `COMO-ATIVAR.txt` and
`config.xml.disabled`. Names must match exactly. Discovery checks their
metadata only; it never opens them. Other platforms retain the stricter
layout because a link count cannot be verified without opening a file.
Discovery rejects DF11, known real-player/photo folders, mixed files,
foreign mappings, and symlinks in the scanned path. A candidate is not
proof that the images are synthetic or freely licensed; review its source
and pool yourself. Import validates complete PNGs and duplicate pictures
and rechecks the discovered folder on apply. Different naming/nested pools
need the explicit trusted folder workflow.

A first confirmed sync can adopt the empty template in an eligible flat
folder. It preserves those exact bytes as the first backup, and restore
can return to that empty template. A nonempty user or third-party mapping
is never taken over. The operation edits only the confirmed NewGen
directory and SQLite catalog, not .fm saves or other packs.

A newly discovered, indexed pack is checked again on preview and sync
before the first publication even if there is no config.xml to adopt.
Older catalogs have no discovery marker: re-import through discovery to
opt into that check. Explicitly chosen packs still allow nested pools.
On Unix, the three optional sidecars must remain regular, single-link
files on import, preview, sync and restore, even after Scoutr manages the
XML. This keeps a linked sidecar from being read through a PNG, active
config or backup name. Stop concurrent changes to the folder first.
