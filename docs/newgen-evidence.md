# NewGen portraits: evidence contract (#313)

## What is measured

Running Catalog::ingest against one private save on FM 27.2.1+2536568,
using reader PR #312, produced 36,365 player rows and 36,365 distinct
non-null person UIDs. No player row's own uid equalled its unique_id;
30,923 row UIDs would collide with another person's unique_id. All four
spot checks against published FM person identifiers matched unique_id and
not uid. This agrees with fm-store/schema.rs and the desktop portrait reader.

20,640 person UIDs exceeded 2,000,000,000, including 94 players aged over 30.
31,964 players joined to a men's club, 4,401 had no club sex, and no women's
club player was available in this snapshot. Neither age nor club membership
proves origin or a person's sex. Searching the 77 named sections (184,303,009
decompressed bytes) for literal ASCII tokens found no IsNewgen, IsNewGen,
IsPersonFemale or newgen_ followed by digits. This **does not** exclude a
binary flag. No binary offset is certified by this single fixture.

## Strict input instead of guessing

The current player decoder and FmAgent have no positively calibrated
generated-person flag. The resolver accepts an operator-verified game
observation for exactly one person UID, name, date of birth and sex. It is
not itself a detector. Explicit false, unknown, missing sex, absent birthdays
and contradictory portrait addresses are rejected. No numeric-only graphics
target is ever necessary for an attested NewGen: the target convention is
graphics/pictures/person/r-<person UID>/portrait. Never infer eligibility
from an existing config.xml, a DF11 gap, a face filename or an ID range.

