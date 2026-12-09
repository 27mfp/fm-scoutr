# The tables

`crates/fm-core` — the container layer, layout-free:

- `container.rs` — maps a save read-only, parses the 26-byte header and the trailer directory,
  validates every entry's frame bounds and declared size, and decompresses named sections,
  section heads and unnamed regions. The region reader walks Zstandard frames between directory
  entries and bounds decompression per frame and across the read.
- `info.rs` — game, build, build number, database version, in-game date and time slot, and
  every section's schema number.
- `backup.rs` — byte copies of a save, one folder per save, with the in-game date and a UTC
  stamp in the file name so a listing is a directory read; restoring verifies the copy before
  renaming it into place. Nothing here reads a save's contents beyond its header and clock.
- `rewrite.rs` — the save's write path: unedited frames are copied verbatim, a replaced section
  is recompressed, the trailer directory and the header pointer are rebuilt to match, and the
  output lands by rename. `verify` then compares the written file with its source and allows a
  difference only inside the byte ranges the caller meant to change. The directory turned out to
  list **1384 entries, not the 220 the reader models**: after the root list comes a `rgman` block
  naming 1164 more frames, 22.7 MB the reader reads as one unlisted gap. The writer parses the
  whole payload and patches three `u64`s per entry in place, so a block this reader does not model
  is neither dropped nor reinterpreted, and a no-edit rewrite reproduces the directory byte for
  byte.
- `patch.rs` — the fields a write may touch, at the offset and width the reader decodes them,
  with the value checked against the field's own range. Beyond current/potential ability and the
  attributes it writes condition, match sharpness, transfer value, height, the three reputation
  figures, both foot strengths, and fixed-width contract/loan fields (`contract.wage`,
  `contract.start`, `contract.end`, `contract.squad_status`, `loan.end` — dates as `YYYY-MM-DD`,
  squad status by label or code `0..=19`), all from offsets the decoders already walk.
  `patch/journal.rs` is the other direction: a JSONL record of what a patch wrote and the digests
  of both files, and an undo that refuses a save whose digest has moved since.
- `layouts.rs` — **generated, never hand-edited.** `tools/gen/gen_layouts.py` turns `fmsave`'s layout
  dataclasses into Rust constants for FM26 (40 constants) and FM27 (41, of which 21 alias the
  FM26 objects because FM27 re-registers them unchanged). A build `fmsave` does not release yet
  is measured from a save and registered in `tools/gen/layouts/`; the generator and the
  differential harness both read it there, so `27.1.1+2511875` decodes without a patched
  `fmsave`, and its club table is the one registration that differs from 27.0.0's.
  `python3 tools/gen/gen_layouts.py
  --verify` compiles the generated Rust and asserts all 81 constants — 1,919 fields — equal
  their Python source, down to the exact 64-bit float pattern. Byte offsets are data, not
  logic, so transcribing them by hand would be a slow way to introduce silent drift.

`crates/fm-cli` — `fm`, which needs no game install and no Python for anything but the
`game_*` and `desktop_*` tools `fm tool` runs:

```
fm info <save.fm> [--json]
fm sections <save.fm> [--json] [--all]
fm hashes <save.fm>
fm tables <save.fm>
fm table <save.fm> <name> --json [--limit N] [--names NAMES.csv]
fm players <save.fm> --json [--limit N]
fm perf <save.fm>
```

`--names` takes a two-column `database_id,name` CSV and fills competition names from it, on
`competitions` and on every stage row. No save stores a competition name — the game renders
them from its own installed database — so a name comes from such a map or is null. The map is
keyed on the **editor database** id, never on the save-local competition id, which differs
between saves. `crates/fm-core/src/names.rs` reads the file with the reference's rules: a
header row is skipped, blank lines are skipped, quoted names keep their commas, one id may
repeat under one name but not two, and every error names the file without its folder.

The `injuries` table emits two kinds of rows from the save's injury section, in order:
`kind: "history"` rows first (the chronological injury log, where `date` is when the injury
occurred and `cause`/`severity`/`club_uid` are populated) followed by `kind: "typed"` rows
(typed injuries with localized `type_name`, where `date` is the expected return date). Football
Manager retains recently recovered `typed` rows in the save for roughly a week past their return
date, so consumers counting active injuries must read the full table (without truncating before
the `typed` tail) and filter `typed` rows to `date >= in_game_date`.

