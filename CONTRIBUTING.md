# Contributing

Scoutr is a personal project, developed in the open. Issues and pull requests are welcome; open an
issue first for anything larger than a small fix, so the design can be agreed before the code.

## Before you start

- [`docs/README.md`](docs/README.md) maps every document. [`docs/architecture.md`](docs/architecture.md)
  explains the crates and which backend a feature belongs to.
- [`docs/developing.md`](docs/developing.md) has the build, the environment variables, the save
  roots and the plugin build.
- Use the terms in [`GLOSSARY.md`](GLOSSARY.md), and read the decisions in [`docs/adr/`](docs/adr/).
  A change that conflicts with an ADR should say so and propose what changes.
- Coding agents also read [`AGENTS.md`](AGENTS.md).

## Making a change

- `.github/workflows/ci.yml` is the source of truth for what must pass. Locally:

  ```sh
  cargo fmt --all -- --check
  cargo clippy --locked --workspace --all-targets
  cargo test --locked --workspace
  ```

  The suite needs no game, no save and no display.
- A change to a decoder or the writer needs the differential harness in
  [`docs/verification.md`](docs/verification.md) run against a real save, and the result quoted in
  the pull request.
- A change to the game bridge must be tested live in an isolated session
  ([`docs/game/README.md`](docs/game/README.md#isolated-desktop-for-live-tests)), with the evidence
  in the pull request. Never send the game an event whose payload has not been observed.
- Commit subjects describe what the change does for the user, in the imperative ("Clear a team
  selection slot through MCP"); the body says why and how it was verified.

## What not to commit

No game files, no saves, no screenshots of the game and nothing extracted from the game install.
Test fixtures are synthetic.

By contributing you agree that your contribution is licensed under the MIT licence of this
repository.
