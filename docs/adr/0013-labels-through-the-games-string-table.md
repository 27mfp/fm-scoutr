---
status: accepted
---

# Game flows match labels through the game's string table, not one language

## Context

The game flows (ADR 0011) find what to press by the text the game shows. They were written against
a Portuguese client, with English added at some sites. In any other language the tools fail.
In English, 8 of the 44 read tools failed (live 2026-12-03): the club profile tab, the youth tab,
the fixtures entry, the job market entry and the player database tab were all matched by their
Portuguese words.

The game draws most labels from its own string table:
- `SI.Translation.TranslationManager.Translate(id)` gives an id's text in the current language.
- The table holds about 46,000 ids from 1 to 46692.
- An id keeps its meaning across languages. 4,144 of 4,185 elements captured in both Portuguese
  and English carried the same id; the rest had moved position.
- The game's `ShowIDs` switch draws each such label as `id:text`, which shows which id an element
  uses.

A text maps to many ids, and the ids do not always agree in other languages:
- "Visão Geral" has 130 ids.
- "Confirmar" is "Confirm", "Acknowledge" or "Confirm selection" in English.
- "Ok" is also "Razoável".

So a label cannot be resolved by looking its text up in the table.

Some text the tools read carries no id: role and mentality names, action names on cards, and news
headlines. The game builds these from game data.

## Decision

A flow keeps naming a label by its Portuguese (and, where present, English) literal. The literal
is a key into the label ids, not a locator: it is the **label id** that ADR 0012 (item 3) accepts
as identity when name, type, USS class or panel cannot tell controls apart. Moving a flow further
up ADR 0012's order, to events, bindings and structure, is #50.

`tools/lang/label_ids.py` generates `crates/fm-mcp/src/game/label_ids.rs`, which maps each literal
to the ids that are safe to use for it:
- an id captured on a real element (with `ShowIDs` on) whose text in a dumped language is the
  literal; or
- the literal's ids from the table, when all of them have one meaning in every dumped language.

At run time, `labels::localized` adds to each literal what its ids read in the client's current
language. Those strings come from the bridge's `translations` op, are cached for a minute, and
have their `ShowIDs` prefix and gender-agreement markers removed. `matches_any`, `nav_entry`,
`shown_labelled` and `contains_label` all match through it.

A literal with no safe id, or a bridge without the op, falls back to the literal's own text, so a
Portuguese client behaves exactly as before.

Text without an id is not matched by its words in any new code. A flow anchors it instead by:
- element names;
- USS classes such as `si-visible-primary`;
- position in a known structure; or
- a value read from the bindings.

The remaining word-matched sites are listed in `docs/game/README.md` ("Labels in any language").

## Consequences

- A literal that is not a key into `label_ids.rs` stays a defect under ADR 0012. `label_ids.py`
  reports the keys without a safe id, and those sites are the first to migrate.
- A new tool can be written against the Portuguese client. The table is regenerated after the
  capture (`tools/lang/README.md`), and the tool then works in any language whose ids were
  captured.
- `translations` is a new primitive in the spirit of ADR 0011. It carries no football meaning: it
  reads the game's string table.
- A label seen only in a write path (a dialog, a menu that only opens mid-flow) gets an id only
  once a capture has passed through it. Until then it matches as before, in Portuguese and English
  only.
- Parsing numbers, money and dates stays language-dependent where the game formats them for the
  locale ("23,5m € p/s" against "€23.5K p/w"). Those parsers must accept every format they meet.