The `training` and `mentoring` tables come from one walk of `training_man`. In each FM27 team
block, the four bytes between the mentoring groups and the `0x00` terminator are **the number
the team's next mentoring group will get**. It is 0 while the team has never had a group,
otherwise one past the highest number issued, and a dissolved group does not give its number
back: group 1 → 2, group 1 dissolved → still 2, groups 1 and 2 → 3, across every FM27 save
measured. The reader keeps it as `TeamTraining::next_mentoring_group_number`, raises when a
stored group's number is not below it, and leaves it out of the JSON row because the reference
export has no key for it. A group's label is stored empty; the game shows a name built from the
number (`Grupo de Tutoria 1` in Portuguese). FM26 stores no such word.

`crates/fm-store` — a SQLite catalog of imported snapshots. Each native table has its own
schema with typed query columns and indexes, plus the complete JSON payload compressed with a
Zstandard dictionary for that table and snapshot. Each import
appends a separate snapshot and commits its metadata, table rows and FTS5 index together.
SQLite WAL lets another connection read previously committed snapshots while an import runs.
Name search matches prefixes and folds accents across players, staff, clubs and stadiums.
The import reuses one read session per save for `game_db`, the club and player data, the stage
and stadium indexes, and the match calendar. Season history and statistics are encoded and
inserted in batches of up to 256 rows. The CLI reports read time (including JSON encoding)
and write time (including Zstandard compression and SQLite), one line per table on stderr.
When stderr is a terminal the lines give way to a progress bar (tables done, the table just
finished, elapsed time and an estimate) that is cleared for a one-line summary; `NO_COLOR` drops
its colour. `fm saves` shows a spinner on a terminal while it scans. Piped stderr is unchanged.

Schema version 2 adds `competitions` and `stages`, version 3 `affiliates` and
`transfer_windows`, version 4 the `competitions.name` column, and version 5 the columns the
window's club and staff views read (`clubs.short_name`; `staff.age`, `current_ability` and
`potential_ability`). Opening an older catalog
adds what its version lacks in one transaction, so a catalog written by any earlier build keeps
every snapshot it committed and gains the tables the current one reads. `fm import --names`
writes the supplied competition names into that column; without a map it stays null, as the
save's own data is.

Every row's hash is written beside it, and the columns that name a row's identity are declared
in the table's schema. A comparison groups rows by both and compares the two snapshots'
groups as multisets, so a key that repeats is compared rather than rejected, and rows that are
identical count twice. The hash is the first eight bytes of the SHA-256 of the row's JSON —
the compressed payload cannot serve, because each snapshot trains its own Zstandard dictionary
from its own rows and so compresses a byte-identical row differently. `row_hash` was added the
way a table is, without spending a catalog version: a snapshot imported before it existed has
the column empty, and a comparison reports that snapshot as not comparable rather than reading
2.4 GB of payload back to pretend otherwise.

