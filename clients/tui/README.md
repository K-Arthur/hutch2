# Hutch TUI

The terminal client on the same daemon loopback channel as the desktop app.

## Run

```sh
cargo run -p hutch-tui
```

Attach to an already running channel with `HUTCH_DAEMON_URL` and
`HUTCH_CHANNEL_TOKEN`, or let the TUI launch `hutch-daemon serve` as its child
using the same handshake and app-data selection as the desktop. `HUTCH_APP_DATA`
selects the same app-data folder the daemon and desktop use.

## Screens in T1

- Screen 14 Start: CellLogo, tagline, daemon/workspace/model/spend lines, focused
  composer and key hints; stopped or crashed channels show their own words and a
  focused Start action.
- Screen 15 First run and connect: the four steps against real channel state.
  Provider and workspace writes have no channel route yet, so steps 2 and 3 say
  so; naming the main assistant uses `PATCH /v1/bots/default` only when a
  configured bot exists.
- Screen 01 Main chat: transcript log, streamed text from stored chunk records,
  tool cards in state-glyph / action-icon / word order, the three composer
  states, full and compact status bars, and the T1 keyboard map.

The renderer is Hutch's own cell buffer over crossterm, with the TUI colour
roles from the C5 / TUI-THEMES tables. CellLogo is data: a 17 by 14 mark grid
and a five-letter 5 by 7 wordmark grid with a baseline period.

## Screens in T2

- Screen 02 Approvals moment: parked actions in the stream, the barred form
  for pay/sign/delete/new send, the batched brief, expiry countdowns and the
  store-backed outcome. Keys are letters (`a` approve once, `c` approve class
  when offered, `d` deny, `v` full record, `r` receipts, `esc` leave); Enter
  never decides an approval. `A` approves every pending item in a focused
  batch, `tab` moves between its items.
- Screen 03 Activity and standing rules (`ctrl+g` then `2`): activity from the
  channel's run records and snapshots, standing rules with scope, class, expiry
  and uses left, inline `x` then `y` revoke and `e` edit, and the store-computed
  30-day regret rate.
- Screen 05 Spend overlay (`ctrl+.`): today and per-run spend recomputed from
  run detail `budget.tick` records plus `/v1/policy/caps`, unknown never shown
  as `$0.00`, caps editable in place (`e`).
- Screen 23 Run detail and receipts (`r` from the run or approval): states,
  tool steps, approvals and decisions, and receipts, each traced to its record;
  interrupted and cancelled stay interrupted and cancelled.
- Screen 06 Coding run with diff (`d` from the chat stream): tool cards in state
  order and the record-derived diff block. S1.11's diff artifact is not on this
  build, so the block names that gap and renders only what the run records carry.

## Checks

```sh
./scripts/check.sh
python3 clients/tui/tools/t2_live_proof.py --evidence clients/tui/evidence/t2
```
