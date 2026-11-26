# The window, in detail

Scoutr is the desktop app. Its executable is `fm-scoutr` and its source is in `crates/fm-app`.

```sh
cargo run --release -p fm-app      # the binary is target/release/fm-scoutr
./tools/install-app.sh             # build it and put it in the desktop's launcher
```

`tools/install-app.sh` writes the binary to `~/.local/bin/fm-scoutr`, a `.desktop` entry and the
icon under `~/.local/share`, and validates the entry, so an update after a build is one command
rather than a sequence to remember. It writes nothing inside the repository.

It lists the saves it finds, recursively, **grouped by the career their container names** — the eight saves on this machine are three careers, and a backup named
for a file rather than a club still joins its career's group. Each row carries two different
facts: the in-game date the save holds, and when the game last wrote the file. Groups and the
saves inside them run newest-written first. Selecting one shows its identity and import state; **Import** appends a
snapshot to `~/.local/share/fm-scoutr/catalog.sqlite3` and reports each of the 32 ported tables
as it lands. `FM_SCOUTR_CATALOG` points the app at a custom catalog.

Three tables read that snapshot and two further tabs work on the saves themselves, switched by
the tabs above them or by `Alt+1` to `Alt+7`:

- **Players** — virtualized, with an FTS5 name search, club and position filters, a CA/PA range,
  and a CSV export of the filtered rows to `~/.local/share/fm-scoutr/exports/`. The rows are
  decoded through `fm-store`'s player reader, which resolves each club name once per snapshot.
- **Clubs** — 34,246 rows of name, short name, nation id and reputation, in name order.
- **Staff** — 16,123 rows of name, club, job, age, CA and PA, in name order, with unnamed staff
  last so the first screen is not a run of empty names.

The club and staff views share one virtualized table whose cells are strings from the store, so
a new browsable table is a query and a header list rather than another widget. They filter on
the same search box, scoped to their own FTS5 kind, and export the visible rows the same way.

Measured on this machine: window open in ~110 ms, save list complete in ~190–220 ms (eight
saves, ~10 ms of identity read each), 77,205 players decoded from the catalog in ~0.9 s, 34,246
clubs in 108–116 ms and 16,123 staff in 199 ms, all on a worker thread. A fresh import of
`current.fm` measures **35.3 s** from the CLI, with the app's own import running behind visible
per-table progress instead of blocking the window.

The save list watches the same three folders it read at launch: every three seconds it stamps
each save with its path, size and write time — no container read — and only when that stamp
differs does it pay for the identity read that refills the list. A save written in the game
appears while the window is open, its row says it is newer than the snapshot it was imported as,
and the selection follows its own file rather than shifting to whatever moved into its place.

The identity area says one line about the catalog (`snapshot 2 imported 33 minutes ago`) and, when
it applies, that the file was written after that snapshot was imported — with the import button
that fixes it — which is what a save made in the game between two imports looks like.

Opening the catalog for write at launch is what migrates a catalog written by an older build.
**A migrated catalog has the view columns but not their values**, because the import that wrote
those rows projected fewer columns; the view readers then read the cell back out of the row's
archived JSON, so an upgraded catalog shows real short names, ages and abilities instead of
dashes. A re-import writes the columns and the fallback stops being read.

The two data tables size their text columns from the window's own width and pin the name to the
left, so a narrow window scrolls a table sideways with the row's name still in view, rather than
squeezing a CA column into a sliver. The layout bends rather than truncates where it can: the seven tabs wrap onto a second line in a
narrow window, the sidebar's save rows drop the career name their group already carries
(`before-logos.fm`, not `Miguel Paulo - Benfica-before-logos.fm`) and their two dates wrap instead
of being cut, the filter bar wraps, and the squad list keeps the five columns a squad is read for
and drops the value and team columns below 760 px.

Every list can be sorted by clicking a column header — unsorted, ascending, descending, and back
— with numbers compared as numbers, text with its accents folded, and a row with no value always
last in either direction. Machine names are written as words where the window shows them
(`head_physio` reads as *Head Physio*, `player-season-history` as *Player Season History*), while
a value a reader checks against the file keeps the file's own spelling.

