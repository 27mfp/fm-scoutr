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
are unchanged. Until then use explicit confirmed inputs only. No live proof
is claimed, and no save writer, build allowlist or compatibility rule changes.
