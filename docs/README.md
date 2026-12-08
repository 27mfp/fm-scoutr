# Documentation

Every document in the repository, by the job it does. Start at the root
[`README.md`](../README.md) for what Scoutr is and how to install it.

## Understand the system

| File | What is in it |
|---|---|
| [`architecture.md`](architecture.md) | The stack, the rules for choosing a backend, the Chat's boundary, and the failure modes that shaped it |
| [`tables.md`](tables.md) | Every table, its key, and what is decoded from it |
| [`app.md`](app.md) | The window in detail: state, workers, filtering, rendering, the Chat panel |
| [`mcp.md`](mcp.md) | Connecting a client, stdio examples for both protocol versions, tool discovery, fog of war and writes |

## Verify and change the readers

| File | What is in it |
|---|---|
| [`verification.md`](verification.md) | How the readers are checked against the reference, table by table |
| [`developing.md`](developing.md) | Building, testing, every environment variable, where saves live, the plugin build |
| [`install.md`](install.md) | Install and check the FM27 plugin for the desktop app or an MCP client |

## Decide and name things

| File | What is in it |
|---|---|
| [`../GLOSSARY.md`](../GLOSSARY.md) | The vocabulary this repository uses, and the words it avoids |
| [`design.md`](design.md) | The measurements that motivated the design, and the platform workaround |
| [`adr/`](adr/README.md) | One file per accepted decision: context, decision, consequences |

## Plan and track work

| File | What is in it |
|---|---|
| [`roadmap.md`](roadmap.md) | What is done and what is next |
| [`progress.md`](progress.md) | How much of managing a career the agent surface covers, one row per capability, scored |
| [`plans/README.md`](plans/README.md) | The implementation plans, archived once delivered |
| [`agents/issue-tracker.md`](agents/issue-tracker.md) | Tickets, specs, dependencies and wayfinding in GitHub Issues |
| [`agents/triage-labels.md`](agents/triage-labels.md) | The five triage labels and who may apply them |
| [`agents/domain.md`](agents/domain.md) | Where the vocabulary and the decisions live, and the rules for using them |

## Contribute and report

| File | What is in it |
|---|---|
| [`../CONTRIBUTING.md`](../CONTRIBUTING.md) | How to propose a change, what to read first, and the checks it must pass |
| [`../SECURITY.md`](../SECURITY.md) | How to report a vulnerability, and what the tools expose on the network |
| [`../THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md) | Code and assets from other projects, and their licences |

## Tool notes

These stay beside the code they describe, because they change with it:

| File | What is in it |
|---|---|
| [`game/README.md`](game/README.md) | The live game: bridge, desktop fallback and isolated live tests |
| [`game/API-MAP.md`](game/API-MAP.md) | Managed members, names and offsets resolved from IL2CPP metadata |
| [`game/BEPINEX-NOTES.md`](game/BEPINEX-NOTES.md) | Upstream `MadDogFG/fm27-assistant-mcp` architecture notes on BepInEx 6 / IL2CPP |
| [`game/injection-spike.md`](game/injection-spike.md) | The retired DLL injection spike, and why it was retired (ADR 0008) |
| [`../plugin/README.md`](../plugin/README.md) | The FmAgent plugin: bridge ops and what was observed live |
| [`game/INBOX-PLAN.md`](game/INBOX-PLAN.md) | What the inbox exposes in-process, and what is native-only |
| [`tools/live/`](../tools/live/README.md) | Launch isolated live tests and exercise the bridge and MCP server |
| [`tools/lang/`](../tools/lang/README.md) | Capture labels and regenerate label IDs |
| [`tools/rea/`](../tools/rea/README.md) | Query the game's IL2CPP metadata |
