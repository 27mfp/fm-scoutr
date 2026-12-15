# The window, in detail

Scoutr is the Linux desktop app for FM26 and FM27 saves and live FM27 career management.
Its executable is `fm-scoutr` and its source is in `crates/fm-app`.

```sh
cargo run --release -p fm-app      # the binary is target/release/fm-scoutr
./tools/dev/install-app.sh             # build it and put it in the desktop's launcher
```

`tools/dev/install-app.sh` builds the app and installs it to `~/.local/bin/fm-scoutr` by default.
It installs the launcher entry and icon under the XDG data directory and validates the entry
when `desktop-file-validate` is available.

## Discover and import saves

The sidebar groups discovered saves by career. A career is two lines: a disc with the career's
initials and its name, then `in-game date · N saves`; the newest save's write time is in the row's
tooltip, and the most recently played career carries a small green dot (tooltip **Last played**)
instead of a badge. There is no subtitle under the **Scoutr** name. Career groups start collapsed. Expand one to see its three most recent saves, then choose
**Show … older saves** to see the rest. Selecting a save shows its identity and import state.
**Import save** appends a snapshot to `~/.local/share/fm-scoutr/catalog.sqlite3` and reports progress
per table. Set `FM_SCOUTR_CATALOG` to use a different catalog. See the [save roots](developing.md#save-roots).

## Browse the catalog

Three tables read that snapshot and seven further tabs work on comparisons, backups, raw tables,
the squad, the live game, the manager overview and fixtures — ten tabs in total, switched by the
tab bar above them (underlined tabs with an icon, grouped by thin separators as career — Home, Squad,
Fixtures; database — Players, Staff, Clubs, Compare; tools — Manage, Tables, Saves) or by `Alt+1` through `Alt+0` (`Alt+1` Players, `Alt+2` Clubs, `Alt+3` Staff,
`Alt+4` Compare, `Alt+5` Saves, `Alt+6` Tables, `Alt+7` Squad, `Alt+8` Manage, `Alt+9` Home,
`Alt+0` Fixtures), plus `Ctrl+K` for the **Command Palette** and `Ctrl+B` to toggle the sidebar:

- **Players** — virtualized, with an FTS5 name search, club and position filters (each marked by an
  icon and a placeholder, with a clear button), a CA/PA range,
  subtle highlighting for the human manager's club, bidirectional live **shortlist** sync, and a CSV
  export of the filtered rows to `~/.local/share/fm-scoutr/exports/`. The rows are decoded through
  `fm-store`'s player reader, which resolves each club name once per snapshot.
- **Clubs** lists name, short name, nation and reputation.
  Clicking a club opens a **profile drawer** over the still-mounted table: club details,
  monthly finances, facilities and stadiums, sponsorships, affiliate groups, staff from the
  selected snapshot, and per-career **Club Notes**. Related records are joined on their projected
  club UID; affiliate groups are matched by membership. A table absent from the snapshot says *Not
  imported in this snapshot*; an imported table with no matching records says *None recorded*.
  Stadiums are matched by ownership and recorded home clubs, which can include rented grounds.
  **Back** or the backdrop
  closes the drawer; **View squad** opens that club in the Squad tab. Late profile reads for
  another club or snapshot are dropped.
- **Staff** lists name, club, job, age, CA and PA, with unnamed staff
  last so the first screen is not a run of empty names. Clicking a row opens a read-only
  **profile drawer** with that staff member's archived row from the selected snapshot, grouped
  as Person, Club and job, Contract, then each object the reader wrote (ability, personality,
  attributes, preferences). Only that one row is decoded, on a worker, and a read that finishes
  after another row was clicked is dropped. **Back** or a click on the dimmed table closes it.

**Nation names.** The app resolves each save-local nation position through the snapshot's
`nations` table and the built-in name map. An optional UTF-8 `database_id,name` CSV at
`$FM_SCOUTR_NATIONS` or `$XDG_DATA_HOME/fm-scoutr/nations.csv` can override or extend the map.
Unmapped nations keep their numeric IDs. Restart the app after editing the CSV. Blank lines,
a header and `#` comments are ignored.

The club and staff views share one virtualized table whose cells are strings from the store, so
a new browsable table is a query and a header list rather than another widget. Each tab keeps its
own search box, scoped to its own FTS5 kind — a query typed in Clubs is still there on the way
back and never filters Staff (or Players) — and export the visible rows the same way. Their
columns end at the table's right edge: the widest text column that is not the pinned name takes
whatever room the others leave, refitted as the window changes width until a column is dragged
by hand, so no empty strip after the last column reads as a column of its own. Every table stripes
only the rows it holds: a short result ends at its last row instead of a run of blank striped
rows that look like data.

Imports, player view preparation and profile reads run on workers. The app preloads catalog
views for the active snapshot and prepares the managed club's save-based views in the
background. See [desktop verification](verification.md#the-window-without-a-display) for
headless tests, synthetic benchmarks and app invariant checks.

Every three seconds the save watcher stamps
each save with its path, size and write time — no container read — and only when that stamp
differs does it pay for the identity read that refills the list. A save written in the game
appears while the window is open, its row says it is newer than the snapshot it was imported as,
and the selection follows its own file rather than shifting to whatever moved into its place.

The sidebar narrows from 340 px to 280 px below 1050 px and 220 px below 780 px. The selected
save stays visibly marked, and the first-run screen explains that saves appear automatically
and offers **Choose save folder** to search one folder for the session.
An upper-right toggle collapses it to a 60 px icon rail with an expand control, saves shortcut
and Settings, which stays highlighted while the Settings screen is open. Folding the sidebar away
and back keeps the save list where it was scrolled, and resizing the window or changing the
interface scale — which rewraps the rows above the selected save — scrolls just enough to keep that
save in view. With no saves found, the sidebar shows no count
and leaves the explanation to the main pane. The width transitions smoothly over 200 ms (also when using `Ctrl+B`), reverses
without jumping, and retargets if the responsive breakpoint changes. The selected save, active
tab and filters persist while it is collapsed; the
table's available width now accounts for the rail instead of an always-open sidebar.
The selected save's header is its name, then one line of icons: in-game date, write time and size
(the size's tooltip names the `.fm` file). A save not imported yet shows an amber **Not imported yet**
tag on that line. The **Import save**, **Refresh data** or **Update data** action sits beside the
identity, with a **⋯** menu after it. Its **Remove** item opens an inline confirmation naming the exact save path. Confirming
**Move to Trash** invokes the system Trash/Recycle Bin on a worker thread. It checks the `.fm`
extension, regular-file identity and recorded size/write time immediately before moving. A failed
operation leaves the save in place and displays the error; success removes the row and selects the
next available save. Snapshot imports, backups, filters and other careers are never deleted by
this operation. A save already moved out of the scanned directories is not reintroduced by a
stale watcher result.
The sidebar footer contains **Manage Game** and **Settings**, as left-aligned icon rows (the first
carries a green dot while the game bridge is connected). Settings shows snapshot counts,
the catalog path and graphics configuration, with technical paths under **Show technical details**.
The UI ships a small embedded Lucide SVG icon set, so tabs and actions have consistent iconography
without extra installation or network requests.

**Settings → Dates & time** is a dedicated card with date pattern (European/ISO/US/written),
12/24-hour time, seconds, local/UTC display time zone and relative/exact import timestamps. All
choices update a live preview of a fixed past instant, 17 August 2024 at 14:05 UTC, whose day and
month cannot be mistaken for each other, and are saved atomically to the XDG config directory, separate from
the catalog and graphics folder preference. Display formatters are applied to careers, saves,
selected save metadata, backups/restore prompts, prune snapshots and Compare labels. The source
game's calendar dates are never shifted for time zones. Raw save rows, internal comparisons,
backup file names, CSV exports and the catalog's UTC timestamps remain unchanged.

The identity area says one line about the imported data (`Data imported 33 minutes ago`) and, when
it applies, that the file was written after that snapshot was imported — with the import button
that fixes it — which is what a save made in the game between two imports looks like.

Opening the catalog for write at launch is what migrates a catalog written by an older build.
**A migrated catalog has the view columns but not their values**, because the import that wrote
those rows projected fewer columns; the view readers then read the cell back out of the row's
archived JSON, so an upgraded catalog shows real short names, ages and abilities instead of
dashes. A re-import writes the columns and the fallback stops being read.

The Players, Clubs and Staff tables calculate their starting text-column widths from loaded names,
clubs, positions and staff jobs, allowing wider cells when content would otherwise be clipped.
The name is pinned on the left, and its width is bounded by the remaining viewport so a narrow
window still has a horizontally scrollable region. The room a table fills is the window less the
sidebar and, while it is open, the Chat panel. Room left over widens the name column first, up to
300 px, and then one wide text column (the club, or the short name for Clubs). The built-in horizontal scrollbar remains
visible, and the column dividers can be dragged to override starting widths. Search/filter and
graphics refreshes do not reset manually chosen widths. The layout bends rather than truncates
where it can: the ten tabs wrap onto a second line in a
narrow window, the sidebar's save rows drop the career name their group already carries
(`before-logos.fm`, not `Carlos Silva - Benfica-before-logos.fm`) — a file named for its career
alone, such as `123.fm` in the career `123`, keeps its whole name — career names wrap rather
than being cut, a save name wraps only after a `-`, `_`, `.` or space so no word is split and the
extension stays on its last piece (a piece wider than the sidebar is cut with an ellipsis, and
the row's tooltip names the whole file), dates in the sidebar and the identity line wrap between facts but never
inside a date or its time, the filter bar wraps, and the squad list adapts from seven to five, three, or two
columns based on the width left after the sidebar, always keeping the player's name and age.

The **Players** tab reads the `managed-clubs` identity of the selected save on a worker thread,
independently of imported player data. The resulting club UID matches the catalog's player
`club_uid`, so senior and youth team players are highlighted without relying on names. A
subtle tinted row, narrow leading rule and small marker make the membership visible even in a
long virtualized table; their green is not the selection's blue, so a club row never reads as the
selected one. Rows and the header are sized in rems, so they grow with the interface scale
instead of letting 125% text overlap the next row. The **My club · On/Off** action enables or disables only the styling;
the table delegate is updated in place, leaving filters, sort, scroll and manual column widths
intact. Results from a previous save or an older revision are discarded. If no human-managed
club exists or the read fails, no highlight or toggle is shown.

Clicking any Players row opens a profile drawer above the still-mounted table. GPUI's
`TableEvent::SelectRow` resolves the clicked visible row through its current filtered/sorted
ordinal; the catalog reads only the corresponding archived JSON profile with an indexed
`(save_id, ordinal)` lookup and verifies the player's UID. A background worker decompresses
just that row using the imported table's zstd dictionary. The panel shows a graphics-pack portrait
when available, club, key stats, and top FM **Role Suitability** badges scored across 19 FM roles
from the player's attributes. Its own navigation switches between **Attributes**
(Technical, Mental, Physical, Goalkeeping, Set Pieces in the FM taxonomy),
**Info** (player, club, eligibility, foot ratings, hidden attributes, personality, and per-career
**Manager Notes**),
**Traits**, **Contract** (readable terms, loan, clauses and registration history), **History**
(including on-demand multi-snapshot **Progression** across imported snapshots of the same career),
and **All fields**.
Each category has compact, readable rows; lower-priority hidden ratings stay outside visible
attribute categories. Monetary amounts retain raw save units rather than assuming a currency
or wage period, and contract calendar dates use the app's date preference. **All fields** is a
tab like the others and still exposes every original archived key, including unresolved values:
keys are written as words, nested records are indented under a heading, and a value the record
holds empty is a dimmed dash rather than `null`. The header lists every position the table does,
**Compare** and **Edit** share one row, and high attribute ratings keep their colour legible on a
dark theme. The club name under the player's name is a link: it puts that name in the Players
**Club** filter, leaves the other filters as they were and closes the drawer on the filtered
table. The club filter matches names that contain its text, so a club whose name another club's
contains (a B team) brings that club's players too. The table behind the drawer is dimmed; when the strip left beside a 470 px drawer
would be too narrow to read, the drawer takes the whole pane. Closing via Back or the backdrop returns
to the same table position, filters, sort and column widths. Missing profiles and read errors
are shown without blocking the window. A stale worker response for another selected player,
closed panel or snapshot cannot replace the active profile; no save file is modified.

**History** lists the player's past seasons from the snapshot's `player-season-history` **catalog
table**: one line per season, club and kind of competition (league, cup, continental,
international, friendly), newest season first, with appearances (starts plus substitute
appearances), goals, assists and average rating; a value the row does not carry is a dash, not a
zero. It is read when the tab is first shown, on a worker, by `Catalog::player_season_history`,
which finds the player's rows by the projected `player_uid` column and decompresses only those.
A snapshot imported without that table says so instead of showing an empty list. Beside season
history, **Progression** loads the player's attribute and ability trajectory across multiple
imported snapshots of the same **career** from the catalog on a worker thread. A reply for
another player or snapshot, or a second reply for the same one, is dropped; a failed read is
tried again the next time the tab is shown.

Images are optional and local. A graphics worker scans the user's configured FM `graphics`
folders and parses each pack's typed config.xml destinations, rather than guessing filenames.
A portrait uses the published person ID (unique_id), never the player/staff row UID. Club badges
use the club record's unique_id (the editor database identity); relational club UIDs are joined
to it only in the owning save or catalog snapshot. Competition badges use the competition's
decoded database_id; a competition row ID is not a pack key. Home and Fixtures carry the
opponent's club reference without a name-based image fallback. Snapshot Compare decorates only
an unambiguous single-row identity, and a changed record needs the same public ID on both sides.
Unresolved or conflicting identities render initials or no decoration rather than unknown artwork.
Two different explicit portrait files claiming the same public person ID are ambiguous and draw
initials. A regular user-pack mapping takes priority over a name-matched portrait produced by
Scoutr's old base-graphics extractor. A collision between an `r-` and an unprefixed person
destination still draws initials regardless of folder order.
The table delegates resolve images only for
visible rows via GPUI's image cache; loading, missing files and decode errors render a fixed-size
initials badge so cell geometry remains stable. The badge takes two characters, digits included,
so `Schalke 04` reads `S0` and `1860 München` reads `1M` rather than one letter or `?`. When several sources map the same club, the
largest crest wins (read from the file header, never decoded at scan time), so installing a
higher-resolution pack improves a badge even if a smaller pack is scanned first. Large raster
artwork is downsampled and cached under `${XDG_CACHE_HOME:-$HOME/.cache}/fm-scoutr/thumbs/`.
Crests preserve their aspect ratio. **Choose folder** stores a pack location in the XDG config
directory, and **Rescan** reindexes packs and retries previously failed image loads. Steam
aliases are scanned once. In tables a broken club icon can fall back to a logo for the same
verified public ID, never a similarly named club.

The pack summary is a count of mappings, not coverage of a specific snapshot. For a local
diagnostic, launch `FM_SCOUTR_GRAPHICS_AUDIT=603,654,1487 fm-scoutr` with up to ten club row UIDs
from the chosen snapshot. Wait for both the graphics scan and the Clubs rows to finish. Each
`graphics audit` line shows the snapshot's public ID and which XML icon/logo mappings exist,
not whether a file decoded successfully. No portrait names or file paths are included in these
lines. Switching snapshots or rescanning repeats the probe.

The legacy automatic base-graphics export directory may still supply its portraits, but its
club mappings used internal row UIDs. The app deliberately skips those club records. Use a pack
with verified club database IDs; never restore a row UID as a fallback or assume a legacy
Scoutr-generated logo export is a database-ID pack. Nation flags are indexed under their
database IDs, but views without a proven nation join do not use them as decoration.

Every list can be sorted by clicking a column header — unsorted, ascending, descending, and back
— with numbers compared as numbers, text with its accents folded, and a row with no value always
last in either direction. In **Players**, a sort or a filter that changes the rows returns the
table to its first row, so the best matches are not left above the fold, and the selected player
stays selected by uid on whatever row he now holds — or on none, if the filter dropped him —
rather than the highlight staying on a row position that now shows someone else. Machine names are written as words where the window shows them
(`head_physio` reads as *Head Physio*, `player-season-history` as *Player Season History*), while
a value a reader checks against the file keeps the file's own spelling.

**Tables** is the sixth tab (`Alt+6`) and it is the one that reads the save file rather than the
catalog: the compact **Choose table** control expands to show all 32 tables and folds away after
a selection. Its words stay the same either way; a chevron and the selected style say whether the
list is open, as the Players filter toggles do. The selected table decodes straight out of the save, showing the
first 200 rows, the read's own summary — `77205 rows decoded in 2.20 s; the first 200 of them
kept` — and, for the row clicked, **every field it holds**, in the JSON's order, nested objects
indented a level per depth. That is the answer to "can I see everything": no import, no catalog,
about two seconds for the largest player table and a second or less for most. The list numbers
rows from 1, as the detail's `row 1 of 200` does, and lays each row's leading fields out as cells
under their own headers. Where a read stops decoding once it holds the 200 rows the list keeps —
the season history narrowed to one season does — its summary counts those 200, and the note
under the list says the table may hold more rather than claiming the summary counts every row.
The list and the detail share the room below the chooser, so opening it does not push the detail
off the window: the list takes what is left, and the detail is as tall as the row it shows, up to
two fifths of the room, so a short row does not leave a tall empty box under a ten-row list.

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
**View squad** in a club profile takes the manager's club's place: the same read runs for that
club's UID, its name heads the list, and **Back to my club** returns to the manager's own. Squad
actions are not offered for a club picked this way, since a preset is meant for the squad being
managed. A read that finishes after another club was chosen is dropped.
The slot reads as *First team* or *Team slot 2* rather than a bare number, the value uses the
Settings money format, and every column sorts on a header click like the other lists. The list
and the open player's fields share the pane's height, and the open player is marked with the
same filled row and accent rule as the selected save. His fields are drawn as the profile
drawer's **All fields** table — keys in words, values right-aligned, an empty field as a dim
"—" — from the same code, so the two never disagree about how a record reads.

The squad summary counts first-team and other team slots, groups each player's first natural
position by line, and shows average age and numeric CA/PA. Position counts and averages use the
first team when present, otherwise all loaded players. The same scope counts contracts ending
between the in-game date and six calendar months later, active typed **Injured** players (decoded
from the save's `injuries` table, excluding historical injury log entries), incoming loans
(`on_loan`), **Loaned-out** players, and players with suspension records. Unknown positions and
missing averages stay explicit; negative PA range codes are excluded from the average. Suspension
records do not promise an active ban in the next competition.

A collapsible **Best XI & Roles** solver inside **Squad** scores the loaded players across 19 FM
roles and 6 formations, renders the solved starting eleven on a 2D pitch, and links directly to
**Manage** to apply the lineup in the live game.

**Saves** is the fifth tab (`Alt+5`) and it does what `fm backup`, `fm restore` and
`fm catalog-prune` do, on the save selected in the sidebar: back it up and show every copy with
the date it holds, restore one, prune the catalog, or open the save directly with **Load in Live
Game**. A copy older than the save asks before it
is put back — the question names both dates, and *Restore anyway* is the `--force` path — and a
refused restore keeps the list it came from, and the line about what Restore does appears only
once there is a copy to restore. The backups are counted in words; the backup folder's path sits
behind *Show technical details*, and an outcome names the copy's file rather than its whole path.
Pruning always shows what it would delete, with a dry run beside the button, because the vacuum
is the one action here that cannot be undone. Its heading counts the snapshots in the whole
catalog, the catalog file's size and how many a prune would take, so a catalog with nothing to
prune never reads as an empty one. A snapshot records the size of the save it came from, not of
its rows, so a listed snapshot says *148 MB save* and no byte count is promised before a prune;
the outcome names the catalog's size before and after the vacuum. The list is counted again
whenever the catalog's snapshots change, after an import as after a prune. Each action runs on a
worker thread and disables only its own buttons. Below backups and pruning, **Edit History & Undo**
scans `<catalog_dir>/edits/*.jsonl` so past **patch** **journals** remain inspectable and undoable
across app restarts.

**Compare** is the fourth tab (`Alt+4`), and it reads what `fm compare` reads: one row per table
either snapshot imported, with the rows and keys unchanged, added, removed and changed, then the
differing keys of the table picked from that list, each changed key naming up to eight of the
fields that moved. Two steppers choose the pair by walking the catalog's snapshots newest first
and never onto the snapshot the other stepper holds; with fewer than two snapshots the tab says
so rather than showing an empty table, and a table whose rows were imported before hashes
existed shows its counts with a note rather than zeroes. The read happens on a worker thread and
the pane keeps what it read, so leaving the tab and coming back costs nothing: the key lines are
built on the worker that read them, and a value longer than 120 characters — a league table's
`rows` is one JSON array of tens of thousands — is cut with a count of what it left out. Clicking
it shows up to 4,000 characters, and **Copy value** puts the whole `old -> new` on the clipboard.
The summary takes the pane's height until a table is picked, then shares it with that table's
keys. Its header stays put over its scrolling rows, and a window too narrow for its nine columns
scrolls the counts sideways under a pinned table name, as the Players table pins its names; counts
carry thousands separators, a key with no indexed name is titled
by its key, and both lists keep their scroll position across clicks and visits.

Measured on a scratch catalog holding `current.fm` and a save two seasons earlier: the window
opened in 305 ms, listed its 8 saves in 426 ms, read 77,205 players in 786 ms, and compared the
pair in **5.2 s, reporting 27 tables differ** — the same 27 the CLI counts on that pair. The
pane was checked in the running window, not only compiled: it shows `affiliates 168 168 107 61
61 - - - no row key; compared by row content` and `clubs 34245 34246 20193 14052 14052 1 0
14052`.

**Advanced filters** extend the Players bar without a new catalog query. The bar has no labels
above its inputs: a search field with a magnifier, then compact **Club** and **Position** inputs,
the `My club only`, `Shortlist only` and gender toggles, one **Filters** button and, only while
a filter is in force, **Clear filters**. **Filters** opens the ability row and the more-filters row
together (the two rows keep their own state) and says how many of their inputs hold values
(`Filters · 2`). On the right, icon buttons with tooltips: **Sync shortlist from Live Game**, the
managed-club highlight (shown selected while on), **Saved filters** (its tooltip counts them as `Saved
filters (1 saved)` rather than borrowing the active count's `· 1`), **Columns** and **Export CSV**.
Before the save is imported the view shows a database icon, a sentence and the **Import** button.
The ability row holds CA and PA bounds; the second row holds age, maximum wage, contract end date, maximum transfer
value and minimum position familiarity, which applies with the position filter. `My club only`
uses the same managed-club UID as the row highlight, so youth teams come with the senior squad.
When the **managed club**'s **club gender** is known, `Men only` (or `Women only`) hides players at
clubs of the other gender and keeps free agents. It is on by default, so a men's career does not
list women's football; click it to see everyone. The gender is the club record's `gender_code`
(`0` men's, `1` women's), projected into `clubs.gender_code` at import and read from the archived
club JSON for a snapshot imported before the column existed.
The values are read from the archived player JSON at import time (`wage`, `contract.end`,
`positions`) and from the existing projection (`nation_id`, `transfer_value`), so no schema
migration is involved. Invalid text refuses the filter and leaves the previous row set in place;
a bound on a field drops rows that do not carry it.

**Shortlist.** The star at the start of each name cell, and the drawer's **Shortlist** button,
star a player in the selected **career**'s **shortlist**; a click on a row's star does not open
the drawer. `Shortlist only` in the filter bar keeps the starred players, and unstarring one under
it drops his row at once. The list is keyed by career name and player uid, so every save and
snapshot of one career shares it and a re-import keeps it. Two playthroughs the game stores under
the same name share one list: the container's name is the only career identity a save exposes —
the sidebar groups by it and backups and restores match on it — and the one candidate beside it,
the human manager read out of `managed-clubs`, is not known to be unique across playthroughs (its staff
uid is assigned from the database the career starts from) and is not known until a save read
finishes. Naming a new career
distinctly in the game keeps its shortlist apart. It is written to
`~/.local/share/fm-scoutr/shortlist.json` (or under `$XDG_DATA_HOME`) through a temporary file and a
rename, so an interrupted write leaves the previous list; a failed write is said above the table.
Nothing about it is written into a save or the catalog. When the live **game bridge** is connected,
**Sync from Live Game** pulls the live in-game shortlist into the career's local shortlist, and
player actions can push starred targets back to the live game's shortlist. `fm shortlist`, `fm notes` and
`fm saved-filters` read and write the same files from a terminal; the window loads them when it
starts, so a change made there while it is open lasts until the window's next edit.
`fm tui` stars through the same file, reading it again on every star, so it keeps what the window
wrote; it is the Players tab for a terminal, not a second window (see `docs/tables.md`).

**Manager Notes and Club Notes.** Per-career reader notes attach to any player (in the Players
**profile drawer**) or club (in the Clubs **profile drawer**). Like the shortlist, notes are keyed
by career name, entity kind and UID, stored atomically in `~/.local/share/fm-scoutr/notes.json`
(or under `$XDG_DATA_HOME`), survive re-imports, and never modify a save or the catalog.

**Saved filters.** The `Saved filters` toggle opens a row with a name field, **Save filter** (or
Enter) and one chip per saved filter. Saving keeps the text of every filter input that holds some,
plus `My club only`, `Shortlist only` and the same-gender toggle, under that name; a name already used is replaced where it
stands. A chip's name applies the filter — inputs it does not hold are cleared, and the groups
holding its values open — and its bin deletes it. Saved filters are not tied to a career. They are
written to `~/.config/fm-scoutr/saved-filters.json` (or under `$XDG_CONFIG_HOME`) through a
temporary file and a rename.

**Player comparison** is a read-only overlay inside the Players pane. The profile drawer's
**Compare** button stores the decoded profile; opening another player and pressing **Compare
with …** builds the pair. The overlay shows identity, age, CA/PA, position, contract, height,
preferred foot and all five visible attribute groups, with the higher value marked on each row
— except age, which is shown without a verdict. The two players' names stay pinned above the
scrolling rows, aligned with their values, so a row far down still says whose column is whose.
**Swap** and **Close** are in the header; the comparison covers the drawer while it is open, and
closing it returns to the drawer. No worker, catalog query or save read is involved: both
profiles were already decoded for their drawers.

**Player editing** keeps the same rule as the CLI: the source save is never replaced. The profile
drawer's **Edit** button builds a local `PlayerEdit` from the archived JSON; only fields the
snapshot actually carries become rows, and a potential ability stored as a negative range code is
omitted. Arrows nudge inside each field's range, Reset restores one row, Preview lists
original → staged, and Apply sends the changed `(uid, Field, value)` triples to
`fm_core::patch::apply` on a worker. The worker writes a new `.fm` beside the source and a JSONL
journal under the catalog's `edits/` folder, verifies every unedited section, and reads every
field back before the window shows the result. The drawer then offers **Undo this edit**, which
calls the journal undo path and writes a restored copy, as well as **Load edited copy in Live
Game** to open the written `.fm` copy directly in the running game via the bridge. Editing is refused when the save is newer
than the imported snapshot — the **Edit** button is disabled before any click, with the reason
written under it — and a borrowed layout needs an explicit acknowledgement, said in the same
warning notice the identity uses.

**Squad actions** in the Squad tab expose `fm_core::patch::builtin_presets()` — Match fit
(condition and sharpness to 100%), Potential at least 170, Physical +1 and Technical +1 — plus a
direct **Edit stats** button on any selected squad player and a full 63-field **Custom Edit**
builder (ability, match readiness, club/physical metadata, reputation, both feet, and all 52
attributes). Custom edits support multi-field drafts (`Set`, `At least`, or `Add` per field) and
reusable saved custom **presets** persisted atomically in
`~/.config/fm-scoutr/custom-presets.json` (or under `$XDG_CONFIG_HOME`), which `fm presets`
also lists, saves to and removes from and `fm bulk --preset` applies; the window rewrites the
file from its own copy on its next preset edit, so a change made there while it is open is lost
then. The
scope is first team only by default; the toggle includes every team the club runs. The card says
which players that is — `Applies to 26 first-team players of the 105 in the squad` — so its count
and the squad's never read as two answers to one question. A preset is
staged behind a confirmation that names the preset, the player count and the fields it changes
in words, then runs on a worker
with the same gate, verification and journal as a player edit. While it runs the card names the
**apply phase** it has reached — `Step 3 of 4 · Verifying the copy…` — as
`fm_core::patch::apply_preset_with_progress` reports it: reading players, writing the copy,
verifying it, reading it back. A phase from a preset or player edit the window has moved on from
is dropped. A player edit reports its phases the same way through `apply_with_progress`; the
window keeps the open player's phase for the edit panel. The CLI still calls `apply` and
`apply_preset`, which report nothing. The result keeps its journal, offers the same undo, and
offers **Load edited copy in Live Game**.

## Settings

**Settings** carries **Language** (English / Português), appearance, money, automatic imports,
dates and time, and **Live Game Bridge** configuration. Theme
(match system, light, dark) calls `Theme::change`; interface scale sets the window's rem size and
the theme's font sizes from 75% to 200%, so rem-based spacing and pixel text move together.
Money is display-only:
a currency code and a divisor for raw values (1 as stored, 10, 100 or 1,000) format profile and
comparison values, while CSV, backups and the catalog keep raw numbers. The wage period starts at
*As stored*, which shows the raw figure with no period after it; choosing Weekly, Monthly or Yearly
reads the stored figure as weekly and converts it. The Money card has its own banknote icon, so it
no longer shares the Local data card's. The warnings under a save's identity — compatibility mode
and newer save data — sit on a tinted panel with a warning rule and are written in the body text
colour, readable in both themes. Automatic import is opt-in and off by default; when on,
a save the game has written since its snapshot is imported by the existing worker, and the
revision it tried is remembered so a failed import does not loop. **Settings → Live Game Bridge**
configures a custom bridge address (default `127.0.0.1:27127`), **Fog of War** mode, the opt-in
**Auto-poll (5s)** live bridge toggle, copies the Steam launch option and runs **Check Bridge
Setup (Doctor)**. **Preview Plugin Setup** and **Install / Update Plugin** use the same installer
as `fm-mcp setup`. For a custom plugin path, use the [CLI setup](install.md).
The fog setting applies to save actions in **Manage**. The scouting tables and profile drawers
display their imported save data.

The window also names competitions, from the same two-column map `fm import --names` takes:
`$FM_SCOUTR_NAMES` for an explicit file, else `names.csv` in the app's data directory. The map is
looked for when an import starts, not when the window opened, so a file dropped in place is used
by the next import; a map that is there but does not read stops the import with its path in the
error, because an import that quietly leaves every competition unnamed is the worse trap. The
window's editor writes only fixed-width fields to a new copy; variable-length edits remain the
next boundary.

## Manage the live game

Open **Manage** with `Alt+8` or **Manage Game** in the sidebar, even before selecting a save.
The app runs actions directly through `fm_mcp::engine`. Live actions require the
[FmAgent plugin](install.md) inside FM27.

- **Live game control bar & Blocker Alert Banner:** shows the **game bridge** connection state
  (`127.0.0.1:27127` by default), in-game `phase`, **continue flow state** (`flow_state`) and
  `Live match active` badge, with one-click shortcuts to **Check State**, **Launch**, **Load
  Career**, **Load Selected**, **Save**, **Continue**, **Advance**, an opt-in **Auto-poll (5s)**
  toggle and a **Fog of War** toggle. An in-flight action stays visible until it returns, and
  other Manage actions wait for it to finish.
  Whenever the live game reports an active match or a non-`CanContinue` flow state, a **Blocker
  Alert Banner** surfaces the blocker with recovery actions. When **Advance** stops on an incoming
  offer, **Review offer** opens that offer by its inbox message ID. Accepting, rejecting or sending
  a counteroffer uses the regular preview and apply flow. When the bridge is offline,
  **Check Bridge Setup** runs the built-in **Bridge Doctor**.
- **Action groups.** **Career**, **Inbox**,
  **Tactics**, **Match Day**, **Squad**, **Recruitment**, **Club & Board**, **Staff**,
  **Training**, **Save Tools**, **Diagnostics**, and **All Actions** (a live searchable workbench
  over every registered action).
- **Interactive domain boards & 2D tactical pitch:** every domain opens with one-click read and
  common workflow shortcuts, and populates purpose-built interactive boards above the workbench —
  **Inbox** (clickable messages, response options, **staff advice**), **Tactics** (tactic slots,
  per-slot **tactical role** fit table, and a 2D tactical pitch view), **Team & Opposition
  Instructions**, **Set Pieces** (**set-piece routines**, **set-piece takers**, penalties,
  priorities), **Match Day & Team Sheet** (starting XI and bench with Clear/Pick, live match
  scoreboard, shouts, team talk, press conference choices), **Squad** (captains, squad planner,
  dynamics alerts), **Recruitment & Transfers/Clauses/Scouting** (scout reports, shortlist,
  incoming offers, transfer clauses, scouting focuses, contract negotiation cards), **Club Vision
  & Standings** (club vision, league standings, board requests, job market), **Data Hub**,
  **Opposition Report**, **Staff & Responsibilities** (toggles and assignments), and **Training &
  Intensity** (intensity, individual training, mentoring groups).
- **Schema-driven forms, structured JSON editors & write guardrails:** selecting any action builds
  typed controls (enum chips, tri-state booleans, numeric/text fields, plus structured visual
  editors for array and object JSON parameters with a **Raw JSON** toggle). Mutating actions run
  behind the unified write guard: **Preview (Dry Run)** runs with `apply: false`, shows a
  structured preview banner with **Apply Now**, and automatically carries `planned_count` into
  `expect` on batch writes that return a count. Changing the form requires a matching preview
  before applying. History entries remain available for inspection. Live writes use the shared
  [match-state checks](mcp.md#preview-and-apply).
- **Structured result viewer & session log:** responses render as KPI cards, striped tables for
  object arrays, lists, nested key-value blocks, and **Copy JSON**; recent runs stay clickable in
  **Recent Actions**.
- **Cross-tab live shortcuts:** Player profiles, Staff profiles and the Squad tab carry **Live**
  action buttons that jump straight into **Manage** pre-filled with that person's name.

## Home and Fixtures

**Home** (`Alt+9`) is a manager dashboard aggregating offline save tables
(`players`, `fixtures`, `finances`, `injuries`) alongside live **game bridge** status (and
available even before a save is selected for checking the live game):

- **Next match & recent results:** upcoming fixture with date, competition, opponent and venue,
  beside recent played results with scores and W/D/L tags.
- **Squad health:** first-team and total squad counts, average age and CA, contracts expiring
  within six months, active typed **Injured** players (count and list), incoming and **Loaned-out**
  counts, and suspension records.
- **Finances snapshot:** latest recorded month's balance, total income and total expenditure
  formatted with the Settings money preference.
- **Live bridge status, Blocker Alert Banner & quick navigation:** surfaces live bridge state, the
  same **Blocker Alert Banner** when a live match or non-`CanContinue` blocker is active, and
  one-click jumps to Fixtures, Manage, Players and Squad.

**Fixtures** is the tenth tab (`Alt+0`), reading the **managed club**'s schedule from the save's
`fixtures` and `player-match-stats` tables:

- **Schedule & filters:** lists upcoming and played matches with date, competition and round
  (named through the competition name map when supplied), opponent, venue, score and W/D/L tag,
  filtered by `All`, `Upcoming` and `Played` chips.
- **Per-player match depth stats:** clicking any played fixture loads its `player-match-stats`
  rows on a worker thread, showing starters and substitutes with position, minutes played,
  entry/exit minutes, goals, assists and match rating.

**Command Palette (`Ctrl+K`).** Pressing `Ctrl+K` anywhere in the window opens a keyboard-driven
launcher overlay (`Escape` closes it) that searches tabs, Settings, loaded players, clubs and
staff from the active snapshot, and registered **Manage** actions. The sidebar's **Search** row, under the career
header, shows the shortcut and opens the same palette on click. On Home, **Reload** reads the
dashboard from the save again; it does not re-import the save, which is what the header's
**Refresh data** does. Staff and Clubs search with one field carrying a search icon and a clear
button, like Players.

## Chat

The **Chat** is a panel docked to the right of any view, in which the user asks questions about
the open career. The window runs no model: it starts the agent the user already has (Claude,
Codex, Gemini through `agy acp --sandbox`, Pi, or a custom ACP command), and the agent reads the
save and the game only through Scoutr's tools ([ADR 0015](adr/0015-chat-through-the-users-own-agent-over-acp.md);
the boundary is in the [architecture](architecture.md#the-chats-boundary)). Login stays with the
agent's own CLI. The transport, fence, proposals, conversation model and the window's session are
in `crates/fm-app/src/chat`; the panel is `app/chat.rs` and `app/render/chat.rs`.

**Pi.** Install the `pi` v1.10.0 executable (`@earendil-works/pi-coding-agent`) on PATH, then
choose **Pi** in the Chat selector or Settings. Scoutr adapts Pi's
[JSONL RPC](https://github.com/earendil-works/pi/blob/v1.10.0/packages/coding-agent/docs/rpc.md);
it does not run the terminal UI or install/update Pi. Set a provider credential (for example
`ANTHROPIC_API_KEY` or `OPENAI_API_KEY`) in the environment from which Scoutr is started,
following [Pi's authentication guide](https://github.com/earendil-works/pi/blob/v1.10.0/packages/coding-agent/docs/cli.md).
Scoutr does not read or persist these keys. A fresh private profile and work directory ignore
existing Pi settings, extensions, project instructions, MCP servers and stored login. Only the
built-in MCP extension loads. It connects to the one Scoutr process with read-only tools, window
fog policy and optional proposals. The model cannot invoke Pi's shell, editor, code-mode or other
tools. Pi streams text and supports model/thinking choices and cancellation. The current thread
stays available in Scoutr's history, but Pi does not resume a previous process or offer Pi's own
slash commands, speed control, or terminal login popups.

**Settings → Chat → Pi → Use local Pi models** (off by default). This is a model
selector, not permission to load the user's agent. On Unix, enabling it reads only
`~/.pi/agent/models.json` and optional `settings.json` (regular files, no links, no
group/world write, at most 1 MiB each). Scoutr never opens the personal `auth.json`,
extension or session directories. Opening Settings or Chat, choosing a model, reloading
the list and granting permission do not start a helper, Pi or a model request.

* The selector lists configured models, **not** a live availability probe. Scoutr's
  explicit local choice wins. Otherwise the first `enabledModels` entry (exact bare
  ID or `cliproxyapi/ID`) supplies the startup choice. If the list is empty, the
  matching `defaultProvider/defaultModel` is used. Missing or unsupported choices
  require manual selection; Scoutr never auto-selects a different enabled model.
  Reasoning comes from the explicit selection, `modelThinkingLevels` or
  `defaultThinkingLevel`, then medium. Non-reasoning models are off. Extended levels
  require the selected model's `thinkingLevelMap`. Models are validated independently:
  an unsupported transport (including Anthropic Messages), per-model destination
  override, ambiguous ID or malformed entry is listed with an exclusion reason, not
  imported. Compatible entries remain available in the same profile. An excluded
  default or saved choice blocks sending until you choose a compatible model. No
  silent model substitution or reinterpretation of an endpoint.
* Only the trusted npm installation of `@earendil-works/pi-coding-agent@1.10.0`
  (the `pi` path resolves to `dist/bundle/cli.js`) and compatible `node` on PATH
  are supported. Only `cliproxyapi` using `openai-responses`, a literal
  `http://127.0.0.1:PORT/v1` base (canonical port excluding 0 and 80), and an
  argument-free `!/absolute/path/to/trusted-helper` are accepted. Use only a
  **trusted executable** that works with just `PATH=/usr/bin:/bin` and no HOME,
  prints the key only to stdout and doesn't log it. Raw keys, shell syntax,
  arguments, custom headers, model endpoint overrides, alternate URLs, shims and
  malformed profiles are blocked. No automatic fallback to isolated login.
* Check the exact helper, provider, model, reasoning and POST destination. Select
  **Authorize this helper and destination for this session** only if you trust both.
  This permits that program to run as your OS user on Pi requests, including tool
  follow-ups. The loopback service receives a credential, your prompt and save
  context; it can forward data and bill you. Scoutr keeps only selection preferences;
  approval is in memory. New conversations, reload, revoke and selection changes
  invalidate it. Each send rechecks both profile files, the executable's identity,
  and the Pi runtime model and level before forwarding a prompt.
* A fresh private agent gets a **single** sanitized model, a fixed authentication
  recipe resolved by Pi, and only the existing policy-pinned Scoutr MCP server.
  Personal settings, shell tools, sessions, plug-ins, proxy credentials and trace
  logs do not transfer. The app-owned Node preload pins the Responses route/model
  and refuses redirects. This is **not** OS sandboxing or binary attestation: the
  user must trust the installed Node, npm Pi, local proxy and helper and keep them
  unchanged during a turn. In-flight requests can't be retracted.
* Offline regression checks: `cargo test --locked -p fm-app` and
  `node --test crates/fm-app/src/chat/pi/transport.test.cjs` (Node 22.19+).
  Synthetic fixtures only, no Pi credentials or provider traffic required.

**Panel and states.** `Ctrl+J` shows or hides the panel in any view, including the focused Chat
composer; it is shown in the header and Command Palette. It is resizable, and its width
and whether it is open are kept in the preferences. The panel is in one of five states:
*starting* (the agent is launching), *ready*, *answering* (a turn is running and can be
cancelled), *no login* and *failed*. In *no login*, which the agent reports as `AuthRequired`
(`-32000`), the panel shows the agent's own login command (for example `codex login`), a button
for each sign-in method the agent offers that needs no terminal (the agent runs it, through
`authenticate`), **I've signed in, try again** and **Choose another agent**. Scoutr never opens a
terminal for it and never sees a credential. *Failed* shows
the error and offers a restart; for Codex, if Scoutr cannot list the user's own MCP servers to
disable them (which runs off the main thread while *starting*), the Chat fails closed with the
reason and what to check rather than starting with an open fence. Every question carries a context block: the save, the managed
club, the in-game date, the active view and the selection. The agent answers in the language the
question is written in and falls back to the window's language (Settings → Language) when that is
unclear, so a question in Portuguese gets a Portuguese answer in an English window.

**Header and selector row.** The header has three icon buttons (conversations, new
conversation, close, each with a tooltip) and a title that ends in an ellipsis when it is too long.
Below it, one row holds the **agent chip** (the agent's logo, its name and a dot over the logo:
green when ready or answering, amber while starting, muted otherwise), then the model, effort and
speed dropdowns, and, right-aligned, two icons with tooltips: a lock (read-only: the agent proposes,
you apply) and an eye (fog of war off or on). The agent's logo and colour come from one function,
`agent_mark` in `app/render/ui.rs`, shared by the chip, the conversation list and Settings.

**Conversations.** Each career has its own list of conversations, opened from the conversations
icon in the header; each row starts with the logo of the agent that holds it.
They are stored in the catalog with the agent's session id and removed with the save.
Resuming one uses `session/load`, which resends the servers, options and mode, and the
replayed history is not shown a second time. A conversation resumes only with the agent that
held it. When the agent cannot load it, the opened conversation stays on screen and readable with
a notice, and a new conversation starts only when there are questions waiting or the user sends
the next one; the old conversation stays untouched in the list.

**Selectors.** The model, the reasoning effort and the speed come from the agent's own
`configOptions`, so each agent shows its own choices. Only options with a list of values are shown;
an on/off option is not yet. `mode` and Codex's `collaboration_mode` are
never shown, because changing them would open the fence.

**Calls.** Scoutr tool calls that follow one another group into one collapsible block ("Consulted
Scoutr · 3") with each call's state (a check, a cross, or a spinner while it runs). A call to any other tool is shown as its own red **Blocked**
line, never inside a group: the agent asked for something outside Scoutr's tools, the request was
refused without asking, or the call ran unasked and the turn was stopped. A permission card
appears only for a Scoutr tool, with the options the agent sends (Allow, Always in this
conversation, Reject). The agent's thinking, plan and answer, which is Markdown, are separate
entries in the same conversation.

**Proposals.** The agent never writes. When it wants a change, it calls the read-only
`chat_propose` tool, and the window shows a card with the summary. The card has a blue accent edge, a lightbulb, the tool's name in monospace and an **Open in Manage**
button. **Open in Manage** opens the
Manage form for that write tool with the arguments filled in; saving it goes through the usual
preview, write gate and confirmation. The card reads the proposal from the call's result, not its
input. A write tool the fog of war hides cannot be proposed.

**The `/` and `@` menus.** `/` lists Scoutr's own commands (squad summary, next opponent, who to
renew, finances), each of which sends a question, and a fixed short list of the agent's commands:
`compact`, `context`, `usage` and `cost`, when the agent offers them. No other agent command is
passed on. `@` searches players, clubs and staff in the catalog and sends the ID with the name.
`Enter` sends and `Shift+Enter` starts a new line; pressing `Enter` while an answer is still
streaming leaves the typed text and pending `@` mentions in the box instead of clearing them. The
send button's tooltip says so. The `@` and `/`
icons under the text insert the character and focus the box. The empty panel lists the four commands
as rows, each with an icon, its label and the `/command` in muted text.

**Composer.** The input, the `@` and `/` buttons, the context meter and a round send button
(a stop button while answering) share one rounded box. "Starting the agent…" and "Answering…" show
small beside the meter.

**Context meter.** The composer shows how much of the agent's context window is used, as `used / size`
tokens from the agent's usage update (for example `38k / 300k`). It is not a cost: neither agent
reports one.

**Home and the palette.** **Home** shows signals the window computes itself from the dashboard,
without the agent: contracts ending within six months, injuries, suspensions and the next match.
**Ask the Chat** opens the Chat with a question already written; the next match also has
**Briefing**, which asks at once. Morale is not a signal yet: the dashboard does not read it. In the
Command Palette (`Ctrl+K`), starting with `?` turns the text into a question to the Chat, asked on
`Enter` or by clicking its row. A player's
profile has **Ask the Chat**, which opens the Chat with the player named as an `@` mention.

**Settings → Chat.** The agent (Claude, Codex, Gemini, Pi or custom, each a card with its logo), the command it runs, the Claude
account (subscription or API key), and whether write proposals are on. With an API key, Claude reads
`ANTHROPIC_API_KEY` from the environment Scoutr starts from; Scoutr never stores the key, and the
setting only says whether it is set. With the subscription, Scoutr removes `ANTHROPIC_API_KEY` from
the environment Claude starts with, so a key exported for something else is not billed instead of
the login. A custom command has no
startup fence, only the client's refusal, and the panel warns about it. The preferences keep the
agent, the custom command, the panel width and whether it is open, proposals on or off, and the
last model and effort chosen for each agent.

## Window internals

**The stack pair is pinned:** `gpui 0.2.2` with `gpui-component 0.5.1`. `gpui-component 0.10`
resolves `gpui` to the `gpui-pre 0.3.12` line, whose types are unrelated to `gpui 0.2.2`, so
the two stated versions cannot compile together; 0.5.1 is the release that names `gpui 0.2.2`
and carries the same virtualized `Table` and `Input`. `gpui 0.2.2` is also the line that reaches
`xattr`, so the vendored patch above is what makes this pair build on Linux.

The virtualized table needs a pixel-tall parent: a percentage height leaves its uniform list
with no viewport until the next layout. The Players, Clubs and Staff tables get theirs measured
rather than guessed: the pane is laid out in the room below the tabs, its region and its content
are read back as they paint, and the difference corrects the next frame's height. Every filter
row, error line, warning banner, wrap at a narrow width and interface scale above the table is
counted that way, so the last rows and the horizontal scrollbar stay inside the window; a window
too short even for the shortest table (140 px) scrolls the pane instead of cutting it off. The
other panes' lists — Compare, Tables, Squad — share the column's height through flex layout
rather than a fixed cap.
