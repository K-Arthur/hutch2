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

## Checks

```sh
./scripts/check.sh
```
