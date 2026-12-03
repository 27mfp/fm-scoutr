---
status: accepted
---

# Find game controls by identity, never by display text

## Context

The `game_*` flows find most controls by element name, type or panel (`ClubVisionCard`,
`SecondaryNavigationBarTabs`). But tabs, menu entries and dialog buttons are often found by the
words the game prints on them ("Calendário", "Dinâmica", "Sim", "Confirmar"). Those words come
from the game's language setting. The same career in English ("Schedule", "Dynamics", "Yes") breaks
every such step. Lists like `["Dinâmica", "Dynamics"]` only cover the languages someone has typed
in, and they break again when Sports Interactive renames a label.

MCPFM, an independent bridge for the same game, reads data through the game's bindings and sends
the game's own events by id. Its authors run the game in French and say other languages "should
work, but they haven't been tested": nothing in their lookups depends on the language. Our plugin already has the same primitives (`send_event`, the
bindings-tree reads, the event log, ADR 0011).

## Decision

A **locator** in Rust source names what a control *is*, never what it *says*. In order of
preference:

1. A **binding path** read, or a **game event** sent by id, so no control is touched at all.
2. An element's **name**, **type**, **USS class** or **panel**, or its **index** inside a named
   container (the third tab of `SecondaryNavigationBarTabs`). Matching by USS class needs the
   plugin support added in #49.
3. A **label id**: the id in the game's string table that the control's text is drawn from. It is
   the same in every language, and `TranslationManager.Translate(id)` gives its text in the
   client's current language (ADR 0013, #56). The flow names it by its Portuguese label, which is
   a key into the generated `label_ids.rs`, and matches the label in whatever language the client
   runs. Use it only when 1 and 2 cannot tell the control apart, as for many `SIText` tabs and
   menu entries.

A literal display string in a flow's source is a defect, whether it stands alone or sits in a
list of translations. The one exception is a key into the label ids: it resolves through the
string table, and with no id behind it the flow matches only in the languages written in the
source, which is the defect this ADR names.

**Caller-supplied labels are allowed.** A tool may take a label (an inbox option, a team-talk
statement, a menu entry) that the caller read from the game in the same session, through a tool
that listed them. That label is data the game produced, not a string the source assumed. An index
or key from the same listing is preferred when the listing offers one.

## Consequences

- The acceptance test for a flow is a run with the game set to **English**, in the isolated
  session (`docs/game/README.md`). A flow passes when its live proof holds in both Portuguese and
  English without a source change.
- Flows move one module at a time, after the pull requests open against `crates/fm-mcp/src/game/`
  land, so the migration does not collide with them.
- `tools/lang/label_ids.py` reports the label keys that have no safe id yet. A flow whose labels
  all have ids already passes the English run; the migration then moves each label to 1 or 2
  where it can.
- Where no name, class or index tells a control apart (some `SIText` tabs carry only text), the
  first step is to look for the event its press sends (`game_event_log`) or the binding it reads.
  A flow that still needs a click on such a control keeps an index inside a named container, and
  the module records why.
- Display text still appears in **read** results: a tool returns what the game shows. Only
  *finding* a control by its text is banned.