```sh
fm import <save.fm> <catalog.sqlite> [--names NAMES.csv]
fm catalog [<catalog.sqlite>]
fm catalog-tables [<catalog.sqlite>] <save-id>
fm catalog-table [<catalog.sqlite>] <save-id> players --limit 50 --offset 0
fm search [<catalog.sqlite>] <save-id> "Benfica"
fm catalog-players [<catalog.sqlite>] <save-id> --club Benfica --position DC --min-pa 150
fm catalog-players [<catalog.sqlite>] <save-id> --position ST --max-age 21 --sort pa --limit 20 --csv
fm catalog-player [<catalog.sqlite>] <save-id> <uid>
fm catalog-player-compare [<catalog.sqlite>] <save-id> <uid> <uid> [--json]
fm catalog-player-history [<catalog.sqlite>] <save-id> <uid>
fm catalog-progression [<catalog.sqlite>] <save-id> <uid>
fm catalog-clubs [<catalog.sqlite>] <save-id> [--name TEXT] [--limit N] [--text]
fm catalog-club [<catalog.sqlite>] <save-id> <uid>
fm catalog-staff [<catalog.sqlite>] <save-id> [--name TEXT] [--limit N] [--text]
fm catalog-staff-member [<catalog.sqlite>] <save-id> <uid>
fm compare [<catalog.sqlite>] <old-id> <new-id> [--table NAME] [--limit N]
fm catalog-prune <catalog.sqlite> [--keep N] [--source SAVE] [--dry-run]
fm saves [--json] [--root DIR ...]
fm shortlist [<career> [add|remove <uid> ...]]
fm notes [<career> [player|club <uid> [--set TEXT | --clear]]]
fm saved-filters [remove <name>]
fm backup <save.fm> [--keep N]
fm backups [<save.fm>]
fm restore <backup.fm> <save.fm> [--force] [--yes]
fm patch <save.fm> --out <new.fm> --set UID.FIELD=VALUE [--set ...] [--dry-run] [--force]
         [--journal <journal.jsonl>] [--allow-borrowed-layout] [--yes]
fm undo <journal.jsonl> --out <new.fm> [--force] [--yes]
fm presets [save <name> FIELD=N ... | remove <name>]
fm bulk <save.fm> --out <new.fm> --preset NAME --uid UID [--uid ...] [--force]
        [--journal <journal.jsonl>] [--allow-borrowed-layout] [--yes]
fm tools [--domain SLUG] [--json]
fm tool <name> --schema
fm tool save_squad_list --fog off --arg limit=10
fm tool save_patch --args '{"save": "a.fm", "output": "b.fm", "journal": "b.jsonl",
        "edits": [{"uid": 7458280, "field": "condition", "value": 9000}]}' [--apply] [--yes]
fm live
fm doctor [--game-dir DIR] [--json]
fm help [<command>]
fm --version
fm completions bash|zsh|fish
```

`fm presets` lists the built-in presets and the ones saved in the window's Bulk panel, each with
the fields it writes, and `fm bulk --preset` takes either; a built-in name wins. `fm presets save`
writes a custom preset into the window's `custom-presets.json`, through the same
`fm_store::custom_presets` code, with each field as `FIELD=N`, `FIELD>=N`, `FIELD+N` or `FIELD-N`. As with the shortlist, a window that is open keeps its own copy and writes
it back on its next preset edit, so a preset saved here while it runs is lost then.

`fm` alone prints each section of the usage text with its command names, and `fm help` the whole
text. A mistyped command is answered with the nearest command or table name.
`fm help <command>` and `fm <command> --help` print that command's part of the usage text, and
`fm completions` writes a shell script to source (`source <(fm completions bash)`) that completes
the command names it lists, so a command documented there is also one the shell offers.

`fm tools` lists the MCP server's tool registry and `fm tool` runs one tool through
`fm_mcp::engine`, in process, as the window runs it: the input schema is checked, the fog of
war is enforced and a write tool previews unless `--apply` is passed, which is the only way
`apply` is set. Arguments come from `--args JSON` and `--arg KEY=VALUE`, where a value that
parses as JSON is JSON and anything else is text (`--arg 'name="12"'` keeps a number-like
string), and a parameter the schema types as text keeps the text as written. A process starts with the fog of war unset, so a save tool that reveals ability or
another club's data needs `--fog on` or `--fog off`. A result is printed as JSON on stdout; a
failure is the tool error's JSON on stderr, with exit 1. `fm live` is one `game_state` probe and
exits 1 when the bridge does not answer; `fm doctor` runs `fm-mcp doctor`'s checks.

A command that reads a catalog may leave it out: it then reads the window's,
`fm_core::paths::catalog_path` (`$XDG_DATA_HOME/fm-scoutr/catalog.sqlite3`, or
`FM_SCOUTR_CATALOG`). The catalog counts as left out only when the first argument is a snapshot id
or keyword that names no file. A snapshot id may be `latest`, the newest snapshot, or `previous`,
the one before it in the same career, and the snapshot a keyword picks is named on stderr:
`fm catalog-players latest --club Benfica`, `fm compare previous latest`. `fm import` and
`fm catalog-prune`, which write a catalog, always name it.

