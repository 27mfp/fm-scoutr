---
status: accepted
date: 2026-12-06
---

# 0014: Simulate matches by default and defer live match-engine UI controls

## Context

`fm-mcp` already plays matches hands-free through the team selection screen's instant result
(`game_match_play`) and covers the match-day tools needed around a fixture (`game_team_talk`,
`game_press_conference`, `game_match_sub`, `game_match_tactics`, `game_match_shout`,
`game_match_stats_read`, and `save_match_depth_read`).

Mapping the remaining live match-engine UI controls — pause and speed toggles, highlights mode
selection, in-match team/player/opposition instruction tweaks, and individual touchline shouts —
carries a high UI-fragility cost across match screens and timing windows, and is unnecessary when
an agent simulates matches by default.

## Decision

Standard career play through `fm-mcp` simulates matches via instant result (`game_match_play`).
Further live match-engine UI controls are explicitly deferred and out of scope until requested.
The `game_match_*` tools already implemented remain supported as-is.

## Consequences

- Development and live verification focus on club management outside live matches — pre-game career
  setup, recruitment, tactics and set pieces, squad management, training, medical, and club/staff
  operations — together with end-to-end save dogfooding.
- `docs/progress.md` and `docs/roadmap.md` track remaining live match-engine UI controls as
  intentionally deferred rather than missing gaps.
- Existing match-day tools (`game_match_play`, `game_match_sub`, `game_match_tactics`,
  `game_match_shout`, `game_match_stats_read`, `game_team_talk`, `game_press_conference`) stay
  available for callers that explicitly enter a live match, without expanding the live match UI
  surface further.
