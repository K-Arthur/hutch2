# Hutch TUI

The terminal client on the same daemon loopback channel as the desktop app.

Step by step, including running the TUI and the desktop app together on one
daemon, stopping, data locations and troubleshooting:
[docs/running-hutch.md](../../docs/running-hutch.md).

## Run

Prerequisites: Rust 1.96 (`rust-toolchain.toml`), a UTF-8 terminal of at least
80x24 cells, and on Linux `secret-tool` plus an unlocked Secret Service (or
`HUTCH_CREDENTIAL_STORE=file`). Install the pinned ZeroClaw engine once with
`cargo run -p hutch-daemon -- install --source "$(command -v zeroclaw)"`.
Then build the daemon in the same profile and start the TUI:

```sh
cargo build -p hutch-daemon
cargo run -p hutch-tui
```

The TUI first looks for a daemon already serving the app-data folder (another
terminal's, or one started with `hutch-daemon serve`) and attaches to it. If
there is none it finds `hutch-daemon` via `HUTCH_DAEMON_BIN`, beside its own
executable, or on `PATH`, and starts `hutch-daemon serve --port 0` with its
output in `<app-data>/logs/daemon.log` and in a process group of its own, so that
another terminal can attach to it and it survives this terminal. The token is the
one in `<app-data>/state/channel-token`. A daemon this TUI started stops when it
quits unless another terminal is using it; a daemon it attached to is never
stopped. The client side is the `hutch-attach` crate (`clients/attach`), shared
with the desktop app. Daemon startup errors are captured into the connection
error instead of a generic spawn failure. To use a daemon you name, set
`HUTCH_DAEMON_URL`; the token is `HUTCH_CHANNEL_TOKEN` if set, else the token file
in `HUTCH_APP_DATA`:

```sh
HUTCH_DAEMON_URL=http://127.0.0.1:8787 cargo run -p hutch-tui
```

Flags: `--app-data PATH` and
`--screen start|first-run|chat|activity|feed|routines|files|settings|providers|themes`;
`cargo run -p hutch-tui -- --help` prints them. `HUTCH_APP_DATA` selects the
same app-data folder the daemon and desktop use. Provider keys use the OS
keychain by default; on headless Linux set `HUTCH_CREDENTIAL_STORE=file` to use
the 0600 file under `<app-data>/secrets/credentials.json`. Connect a key with
`a` (API key) or `b` (plan key for OpenCode Go / Command Code; posted to
`/v1/setup/subscriptions/{id}/key`); the daemon validates it with a real test
call. On the Providers screen, `n` opens the add-or-replace key overlay for the
selected hosted provider (or OpenRouter when the selection is local), tests
the key with the daemon, and stores it in the OS keychain; `t` tests and `x`
removes the selected key. ZDR stays desktop-only.

### Environment and troubleshooting

Environment: `HUTCH_APP_DATA`, `HUTCH_DAEMON_URL`, `HUTCH_CHANNEL_TOKEN`,
`HUTCH_DAEMON_BIN`, `HUTCH_ZEROCLAW_BIN` (passed to the daemon as `--source`
when no engine is installed), `HUTCH_CREDENTIAL_STORE=file`,
`HUTCH_KEYCHAIN_SERVICE`, `HUTCH_TUI_ASCII=1` (ASCII glyph fallback),
`HUTCH_TUI_NO_MOUSE=1`, `HUTCH_TUI_REDUCED_MOTION` and
`HUTCH_TUI_TIMING_LOG=FILE`.

- **`unauthorized (401)` after attaching:** `HUTCH_CHANNEL_TOKEN` is set to the
  wrong token and wins over `<app-data>/state/channel-token`. Unset it, or export
  the right one (see
  [docs/running-hutch.md](../../docs/running-hutch.md#5-both-apps-on-one-daemon)).
- **`no_channel_token`:** `HUTCH_DAEMON_URL` is set but there is neither
  `HUTCH_CHANNEL_TOKEN` nor a token file in the app-data folder the TUI is using.
- **Files or other screens look empty while attached:** the TUI reads some of
  the data folder directly, so use the same `HUTCH_APP_DATA` as the daemon.
- **Channel not connected / spawn failed:** set `HUTCH_DAEMON_BIN` or build
  `hutch-daemon` in the same Cargo profile; to use a daemon you name, set
  `HUTCH_DAEMON_URL` (and `HUTCH_CHANNEL_TOKEN` unless the token file is in the
  app-data folder). The daemon's own output is in `<app-data>/logs/daemon.log`.
- **`keychain_unavailable`:** install `secret-tool` and unlock the Secret
  Service, or set `HUTCH_CREDENTIAL_STORE=file`.
- **Terminal size or glyph issues:** below 80x24 the TUI shows a minimum-size
  notice; set `HUTCH_TUI_ASCII=1` when the terminal lacks the glyph set and
  `HUTCH_TUI_NO_MOUSE=1` to turn off mouse capture.

## Screens in T1

- Screen 14 Start: CellLogo, tagline, daemon/workspace/model/spend lines, focused
  composer and key hints; stopped or crashed channels show their own words and a
  focused Start action.
- Screen 15 First run and connect: the four steps against real channel state:
  `POST /v1/setup/provider/key` (or `/v1/setup/subscriptions/{id}/key` for plan
  keys), `POST /v1/setup/provider/local`, `POST /v1/setup/workspace`, and
  `POST /v1/setup/bot`; naming the main assistant uses `PATCH /v1/bots/default`
  when a configured bot exists.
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
  order and the record-derived diff block. The daemon serves the S1.11 diff
  artifact at `GET /v1/coding/runs/{id}/diff`, but this TUI build still renders
  only what the run records carry and names that gap.

## T6 follow-up: tabs, composer and scrolling

- Open public chats appear as a session tab strip on the main chat when more
  than one is open, with pending (`◐`), working (`●`), failed and unseen
  activity markers. `ctrl+tab` / `ctrl+shift+tab`, `alt+down` / `alt+up`
  (and the `ctrl+alt` aliases), `alt+1..9`, `ctrl+shift+w` and `ctrl+alt+t`
  switch, close and reopen tabs. Open tabs persist in `tui-preferences.json`;
  private chats and their titles never enter tabs or preferences. The Main
  chat tab is pinned.
- The chat and private composers are fixed to the bottom of their panes and
  never scroll with the transcript. Their height is one line minimum, four
  normally, eight expanded, capped at `max(6, floor(height / 3))` rows so a
  grown composer cannot crowd out the transcript. Text taller than the box
  shows a tail window around the cursor (with a leading ellipsis) and the
  composer supports cursor movement, word movement, Delete, Home/End and
  Ctrl+W/Backspace/Delete word editing.
- Transcript scrolling is independent from composer focus: PageUp/PageDown
  and the mouse wheel scroll the stream while the composer remains focused,
  the new-below count is maintained without losing the composer, private
  long messages scroll line by line inside their focused panel, and mouse
  clicks use the rendered composer/transcript geometry rather than a fixed
  row guess.
- Runtime screens draw only live daemon and store records; no fixture or demo
  data remains in `clients/tui/src`. Proof harnesses under `clients/tui/tools/`
  and unit/integration test support alone build temporary app-data fixtures.
  Known shipped stubs are explicit notices, not silent fallbacks: Feed `l`/`r`/`m`
  report no plan/reminder/stopped-showing route or store in this build; routine
  creation (`n` on Routines) is not in this build while pause/resume is wired to
  `PATCH /v1/bots/{id}`; Settings rows for notifications, sync and
  desktop-shared export/delete/motion report unavailable or desktop-only; ZDR is
  desktop-only. Feed instructions are daemon-owned (`/v1/feed/instructions`) with
  version restore, Search includes Files, Providers `n` adds or replaces a key
  through the daemon, private chat `ctrl+m` picks the provider and model, and
  `ctrl+shift+e` (or the palette) opens engine start/stop/restart and diagnostics.
  The coding diff panel renders recorded tool data and names the gap when no diff
  artifact is present.
- Bot and setup payloads with `"zdr": null` (the daemon's unset value) parse as
  ZDR off, so `/v1/setup` and `/v1/bots/default` no longer fail with an
  invalid-payload error on first paint.

## Surface parity completion (Dec 23, 2026)

- Feed instructions are edited in the TUI editor (`e` on Feed: content, label,
  earlier versions; `ctrl+s` saves through `PUT /v1/feed/instructions` and
  restoring a version uses `/v1/feed/instructions/restore`).
- Routines pause and resume their assistant through `PATCH /v1/bots/{id}`
  (`p`); a paused assistant starts nothing on its own and shows the paused time.
- Providers `n` adds or replaces an API or plan key through the daemon, masking
  the key on screen and cycling providers with tab; `t`, `x` and `r` test,
  remove and reload.
- Private chat `ctrl+m` picks a provider and model from live metadata and shows
  the cloud warning before send; private SSE state changes refresh pending
  approvals without idle polling.
- `ctrl+shift+e` (or the palette command "Engine controls and diagnostics")
  opens engine start, stop, restart, refresh and failed-engine diagnostics with
  the log path and tail.
- The Feed instructions editor draws its cursor and scrolls sideways with it.
  `esc` with unsaved text asks first (`esc` again discards, any other key
  withdraws the question), and restoring an earlier version over unsaved text
  asks before replacing it (`r` again restores).
- The provider key overlay sends one test per `enter`; a key the daemon
  stores but cannot connect shows the reason in the overlay, and the overlay
  never stays on "connecting".
- The Engine overlay always offers a next step: Start when the engine is
  stopped or crashed, Stop and Restart when it is running, starting,
  unreachable or crashed. A dead engine process is normally restarted by the
  daemon itself within about a second.
- Search includes Files beside chats, bots, runs and memory; Enter on a file
  hit opens that file even if the Files list changed since the search, and
  says so when the file is gone. Feed, Routines,
  Assistants, Files, Activity, Settings, Providers, History and the private
  chat all render cleanly from 80x24 through ultrawide.

## Your message and the bot's work

Your message has a heavy primary-colour rail and a `›` prompt; the bot's tool
calls and reply sit one cell in behind a thin grey rail, and the reply has no
outline. ASCII mode (`HUTCH_TUI_ASCII=1`) uses `|` and `>` for you and `:` for
the bot. The cues, contrast figures and what is not built are in
[docs/tui/TUI-KEYBOARD-AND-INTERACTION.md](../../docs/tui/TUI-KEYBOARD-AND-INTERACTION.md).

## Frame cost and streaming

- The first frame paints immediately after the channel connects, without a
  synchronous prefetch. One `RefreshAll` worker command loads state
  asynchronously, and the first-run screen follows the first setup hydration.
  The worker blocks on its command channel with no idle polling: refresh runs
  on startup, user/screen actions, run completion and terminal `FocusGained`
  events. Active run SSE streams reconnect with the last `run_seq` cursor while
  the run is live, and focus/actions re-read daemon status so a restarted
  channel is picked up without reverting to a poll loop.
- The transcript timeline is built incrementally and cached; streamed text
  records coalesce in 120 ms chunks in the default mode (the same chunking
  performance mode uses), and bursts apply as one batch before the next frame.
- Rendering builds only the visible transcript blocks and bounds huge block
  wrapping to the screen budget. Approval cards, chats, History rows and
  per-run cost/pending-question metadata are cached off their inputs, and
  motion ticks only dirty the screen when a visible glyph or cursor changes.
- `clients/tui/tests/t7_perf_frames.rs` holds the headless flat-cost, burst,
  per-record and parked-motion proofs; see
  `clients/tui/PERF-TUI-FRAMES-STATE-BACK.md` for the design and residuals.

## Checks

```sh
./scripts/check.sh
python3 clients/tui/tools/t2_live_proof.py --evidence clients/tui/evidence/t2
```