On a terminal, when both stdin and stderr are terminals, `fm` asks for what a catalog command
leaves out rather than refusing it (`crates/fm-cli/src/prompt.rs`). A command given no snapshot id
offers the catalog's snapshots, newest first (`6 · scoutr-dogfood-small · 2026-07-06`), and
`fm compare` asks for the older and then the newer one. `catalog-player`, `catalog-player-history`,
`catalog-progression` and `catalog-player-compare` given no uid offer the snapshot's players as
`Name · Club · age · CA`, strongest first; `catalog-club` and `catalog-staff-member` offer the
clubs and staff the same way. Typing narrows the list, ignoring case and accents and tolerating a
slip inside a word, and `catalog-player-compare` leaves the first player out of the second list.
The chosen ids fill the arguments exactly as typed ones would, so no command's parser knows. Esc
or Ctrl-C leaves with status 130. Piped, or with either stream redirected, nothing is asked: a
missing argument is the usage error it always was. Prompt colour follows `NO_COLOR` like the
rest of `fm`.

`fm patch`, `fm bulk`, `fm undo`, `fm restore` and `fm tool --apply` ask before they write, on the
same condition. `fm patch` and `fm undo` first print every edit (the field, the value before and
after, and the bytes), `fm bulk` the preset's fields and the players it covers (the per-player
values are known only once the save is read, and print as the copy is written), `fm restore` the
save it replaces, and `fm tool --apply` the tool's own preview. A write the save code would refuse (an output that
exists without `--force`, a restore onto another career or a newer save) is refused before
anything is asked. The question is `Write <path>?`,
defaulting to no; answering no exits 1 with nothing written, and Esc or Ctrl-C exits 130. `--yes`
(`-y`) skips the question. `--dry-run` never asks, and a run that is not on a terminal needs
no flag and behaves as before.

`fm compare` reads two committed snapshots of one catalog and reports, per table, how many
rows are unchanged, added and removed, and how many keys appeared, went or changed. `--table`
narrows it to one table and lists the keys themselves, named where the table names its rows;
on a changed row it also names the fields that moved, with both values
(`ability.current 111 -> 86`), and decompresses those keys' payloads and no others.
A table whose rows have no identity of their own is compared by row content alone, and says so.
It never reads a save: both sides are what the catalog already holds, so a comparison costs a
few seconds rather than two imports.

`fm catalog-players` lists the players of one snapshot as the window's Players tab reads them:
club name, natural positions, contract end, wage and transfer value (both in the raw units the
catalog stores), one JSON object per line, or with `--csv` the tab's own CSV export. It filters
with the tab's own rules, `fm_store::filters`, so the two cannot drift apart. `--name` goes
through the catalog's name search. `--club` matches part of the club name and `--position` the
start of a natural position, both ignoring case and accents, and `--min-familiarity` narrows
the position to players rated at least that well there. Every bound is inclusive. A player with
no value recorded for a bound (PA, age, wage, value, contract end) fails it. `--gender` keeps
free agents, and `--my-club` reads the human manager's club from the snapshot's
`managed-clubs` rows. `--sort` puts the largest numbers and the earliest name or contract end
first, `--reverse` flips that, and rows without the key always sort last. `--text`, here and on
`catalog-clubs` and `catalog-staff`, prints an aligned table to read rather than to parse: long
text is cut with an ellipsis, a missing value is `-`, and wages, values and their differences have
their thousands grouped (`60,784,545`). `fm saves`, `fm catalog` and `fm tools` print that table
on their own when stdout is a terminal (as do `catalog-players`, `catalog-clubs` and
`catalog-staff`, which print JSON lines otherwise), with whole paths and the home folder written
`~`; piped, they keep the tab-separated lines with the full path. `--text` forces the table and
`--json` the JSON lines wherever stdout goes. On a terminal the tables, `fm doctor` and the `fm:`
messages on stderr are coloured; `NO_COLOR` turns that off and `FORCE_COLOR` on, and each stream
is judged on its own. Each JSON line carries its `ordinal`, the row's place in the snapshot, which
is the key a player's archived profile is read back by.

`--shortlist` keeps the players starred in the snapshot's career, and `--saved-filter NAME`
applies a filter saved in the window: its fields fill the ones the flags leave empty, its My
club and Shortlist toggles add to the flags', and its Men only / Women only toggle keeps the
managed club's gender unless `--gender` names one. The shortlist, the notes and the saved filters
are the window's own files, read and written through the same `fm-store` code by
`fm shortlist`, `fm notes` and `fm saved-filters`. A list file that does not parse is refused
rather than overwritten (an empty one counts as an empty list), and after a write `fm` warns that a window left open keeps its own copy
and writes it back on its next edit to that list.

