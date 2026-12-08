# Live test helpers

Run these only against the isolated test game (see
[`docs/game/README.md`](../../docs/game/README.md#isolated-desktop-for-live-tests)).

- `experiment-session.py` opens an experiment save on the nested desktop, runs the probe command,
  and restores the last-saved preferences and any requested language or plugin override on exit.
  Pass `--languages english,portuguese` to run both languages sequentially while reusing the same
  nested Hyprland and Steam instance (restarting only FM 27 with a fresh experiment save per
  language; `FM_EXPERIMENT_LANGUAGE` and `{language}` name the active language). On shutdown it
  closes FM 27 before asking Steam to quit (`steam -shutdown`) and sweeps unmapped orphaned
  `u<uid>-Shm_*` files in `/dev/shm`. Use it for live action proofs.
- `mcp_client.py` provides `McpSession` (one persistent `fm-mcp` stdio process per probe, keeping
  the `translations` cache warm across calls) and `Bridge` / `bridge_request` (short-lived TCP
  requests compatible with FmAgent's single-client bridge).
- `isolated-session.sh` starts the nested Hyprland and Steam inside it, with the BepInEx override
  and the test bridge port, and records the session's variables for the scripts below.
- `mcp-call.sh TOOL [JSON]` calls one `fm-mcp` tool and prints its text. It sources the isolated
  session's variables from `FM_LIVE_ENV`, uses `target/debug/fm-mcp` unless `FM_MCP` names another
  binary, and stops after `FMCALL_TIMEOUT` seconds (90).
- `cold-start.sh --games DIRECTORY --preferences DIRECTORY SAVE` runs the experiment launcher
  and checks that the team-selection panel and lineup can be read. Use `--plugin` to test a
  candidate build.
- `holiday-probe.sh` verifies that the secondary-tab event opens the holiday card and that
  changing the number of days reaches the game's binding. Run it as the command passed to
  `experiment-session.py` with the candidate plugin in both Portuguese and English.
- `bridge.py '{"op":…}'` sends one request straight to the test bridge (port `FM_BRIDGE_PORT`, default 27128), for ops the
  MCP server does not expose.


## Career smoke test

Use a fixture with a pending incoming offer or one that reaches an offer before any other decision.
The runner creates a fresh experiment save per language. The probe advances to the offer, reads it
by inbox message ID, closes the card and verifies that the game wrote the experiment save.

```sh
tools/live/experiment-session.py --languages portuguese,english \
  --games "$FM_LOCAL_GAMES" --preferences "$FM_PREFERENCES" "$FM_OFFER_FIXTURE" \
  -- tools/live/career-smoke.py --days 10
```

Set `FM_MCP` to an absolute path when using a binary built outside the checkout.

### Probing one decision

`decision-probe.py TITLE OPTION` plays on like the offer generator (incoming offers are declined)
until a blocker's title contains TITLE. It answers that decision with the option whose label
contains OPTION, then calls `game_advance` one day at a time (`--after`, 6) and prints
`game_state` around each call, and for a minute after a failure. On 2026-12-08 it answered
"Participar" on "Prazo-limite para transferências é hoje" (#147) and six advances followed with no
error.

```sh
tools/live/experiment-session.py --languages portuguese \
  --games "$FM_LOCAL_GAMES" --preferences "$FM_PREFERENCES" "$FM_SOURCE_SAVE" \
  -- tools/live/decision-probe.py "Prazo-limite" "Participar" --matches 8
```

### Building an offer fixture

When no save has a pending offer, `offer-fixture.py NAME` builds one from a disposable copy. Run
it as the command passed to `experiment-session.py` with a single language. It advances with
press conferences sent to the assistant, plays match days with the instant result, and answers
any decision no game tool handles with a silent option that postpones it, declines it or,
failing both, costs nothing (an injury left to the physio); it never accepts one. Each choice is printed. It stops on the first
`game_trade_offer` blocker, checks that Advance with no answers stops on the same offer, and
writes the career with `game_save_as NAME`, which refuses a name already in use. `--transfer-list
NAME[:PRICE]` and `--loan-list NAME` invite offers first (Portuguese labels), and `--matches`
caps the matches it plays (6).

On 2026-12-08 it wrote "Tiago Ramos - Houston oferta pendente" from "Tiago Ramos - Houston
ofertas (v03)" with `--transfer-list "Lawrence Ennali" --matches 8`: three matches, a few
decisions declined or left to the physio, then the Sporting KC trade, confirmed and saved in the
local games folder. The career smoke test passed on it in Portuguese and English. The game's
simulation is not deterministic, so another run may stop elsewhere.

```sh
tools/live/experiment-session.py --languages portuguese \
  --games "$FM_LOCAL_GAMES" --preferences "$FM_PREFERENCES" "$FM_SOURCE_SAVE" \
  -- tools/live/offer-fixture.py "Offer fixture" --matches 8
```

## Contract bonuses and clauses that ask a further choice

`contract-choice.py PLAYER|auto [bonuses|clauses=TYPE=CHOICE[=AMOUNT]]...` opens a renewal for an
own player (with `auto`, the squad entries named by `PROBE_INDEX`, comma-separated), signs the
promises stage, prints `bonus_types` and `clause_types` with each type's `choices`, adds every
given type through `game_contract_negotiate` with its `choice`, prints the rows and cancels the
negotiation. `TYPE` may be `@choice` (the first available type with a submenu) and `CHOICE` `@N`
(that type's Nth choice), so the same arguments run in any client language; `CONTRACT_ENTRY` names
the player-menu entry that opens the renewal when the default is not found, and `EXPECT_ERRORS=1`
keeps an expected refusal from failing the run. Run it through `experiment-session.py` on a
disposable copy, as above.

## Set-piece pointer gestures

`set-piece-pointer.py [SLOT TO_SLOT]` reads the corner routine, duplicates it when only one
exists, switches routine 1 → 2 → 1 by the toggles, drags `SLOT` onto `TO_SLOT` (default A1 onto
C1) and back, then drags the first movable category onto the next in the priorities and back, and
the first player onto the second and back, all with `apply: true`. Every gesture is a real write
on the experiment copy only. Run it through `experiment-session.py` on a disposable copy, as above.

## MLS transfer entries

`mls-trade-probe.py [PLAYER] [pt|en] [--follow | --control]` needs an MLS career (the fixture
"Tiago Ramos - Houston oferta pendente", default player Duncan McGuire). It runs the report's
trade request ("Pedir para trocar para outras equipas da MLS" / "Offer for trade with other MLS
clubs"), reads the card with `game_trade_offer` and sends it with `action: shop`; then sends the
offer to clubs outside MLS with no club chosen (that entry removes the trade entry, so it goes
second), and sets and reads back the Bolas Paradas fields. `--follow` stops after the trade
request and advances day by day, rejecting the offer already pending, until a new message names
the player; `--control` does the same without the request. Everything is a real write on the
experiment copy only. Run it through `experiment-session.py`, as above.

`mls-replies-probe.py [PLAYER]` sends the same trade request and prints the SpeakTo bindings of
its action, advances until the clubs' "propose trade" messages arrive, waits for the game to
finish processing and tries to open them (`game_trade_offer`, `game_inbox_open_action`, an
Advance preview). It then offers the player to clubs outside MLS and advances up to seven days,
rejecting trades, to catch a cash offer and counter it at twice its fee. Run it through
`experiment-session.py`, as above.

## state-fixtures.py

Plays an experiment career forward. Each time one of these states first appears, it saves a fixture with `game_save_as` under `PREFIX <suffix>`:

- a call-up (`convocatoria`)
- another club's cash offer (`proposta em dinheiro`)
- a job interview (`entrevista`)
- youth intake (`juniores`)
- the transfer window reopening (`janela aberta`)

After each fixture it plays on under `PREFIX caca N`, so autosaves never overwrite a fixture. It answers what blocks the run so the days can pass:

- an offer is rejected
- an interview is declined
- any other decision is answered as `offer-fixture.py` answers it, and printed

Run it through `experiment-session.py`, as in this example:

    env PYTHONPATH=tools/live python3 -u tools/live/state-fixtures.py "Tiago Ramos - Houston" --want cash --steps 200

## loan-in-probe.py

Run it on a save whose transfer window is open. For each target it:

1. Previews a loan with the option to buy ("Valor opcional futuro") set.
2. Sends the loan offer, and reads the transfer activity.
3. Advances a day at a time, and accepts the deal's decisions for the player.
4. Once the player has joined, reads his Actions menu and the dry run of `game_loan_recall`.

With `--save NAME`, it then writes the career as a fixture.
