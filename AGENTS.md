# AGENTS.md

Scoutr reads and writes Football Manager saves: a Rust workspace of five crates, plus a C# plugin
that runs inside the game.

## Layout

`fm-core` save reader and writer · `fm-store` SQLite catalog · `fm-cli` (the `fm` binary) ·
`fm-app` (the GPUI window, `fm-scoutr`) · `fm-mcp` MCP server. Beside them: `plugin/` the C#
plugin · `desktop/` the desktop fallback driver · `tools/` harnesses, generators and live-test
scripts · `vendor/xattr` a patched dependency. The component diagram and the boundary rules for
choosing a backend are in `docs/architecture.md`; `docs/README.md` maps every doc.

## Before you build, test, or read a save

Environment variables, save roots, the `fmsave` virtualenv and the plugin build live in
`docs/developing.md`. Read it on the first turn that runs anything.

Live game tests must use an isolated desktop session at 1920×1080 fullscreen. Read
[the live test rules](docs/game/README.md#isolated-desktop-for-live-tests)
before launching the game or using the desktop fallback.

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