`fm tui [<catalog.sqlite>] [<save-id>]` is the Players tab for a terminal: a full-screen browser of
one snapshot's players, for a reader at a prompt who wants to look rather than pipe. With no
snapshot it opens on a list of the catalog's snapshots, newest first; `latest` and `previous` work
as elsewhere. It reads the catalog read-only and writes only the shortlist, and it uses the pieces
the commands above do rather than copies of them: `catalog-players`' filter, sort and columns
(`fm_store::filters`), the archived profile and `catalog-player-compare`'s lines, and the shortlist
file, which it reads again before each star and, like `fm shortlist`, never replaces when it does not
parse. It refuses to start unless stdin and stdout are terminals, restores the terminal when it
ends or panics, and with `NO_COLOR` set draws with bold, dim, underline and reverse only. The keys, which `?`
lists:

| Key | What it does |
|---|---|
| `↑` `↓` `j` `k`, `PgUp` `PgDn`, `Home` `End` (`g` `G`) | move the cursor, a page, or to either end |
| `Enter` | the player's archived profile: identity, ability, contract and every attribute group |
| `/` | search names as you type; `Enter` keeps the text, `Esc` puts the old text back |
| `f` | the filter form: club, position, min and max CA and PA and age, max wage and value; a bound `fm catalog-players` would refuse is refused here, with its reason; `Ctrl-R` empties the form |
| `x` | clear the search and the filter |
| `s`, `r` | cycle the sort key (CA, PA, value, wage, age, name, contract); reverse it |
| `c` | mark a player, then press it on another to compare them side by side; the right side's lead is green and its deficit red where more is better (ability, feet, attributes), and only differs elsewhere |
| `*` | star or unstar in the career's shortlist (`★` in the first column); `S` shows only the shortlist |
| `?`, `q` / `Esc` | the keys; go back (profile, comparison, players, snapshot list), and leave from the first screen; `Ctrl-C` leaves at once |

Only the last text typed is searched when keys arrive faster than the catalog answers, and a
snapshot's players are read when it opens, which takes seconds on a large one.

The other `catalog-*` readers are the window's profile drawers and browsable views on the
command line. `catalog-player`, `catalog-club` and `catalog-staff-member` print one record as a
single JSON object: a player or staff member's whole archived row, and a club with its
finances, facilities, sponsorships, staff, stadiums and affiliates, where a table the snapshot
was imported without is `null`. `catalog-player-history` prints that player's
`player-season-history` rows. `catalog-player-compare` puts two players of one snapshot side by side, from the same archived
profiles: identity, ability, contract, then every attribute in the groups the window's preset
editor uses, with how far the second player is above the first for every amount (not for an id); `--json` prints one line per
field. `catalog-progression` follows one uid through every snapshot of the
same career, oldest in-game date first; a uid is the save's own, so a different career knows
the same player by another one. `catalog-clubs` and `catalog-staff` list the views in name
order, keyed by the view's headers in snake case. A uid the snapshot does not hold exits 1 and
names it.

`saves.rs` finds saves in the platform's Documents folders, every Wine/Proton prefix, and
`FM_SCOUTR_SAVES` for anything else. `fm_core::saves::find` walks those folders, four deep with
dot-folders skipped and each file listed once, for both the window and `fm saves`. `fm saves`
lists every save it finds newest first, with the in-game date, game, name, size and path, or the
reason a file would not open; `--json` prints one object per save, and `--root DIR` searches
the named folders instead.

`tools/harness/save_search.py` — the one walk both harnesses and the window use: the three save roots,
four folders deep, dot-folders skipped, each save listed once. It replaced a top-of-folder
glob, which silently left two saves in `saves/from-prefix/` out of a run that reported itself
complete.

`tools/harness/differential.py` — compares the Rust reader against `fmsave` on real saves: the save
identity, every directory entry and frame bound, every section schema, and the sha256 of every
decompressed section.

`tools/harness/differential_tables.py` — the gate for ported tables. Compares one table row by row
against `fmsave`, joined on `uid` then `id` then whole content, reporting the first differing
field paths rather than two dumps. `--only-fields` narrows the comparison to a port's current
scope and prints how many fields were left out, so a half-finished decoder reads as partial
coverage rather than as a pass. The join key always survives selection; without it a single
wrong value degrades into an unrelated row appearing and disappearing. Use `--ordered` on
large exports with a shared order to compare one pair of rows at a time.