Use a separate profile key for independent playthroughs even if career names
match. Re-check the person's name and birth date on each snapshot; the
[NG_Regens guide](https://ngregens.org/fm26savereader_guide#why-some-faces-look-wrong)
reports person ID reuse. It is a risk, not an observed recycle in this fixture.

## Calibration gate before promoting a native flag

In a disposable FM27 27.2.1 session, collect a game-filtered Is Newgen list
and paired negative controls (licensed photo and missing photo, both sexes,
free agents included). Record the same person's graphic UID, birth date,
display name and observed sex. Inspect the bound PersonReference and
PersonImage in the isolated diagnostic bridge. IsPersonFemale and the
newgen_<id> portrait address are **candidate** runtime observations, not a
guaranteed FM27 API; see [Profiles](https://github.com/robdmac/RegenerateFM/blob/013ce2e3a3d1fcee126032eaeef6f58367344613/src/RegenerateFM.FM26/Profiles.cs)
and [Generation](https://github.com/robdmac/RegenerateFM/blob/013ce2e3a3d1fcee126032eaeef6f58367344613/src/RegenerateFM.FM26/Generation.cs).
A 3D texture alone must not qualify a person. Match the exact cohorts to
person objects in two successive snapshots, then repeat against untouched
holdout saves including women's football and earlier builds. Confirm one
r- mapping in game after reload, and confirm the two real-player controls
are unchanged. Every item of that gate has since been collected live (the six-cohort table, the
holdouts in 27.1.1 and 27.0.0, the women's careers, the in-game `r-` reload and the
automatic classification path below), so the resolver's strict input is no longer the
only source: `game_newgen_flags` reads the bound flags and `save_newgen_roster` builds
the roster from them. No save writer, build allowlist or compatibility rule changes.

## Live read-only diagnostic: one visible profile

Neither Scoutr's lineup `Index`/`PlayerIndex`, the local index in an
SIText link, nor the text returned by `PersonReference.GetPersistentIdentity()`
has been calibrated as the public numeric graphics ID. The last is an opaque
**in-session identity**. RegenerateFM's
[profile implementation](https://github.com/robdmac/RegenerateFM/blob/013ce2e3a3d1fcee126032eaeef6f58367344613/src/RegenerateFM.FM26/Profiles.cs)
points to `ReportHeader.objectID` aliasing `Person.UniqueId` and to
`Person.IsPersonFemale`; it also has an FM27 header-mapping path. That is a
candidate lead, not Scoutr live evidence. Its
[image code](https://github.com/robdmac/RegenerateFM/blob/013ce2e3a3d1fcee126032eaeef6f58367344613/src/RegenerateFM.FM26/Generation.cs)
shows an FM26 convention for generated textures and silhouettes, not an
explicit NewGen bit on FM27.

The local bridge op `newgen_evidence` does **not** create a binding, traverse
the game's people list, read a photo file, assign a portrait, or expose a
marker through MCP/Chat. It accepts a single element path (`path`) inside the
one visible, unobscured `PlayerReport` header. It first checks for a single
typed `FM.UI.PersonReference` on that header's own ancestor chain (and fails
closed if an unresolved direct or record `PersonReference` is declared).
When no direct `PersonReference` is bound on the header chain, it reads the
active report's unique `PlayerReportHeaderRemapper*.newgen-portrait-source*.
person-portrait*.personBind` record under `SI.Bindable.Bindings.RootNode`
(explicitly skipping background `PortalScreen*` subtrees, rejecting 0 or >1
matches, requiring an explicit positive `UniqueId` key, and deriving an
opaque session-salted identity `player_report_portrait:<hex>` so `UniqueId`
is not disclosed before the second call). A path-only
call returns at most that opaque identity. A second call requires an exact
`person` match and reads only fixed candidate fields in already-bound values
with that same subject (the record or root's own fields, not another row's
fields). It returns:

- `candidate_graphic_id`: a positive typed integer (or strict positive
  `SI.Core.DynamicNumber`) from a supported person-ID or header-alias key.
- `is_newgen_binding` and `is_person_female_binding`: strict Boolean boxes and
  their allowlisted binding names (`IsNewgen`, `IsNewGen`, `Regenerated`,
  `IsPersonFemale`, and their `Person.*` forms). An observed Boolean false is
  an output, not a substitute for missing or unrecognised values.
- `portrait_hint`: only the category of a matching address already in an
  identity-bound visible record (`generated_texture`, `default_silhouette`,
  or `other`); neither the address itself nor an origin judgment is output.

Each observation is `observed`, `unavailable`, `wrong_type_or_value`, or
`conflicting`. Only `observed` contains a value. The whole response can
instead refuse the target, owner, identity or scan budget. In all cases
`calibrated` and `eligible_for_manifest` are false: the probe is a diagnostic and never
certifies a manifest. The manifest is fed by `game_newgen_flags` and
`save_newgen_roster`.

### FM27 build `27314995` live observation (pre-holdout)

In isolated 1920×1080 fullscreen FM27 build `27314995` sessions (disposable
copies across English and Portuguese UI locales and two successive in-game
snapshots), opening a `PlayerReport` binds one active portrait record at
`PlayerReportHeaderRemapper*.PictureTeamRemapper*.newgen-portrait-source*.
person-portrait*.personBind` carrying `UniqueId`, `Regenerated`
(`System.Boolean`), and `IsPersonFemale` (`System.Boolean`), while background
`PortalScreen*` portrait records remain excluded.

Across six independently labeled control cohorts verified in both English and
Portuguese and repeated on a later snapshot (with sibling `OverviewTitleBar`
refused as `target_not_report_header` and two-call handshake enforced):

- Real licensed male player: `Regenerated = false`, `IsPersonFemale = false`.
- Real youth male player with `>2B` graphic ID and no licensed photo:
  `Regenerated = false`, `IsPersonFemale = false`.
- Youth-intake NewGen male player: `Regenerated = true`,
  `IsPersonFemale = false`.
- Real free-agent male player: `Regenerated = false`,
  `IsPersonFemale = false`.
- NewGen free-agent male player: `Regenerated = true`,
  `IsPersonFemale = false`.
- Female NewGen player: `Regenerated = true`, `IsPersonFemale = true`.

Holdout checks (2026-12-24/25):
- Untouched `scoutr-tmp-benfica.fm` (save_name `Miguel Paulo - Benfica (v02)`, build `27.1.1+2511875`, in-game 2029-12-02):
  `newgen_evidence` returned `Regenerated = true`, `IsPersonFemale = false` for Rhys
  Davies (`UniqueId 2002082000`) and Felix Mattmüller (`UniqueId 2002081289`), while
  Mason Mount (`28103590`), Jacob Ambæk (`2000391038`), Zé Lucas (`2000443913`),
  João Silva (`2000549940`) and Francisco Wang (`2000549946`) returned explicit
  `Regenerated = false`, `IsPersonFemale = false`. High numeric IDs alone did not
  predict the flag.
- Untouched `Miguel Paulo - Benfica (v03).fm` (build `27.0.0+2486695`, in-game
  2027-01-03): sampled real and youth players (Vangelis Pavlidis, Diogo Ferreira,
  Francisco Wang, Hugo Gomes, Daniel Banjaqui, José Neto, Gabriel Índio, Miguel
  Figueiredo, Rafael Quintas, Anísio Cabral, Isaac Ferreira) returned explicit
  `Regenerated = false`, `IsPersonFemale = false`; no `true` NewGen was observed in
  that early-save sample.

- In-game portrait view (2026-12-25): an isolated 1920×1080 English session on a
  disposable copy of `scoutr-tmp-benfica.fm` opened Rhys Davies, Felix Mattmüller
  and real-player control Mason Mount with a synthetic dedicated pack mapping
  `r-2002081289/portrait` and `r-2002082000/portrait` in `graphics/Scoutr E2E Test`,
  then repeated the same three screenshots without the pack. In the portrait/header
  crop (`683×269+8+43`) the mapped players differed by 2,764 and 3,666 pixels while
  the real-player control differed by 15 pixels (rendering noise), showing the
  mapped NewGen portraits rendered and the real-player control stayed unchanged.
  The temporary graphics folder was removed after the session; no save was modified.
- Real women's-football holdout (2026-12-25): a women's career created in an isolated
  1920×1080 fullscreen English session on FM27 build `27314995` (Advanced Setup, Small
  database, eight leagues from eight nations: seven European men's leagues plus the
  U.S.A. NWSL; game mode Original; club Boston Legacy, NWSL, in-game 2026-07-06) was
  saved as `scoutr-womens.fm` and reopened untouched as a disposable copy. Five of the
  twelve Boston Legacy players were probed (no NewGen woman was present on day one);
  each returned explicit `Regenerated = false`, `IsPersonFemale = true`:
  Casey Murphy (`UniqueId 2000204388`), Hannah Stambaugh (`2000230521`), Lilly Reale
  (`2000436128`), Jorelyn Carabalí (`2000296526`) and Kaká (`2000359740`), with
  `calibrated = false` and `eligible_for_manifest = false`. With the earlier
  six-cohort observation table (which includes a female NewGen `true/true`) and the
  holdout saves above (real men `false/false`, NewGen men `true/false`), all four flag
  combinations are now covered by live observations: real men `false/false`, real women
  `false/true`, NewGen men `true/false` and NewGen women `true/true`.

- Female NewGens inside a women's-career save (2026-12-25): a women's career in the
  English league (Advanced Setup, Small database, nine nations and fourteen leagues
  with the English `Barclays Women's Super League 2 and above` and the U.S.A. NWSL
  active; club Everton, BWSL, FM27 game build `27314995`) was saved as
  `scoutr-womens-eng.fm`, holidayed to the youth intake day and read there (in-game
  2027-05-02, `game_youth_candidates_read` `stage: "candidates"`, `verdict: "16
  Players"`). All sixteen candidates returned `Regenerated = true`, `IsPersonFemale =
  true` (`candidate_graphic_id` 2002088171–2002088186; for example Maya Forkings
  `2002088171`, Ellie Creaney `2002088172`, Ashley Tormo `2002088173`, Michelle Van
  Dort `2002088174`, Ishani Aakib `2002088175`, Nora Assefuah `2002088176`), with
  `calibrated = false` and `eligible_for_manifest = false`. The earlier U.S.A. NWSL
  career showed no intake by the same in-game date (`game_youth_candidates_read`
  stayed at `stage: "unknown"` with `verdict: "0 Players"` and listed only a poor
  `Under 18s` youth team), so a women's league whose academy runs an intake is needed
  for this check.

- Larger real facepack and in-game restore (2026-12-25): the `NG_Regens` main pack
  (7.4 GB archive, 284,677 PNGs in ethnicity folders) was downloaded to a temporary
  folder outside the repository, a real subset of 5,000 PNGs was copied into a flat
  pool, and everything was deleted after the run. `newgen_facepack_import` indexed all
  5,000 (no duplicate or invalid PNG), `newgen_assign_all` assigned the two holdout
  NewGens, and `newgen_sync --apply` published `config.xml` (`ea657348…`) mapping
  `r-2002081289` to `PP12CentralEurope0001` and `r-2002082000` to
  `PP12CentralEurope0002`. A manual replacement put Rhys Davies on
  `PP12CentralEurope0003`, a second sync published a changed `config.xml`
  (`267290b5…`, kept as the backup), and `newgen_restore --apply` restored `ea657348…`.
  In two isolated 1920×1080 English sessions on disposable copies of
  `scoutr-tmp-benfica.fm` (game build `27314995`, save build `27.1.1+2511875`), the
  portrait/header crop (`683×269+8+43`) differed for Rhys Davies between the two XMLs
  (by 3,507 pixels) while Felix Mattmüller (same mapping in both) and the real-player
  control Mason Mount differed by 0 pixels. No save was modified and the temporary
  graphics folder was removed.

Automatic classification (2026-12-25): the read-only bridge op `newgen_flags` and the
`game_newgen_flags` tool read `UniqueId`, `Regenerated` and `IsPersonFemale` from the
`FM.UI.PersonReference` records the open screen binds, three property channels per person
(one per property), and return `{unique_id, is_newgen, is_person_female}` rows. Live English on
FM27 build `27314995` (disposable copy of `scoutr-womens-eng-2027b.fm`): the squad
screen returned 23 classified rows (`is_newgen: false, is_person_female: true` for the
real women, one `is_newgen: true`), and the Player database screen 23 rows. Neither
`Regenerated` nor `IsPersonFemale` is an IL2CPP member; the values come from the same
property channels the game itself binds.

The roster is now built automatically (2026-12-25): `save_newgen_roster` joins the
`game_newgen_flags` rows with the catalog's names and birth dates and writes the host's
roster file. Live English on FM27 build `27314995` (catalog of `scoutr-womens-eng-2027b.fm`,
snapshot 1, 56,690 players): `game_newgen_flags` on the youth candidates page returned all
16 NewGen ids of the intake among 24 bound people (`truncated: true`), `save_newgen_roster`
wrote a roster of those 16 (`female_newgen: 16`), and `save_newgen_scan` with it reported
`verified: 16`. A flagged person the catalog holds as staff is reported in `skipped_staff`
and left out; a flagged id the catalog does not hold is refused.

`calibrated` and `eligible_for_manifest` stay false because the probe is a diagnostic that
never certifies a manifest (its own tests assert that); the manifest path is
`game_newgen_flags` → `save_newgen_roster`. The earlier worry that the graphics id could differ
from the save's `unique_id` by one was a confusion with the players table's own `uid` column:
Jacob Ambæk's row `uid` is `2000391037` while his `unique_id` is `2000391038`, which is exactly
what the binding reports. In every person checked against a catalog — 21 Benfica squad players,
16 women's youth-intake candidates, Rhys Davies, Felix Mattmüller — the binding `UniqueId`
equalled the catalog's `unique_id`; one bound person was the human manager (staff, flagged
regenerated), which `save_newgen_roster` reports in `skipped_staff`.

### Reproduce safely in FM27

1. From the tested Git checkout, run
   `dotnet run --project plugin/tests/NewGenEvidenceTests`. This is a
   synthetic binding/adapter test, not a check against FM's binaries.
2. On the machine where the game is installed, build the plugin using
   `FM_GAME_DIR=/path/to/Football-Manager-27 ./plugin/build.sh`. Load the
   resulting DLL only in a separate test installation and disposable
   career/save, in an isolated desktop session at 1920×1080 fullscreen.
   If a separate test installation is unavailable, stop before deploying.
   Do not interrupt a personal game session or replace its plugin. Record the
   save build and Steam build ID.
3. In the isolated game, select a player from an independently labeled
   control list, open their profile, and leave the profile visible without
   a modal. Use the existing read-only `game_ui_find` for `PlayerReport`,
   then for `ReportHeader` (or `OverviewTitleBar`) under the report path.
   If necessary choose its `PlayerName` or `PersonImage` and pass that exact
   path. A sibling `OverviewTitleBar` is **not** inside the report (#286),
   even when its abbreviated name looks right. If it is the only title,
   stop: record the relative paths and control types, not an identity.
   A declared null `PersonReference` on a direct binding or record also
   blocks both probe calls: let the UI settle and recheck ownership rather
   than substitute a parent identity. Verify the
   game actually displays the intended person. Set `NEWGEN_UI_PATH` to the
   reported path. Against the loopback bridge of that same isolated game:

   Substitute the actual isolated bridge port and numeric path:

   ~~~sh
   NEWGEN_UI_PATH='0/…' FM_BRIDGE_PORT=27127 python3 - <<'PY'
   import json, os, socket

   path = os.environ["NEWGEN_UI_PATH"]
   port = int(os.environ.get("FM_BRIDGE_PORT", "27127"))

   def probe(n, **fields):
       request = dict(id=n, op="newgen_evidence", path=path, **fields)
       with socket.create_connection(("127.0.0.1", port), timeout=5) as conn:
           conn.sendall((json.dumps(request) + "\n").encode())
           with conn.makefile("rb") as stream:
               return json.loads(stream.readline(8192))

   first = probe(1)
   subject = first.get("result") or {}
   if subject.get("status") != "subject_only":
       print(subject.get("status", "probe_failed"))
   else:
       second = probe(2, person=subject["person"])
       result = second.get("result") or {}
       print(result.get("status", "probe_failed"))
       if result.get("status") == "subject_bound":
           # Compare the numeric ID locally. Do not share either identifier.
           for key in ("candidate_graphic_id", "is_newgen_binding",
                       "is_person_female_binding", "portrait_hint"):
               cell = result[key]
               print(key, cell["status"], cell["source"], cell["value"])
   PY
   ~~~

4. Compare the candidate numeric ID against a public ID independently
   shown by the game (or a validated graphics mapping), not against a row
   number. Confirm the same values for known NewGens and real-player
   controls with and without a licensed photo, men and women, and free
   agents. Repeat in two snapshots and one untouched holdout. Only send
   sanitized examples: build, whether the report/header and typed link
   resolved, observation status/type/value (mask IDs consistently), and
   the independent control label. Don't send a save, full binding dump,
   player names, local paths, or screenshots with other players.

If the typed reference is missing, the follow-up needed is the **public
shape only** of the active report's own header control, its already-bound
person-reference type, and the same record's candidate keys and data types.
If no named typed NewGen Boolean can be proven, a generated texture,
silhouette, unknown ID, or empty response is not a classification. Keep
the manually attested workflow and automatic assignments gated.
