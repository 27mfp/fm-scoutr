# Triage Labels

Five labels, and who may set each. A label says what the issue needs next, not what it is about.

| Label | Meaning | Who may apply or remove it |
|---|---|---|
| `needs-triage` | A maintainer needs to evaluate the issue | Anyone when opening an issue; only a maintainer removes it |
| `needs-info` | The reporter needs to provide more information | Maintainers; the reporter removes it by answering |
| `ready-for-agent` | The issue is specified and ready for an agent | Maintainers only |
| `ready-for-human` | The issue is ready for a human to implement | Maintainers only |
| `wontfix` | The issue is closed as declined | Maintainers only |

An issue carries at most one of `needs-triage`, `needs-info`, `ready-for-agent`,
`ready-for-human`; `wontfix` replaces them on closure. The `wayfinder:*` labels in
[`issue-tracker.md`](issue-tracker.md#wayfinding) are additive and do not change this state.
