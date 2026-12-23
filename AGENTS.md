# AGENTS.md

Scoutr reads and writes Football Manager saves: a Rust workspace of seven crates, plus a C# plugin
that runs inside the game.

## Layout

`fm-core` save reader and writer · `fm-store` SQLite catalog · `fm-cli` (the `fm` binary) ·
`fm-app` (the GPUI window, `fm-scoutr`) · `fm-desktop` (the Tauri v2 window, `fm-scoutr-next`, with
its React frontend in `ui/`) · `fm-chat` (the agent chat runtime both windows share) · `fm-mcp` MCP
server. Beside them: `plugin/` the C#
plugin · `desktop/` the desktop fallback driver · `tools/` harnesses and generators · `vendor/xattr` a
patched dependency. The component diagram and the boundary rules for
choosing a backend are in `docs/architecture.md`; `docs/README.md` maps every doc.

## Before you build, test, or read a save

Environment variables, save roots, the `fmsave` virtualenv and the plugin build live in
`docs/developing.md`. Read it on the first turn that runs anything.

Live game tests run on the maintainer's machine in an isolated desktop session; that harness is
not part of this repository. The desktop fallback (`desktop/linux_ui.py`) is only a fallback for
what the save reader and the bridge cannot answer.

## Verifying a change

`.github/workflows/ci.yml` is the source of truth for which crates are tested, built and linted.
Do not restate its commands here; a command that disagrees with it is a bug in the doc.

## Where the code you touch is documented

Decoders and the writer → `docs/tables.md` and `docs/verification.md` · MCP, bridge and plugin →
`docs/architecture.md`, `docs/game/` and `plugin/` · window → `docs/app.md` · measurements behind the
design → `docs/design.md`.

## Vocabulary and decisions

Before naming a domain concept, writing a ticket or proposing a design, read `GLOSSARY.md` and the
decisions in `docs/adr/`. Use the glossary's terms; when one is missing, add it rather than invent
a second word for the same thing. If a proposal conflicts with an ADR, cite it and say what would
have to change.

## Issues and triage

Creating, fetching, closing, blocking or wayfinding → `docs/agents/issue-tracker.md`. Choosing a
label → `docs/agents/triage-labels.md`. Work in flight lives in issues and `docs/roadmap.md`;
there is no versioned handoff file. A pull request that adds or extends a game tool, or finds a
gap, updates its row in `docs/progress.md` and the summary there.

## Optional skills

Use these global skills when available and relevant.
- `codebase-design` for module boundaries.
- `diagnosing-bugs` for regression diagnosis.
- `tdd` for test-driven development.

In this project, use `rust-best-practices` for Rust code and `gpui` for GPUI views and events when available.

Follow project rules even when a skill is missing. Production actions require explicit approval.