**Tables** is the sixth tab (`Alt+6`) and it is the one that reads the save file rather than the
catalog: pick any of the 32 tables and it decodes that table straight out of the save, showing the
first 200 rows, the read's own summary — `77205 rows decoded in 2.20 s; the first 200 of them
kept` — and, for the row clicked, **every field it holds**, in the JSON's order, nested objects
indented a level per depth. That is the answer to "can I see everything": no import, no catalog,
about two seconds for the largest player table and a second or less for most.

The one table that reads slowly is the season history, and the pane gives it a season row: the
save's own in-game year first, then every season the archive holds, then *all seasons* — 2028,
2027, 2026, 2025 on the machine's save, found by a walk that costs ~0.1 s because it is the same
archive decompression a read pays. `player-season-history` narrowed to 2028 reads in 1.3–2.5 s
instead of 5–6 s. The row is drawn for that table alone: `player-season-stats` is the current
season by construction, and the other thirty tables hold no season at all.

It carries a season per row, so it can be narrowed before a line is
built: `fm table <save> player-season-history --season 2028` keeps the save's current season's
15,389 rows and takes **2.5 s instead of 6.3 s**, the walk over the archive still happening but
the lines nobody asked for never being written. `player-season-stats` has no season to narrow —
it is the current season by construction — and the other thirty tables hold none at all, which
the CLI says rather than pretending the flag worked.

The folders it searches are the ones the game writes to, resolved on the machine it runs on:
`FM27_SCOUT` and `FM_SCOUTR_SAVES` first when they are set, then **every** Wine/Proton prefix
under the Steam libraries (`.local/share/Steam`, `.steam/steam`, the Flatpak library, `~/.wine`),
then a native Linux or macOS install, then Windows' `Documents` and its OneDrive redirection — the
probing costs about 1 ms, and each root it finds is logged so "it finds nothing" is answerable.
No Steam app id is written down anywhere: the ids differ per version.

**Squad** is the seventh tab (`Alt+7`): the club the save's human manager runs, read out of the
save file — the `managed-clubs` row names it, and `players::read_club` writes that club's rows
instead of all 77,205 — with each player's age, position, ability and value in the list and his
whole row one click below it. On the machine's save the club is SL Benfica and the read is 107
players in 1.9 s, of which 1.2 s is the players decode the Players tab pays anyway; the list
carries its team slot because the club field holds every team it runs, youth and loans included.

**Saves** is the fifth tab (`Alt+5`) and it does what `fm backup`, `fm restore` and
`fm catalog-prune` do, on the save selected in the sidebar: back it up and show every copy with
the date it holds, restore one, or prune the catalog. A copy older than the save asks before it
is put back — the question names both dates, and *Restore anyway* is the `--force` path — and a
refused restore keeps the list it came from. Pruning always shows what it would delete and how
much of the catalog that is, with a dry run beside the button, because the vacuum is the one
action here that cannot be undone. Each of the three runs on a worker thread and disables only
its own buttons.

**Compare** is the fourth tab (`Alt+4`), and it reads what `fm compare` reads: one row per table
either snapshot imported, with the rows and keys unchanged, added, removed and changed, then the
differing keys of the table picked from that list, each changed key naming up to eight of the
fields that moved. Two steppers choose the pair by walking the catalog's snapshots newest first
and never onto the snapshot the other stepper holds; with fewer than two snapshots the tab says
so rather than showing an empty table, and a table whose rows were imported before hashes
existed shows its counts with a note rather than zeroes. The read happens on a worker thread and
the pane keeps what it read, so leaving the tab and coming back costs nothing.

Measured on a scratch catalog holding `current.fm` and a save two seasons earlier: the window
opened in 305 ms, listed its 8 saves in 426 ms, read 77,205 players in 786 ms, and compared the
pair in **5.2 s, reporting 27 tables differ** — the same 27 the CLI counts on that pair. The
pane was checked in the running window, not only compiled: it shows `affiliates 168 168 107 61
61 - - - no row key; compared by row content` and `clubs 34245 34246 20193 14052 14052 1 0
14052`.

The window also names competitions, from the same two-column map `fm import --names` takes:
`$FM_SCOUTR_NAMES` for an explicit file, else `names.csv` in the app's data directory. The map is
looked for when an import starts, not when the window opened, so a file dropped in place is used
by the next import; a map that is there but does not read stops the import with its path in the
error, because an import that quietly leaves every competition unnamed is the worse trap. What
the window still does not do is edit a save — that is the next section.

**The stack pair is pinned:** `gpui 0.2.2` with `gpui-component 0.5.1`. `gpui-component 0.10`
resolves `gpui` to the `gpui-pre 0.3.12` line, whose types are unrelated to `gpui 0.2.2`, so
the two stated versions cannot compile together; 0.5.1 is the release that names `gpui 0.2.2`
and carries the same virtualized `Table` and `Input`. `gpui 0.2.2` is also the line that reaches
`xattr`, so the vendored patch above is what makes this pair build on Linux.

The virtualized table needs a pixel-tall parent: a percentage height leaves its uniform list
with no viewport until the next layout, so the players table is given the viewport height less
the fixed header, filter bar and identity above it.
