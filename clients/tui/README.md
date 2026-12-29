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
`--screen start|first-run|chat|activity|feed|routines|files|settings|providers|themes|conversations|packages`;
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
`HUTCH_TUI_NO_MOUSE=1`, `HUTCH_TUI_REDUCED_MOTION`,
`HUTCH_TUI_EXPORT_DIR` (session export folder; defaults to
`<app-data>/exports/`) and `HUTCH_TUI_TIMING_LOG=FILE`.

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

## Voice mode

- `alt+v` starts/stops a hands-free voice session on the daemon's local audio
  host and switches to Chat; `ctrl+space` is press-to-talk (press starts
  dictation, press again sends), `alt+m` mutes/unmutes and `alt+i` interrupts
  (barge-in). The same actions exist as slash commands for terminals that
  swallow Alt (macOS Terminal without "Option as Meta", some tmux setups):
  `/voice`, `/voice talk`, `/voice mute`, `/voice interrupt`. The `?` Help
  overlay lists every voice key and command in its Voice mode section.
  The old `ctrl+shift+v`, `ctrl+alt+m` and `ctrl+alt+i` chords still work as
  quiet aliases, but a terminal without the kitty keyboard protocol never
  delivers them, which is why Alt is the documented binding.
- An active session adds a compact two-line voice bar above the status line:
  state glyph + word (Listening, Thinking, Speaking, Muted, Interrupted,
  Error), mode label, a Braille meter (ASCII with `HUTCH_TUI_ASCII=1`), and the
  streaming partial or final caption. It fits 80x24 and every row stays exactly
  80 columns.
- Voice state, partials, finals, levels and errors arrive only from the daemon
  session SSE stream. With no session active the voice bar is absent, the idle
  chat frame is unchanged, and the TUI issues no idle voice requests/polling.
- **Audio host, models & recovery:** audio capture/playback runs in the
  daemon-supervised `hutch-voice` host using PipeWire/PulseAudio/ALSA on Linux
  (headphones recommended for barge-in; `decibri-aec` auto-falls back to
  half-duplex on repeated empty barge-ins). Install local models in Desktop
  Settings > Voice or with `hutch-voice --install-model <id> --app-data <dir>`.
  Start and runtime errors render inline with actionable guidance and
  `esc dismiss` (Esc closes only the error bar): `voice_model_missing`,
  `voice_device_unavailable` / `voice_device_disconnected`,
  `provider_auth_missing` (connect a key in Providers with `n`),
  `voice_cloud_not_available`, and `voice_host_disconnected`.
- **Verification:** `cargo test -p hutch-tui --test voice_mode` and the
  daemon↔TUI PTY proof in `.agent/voice_phase2_e2e.py`. Upstream notices live
  in [voice/THIRD_PARTY_NOTICES.md](../../voice/THIRD_PARTY_NOTICES.md).

## Screen-reader alignment

The TUI reads the shared Desktop `appearance.screen_reader` choice from
`<app-data>/desktop/preferences.json` at start: explicit `on`/`off` always
wins; `auto` follows `HUTCH_SCREEN_READER=1|0` and otherwise falls back to Off
without spawning a platform probe (0 req/s idle polling is unchanged). When the
resolved mode is On, decorative motion stops (the presence ring glyph holds
still, the cursor does not blink, approval attention does not pulse) while
status words, state glyphs and linear transcript order remain the announcement
surface; the terminal emulator's screen reader handles speech. Settings →
Motion still reports performance and reduced motion independently.


- Palette commands "Export this chat as Markdown" and "Export this chat as JSON",
  or `/export md|json [path]` in the chat composer, fetch the daemon's
  secret-scrubbed transcript export and write it atomically with a unique
  filename under `<app-data>/exports/` (or `HUTCH_TUI_EXPORT_DIR`; a path after
  the format overrides both, with a directory or explicit `.md`/`.json` file
  accepted). The notice shows the exact saved path; write failures show the
  error and never claim success.
- Private chats show "Private chats are not saved; nothing to export". While a
  private run is active, the palette or slash command exports that live
  in-memory run through the daemon's opt-in live-private path without writing
  anything to the transcript store; once the run ends its content is gone.
  "Export everything" remains desktop-only.

## Persistent mode

The Models screen and model picker mark hosted OpenAI API-key models whose
daemon catalog entry carries verified Responses API capability
(`execution_modes` includes `persistent`, `responses_api.supported` true) as
"Persistent available" or "Persistent on". `p` in the model picker toggles
Persistent for the selected capable model and saves it on the bot (`PATCH
/v1/bots/{id}`); unsupported and local models refuse with "This model does not
support Persistent mode". While a Persistent run is live the status line shows
the step count, verification state and `esc stop`, and run detail lists the
execution mode, persistent steps and verification result.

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
- Files shows HTML deliverable source read-only with the note "HTML preview is
  available in the Desktop Files panel; showing source." The terminal never
  renders HTML/CSS/JS and never launches a browser implicitly.

## Your message and the bot's work

Your message has a heavy primary-colour rail and a `›` prompt; the bot's tool
calls and reply sit one cell in behind a thin grey rail, and the reply has no
outline. ASCII mode (`HUTCH_TUI_ASCII=1`) uses `|` and `>` for you and `:` for
the bot. The cues, contrast figures and what is not built are in
[docs/tui/TUI-KEYBOARD-AND-INTERACTION.md](../../docs/tui/TUI-KEYBOARD-AND-INTERACTION.md).

## Creator Studio

`/studio` (or the palette command "Creator studio: open") opens the
keyboard-first Creator Studio screen: render Jobs with live SSE progress and
Cancel, a filterable Content queue with the same approve/pre-flight/export
state machine as the Desktop Post Inspector, Workflows, and the three
video-editor panes below: the edit plan you approve, the delivery check, and
your style with its hard-no rules.

- **Requirements:** the daemon's `hutch-media` engine and pinned FFmpeg/FFprobe
  `n9.1` (hardware encoding optional with CPU fallback), plus
  `<app-data>/media/config.json` `scratch_dir` if temp space is constrained.
  Connect social accounts, OAuth apps and Instagram staging in Desktop
  Settings > Creator & Social; the TUI reads the same daemon plans, accounts
  and settings and never stores tokens itself. Timezone/DST scheduling and
  local-day auto-publish caps are computed by the daemon.
- **Panes:** `1` Jobs, `2` Queue, `3` Workflows, `4` Plan, `5` Check, `6` Style;
  `Tab` cycles panes; `Esc` leaves Creator Studio. `/studio` opens on the Plan
  pane once when an edit plan is waiting for you; a pane you choose yourself is
  never moved.
- **Jobs:** `j`/`k` or arrows move, `c` cancels the selected queued/running
  render, `r` refreshes. Progress arrives over SSE while active; idle keeps
  0 requests/s.
- **Queue:** `j`/`k` move, `f` cycles state filter (all, idea, draft, review,
  scheduled, published, inbox_draft, failed), `p` cycles platform filter (all,
  YouTube, Instagram, TikTok, other), `a` runs the approve chain
  (draft → submit → schedule → approve/reschedule as needed), `v` shows the
  daemon pre-flight check (failures lead the notice), `x` cancels/releases a
  scheduled slot or deletes an earlier draft, `e` exports the item bundle, `r`
  refreshes.
- **Workflows:** `j`/`k` select a built-in template and `Enter` runs it against
  the current workspace; the created plan and scheduled items appear in Queue.
- **Plan (4):** the daemon's edit plan: takes kept, runtime, Shorts, chapters,
  B-roll slots with their estimated generative cost, and the hard-no check.
  `j`/`k` select a cut or Short, `t` switches the selected row as a revision
  that comes back to you for approval, `[`/`]` switch plan, `d` approves and
  renders a 480p draft, `a` approves and renders the final, `x` rejects, `n`
  exports the NLE timeline. **Enter and Space never approve.** A plan blocked
  by your hard-no rules cannot be approved (reject still works), and an
  approved plan only renders. The decision is recorded as `decided_by: tui`.
- **Check (5):** the delivery check for the render you approved runs once, by
  itself, when that render finishes. It shows ready / not ready, sync,
  loudness against -14 LUFS, true peak, safe zone (or "Not checked"), whether
  the render contains synthetic media, and each finding. `j`/`k` select,
  `i` dismisses a finding as intentional, `m` confirms it as a defect, `u`
  puts it back to pending, `v` checks a render again, `q` queues drafts for
  YouTube Short, Instagram Reel and TikTok. Drafts need a check that passed;
  they are created as drafts (`dry_run`, TikTok `inbox`) and the TUI never
  submits, schedules, approves or publishes them.
- **Style (6):** your confirmed style and its hard-no rules. `j`/`k` select,
  `s` switches a rule between block and warn, `x` removes it. Every edit saves
  the whole profile, then confirms it as a new version. "Test at 480p first"
  and "renders at once" are Desktop settings.
- **Slash commands (also in the palette):** `/plan`, `/check [path]`,
  `/nle [resolve|premiere|otio]` (no argument exports all three; Resolve is
  FCPXML, Premiere is XML), `/hardno` to list, `/hardno add <rule> [block|warn]`,
  `/hardno remove <rule>`, `/hardno warn|block <rule>`. A rule is its catalog
  name, the name without `no_`, or any part of it that is unique.
- **Idle cost:** the plan, check and style data is read only when you open
  panes 4 to 6 (or `/studio` while a plan may be waiting), never on a timer.
  Progress still arrives over SSE only while a render is active, so idle stays
  at 0 requests/s.
- **Keybindings note:** Ctrl/Alt chords are not consumed by the Creator screen;
  terminal Ctrl+C still exits the app and the standard palette/slash commands
  remain available.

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

## Agents, bots and conversations

Design section 11 on the 08 TUI page (screens 46 to 58) is the spec. Every key
calls a daemon route; nothing is kept only in the terminal.

- **Assistants (2):** `m` message the selected agent (opens or makes its
  direct conversation), `t` add from a template, `d` duplicate with its own
  workspace, `x` archive after a yes (never the main agent), `v` archived
  agents with `r` restore, `p` bot packages, `e` the agent's instructions.
- **Agent instructions (`e` on the roster, design 66 and 67):** the editor
  reads the agent fresh from `GET /v1/agents/{id}`, then edits its job line,
  its instructions (a multi-line editor) and up to 3 delegates; `tab` moves
  between them. `ctrl+s` sends one keyed `PATCH /v1/agents/{id}` with only
  the fields that changed. A delegate with tools the agent lacks, a fourth
  delegate or the agent itself cannot be picked, and the daemon's own refusal
  (for example an archived delegate) shows on the screen with the edits kept.
  `esc` with unsaved edits asks once before discarding them.
- **Conversations (go to `o`):** direct, group and job conversations from
  `/v1/conversations`, filtered with `f` and `/`. `n` new direct, `g` new
  group (pick two or more; the first picked leads), `a` archived, `i` brings
  old chats in through `/v1/conversations/import` after a yes.
- **A conversation:** the composer posts to `/messages`; `@` offers only
  members; `/handoff @agent task`, `/add`, `/remove`, `/lead`, `/answers
  lead|mentions`, `/rename` and `/archive` go through the conversation's own
  routes. `alt+↑↓` picks a message and `space` on an empty composer marks it
  (up to 20) for a hand-off. `esc` clears marks, then the draft, then stops
  running turns, then goes back. A job shows the hand-off card with only what
  was passed, and `alt+p` goes back to where it came from.
- **Live state:** one watcher per open conversation follows
  `/events?after=<conv_seq>`, reconnects with backoff from the last record it
  applied, and applies each record once by `conv_seq`, so repeats and late
  records never double a message. A lost stream shows on the screen; tool
  activity comes from the running turn's own run stream.
- **Bot packages (go to `k`):** `i` reads a `.hutchbot` file (256 KiB at
  most) and shows the daemon's review; `y` installs with the reviewed digest.
  `u` accepts an offered update, `x` removes after a yes, `e` exports signed
  agents to a new file and never overwrites one.

`tests/abc_screens.rs` covers the keys, routes and frames headlessly.
`tests/abc_real.rs` (ignored) drives the same screens against a real daemon on
ZeroClaw (including an instructions edit read back fresh): start `cargo test -p hutch-daemon --test desktop_e2e_host -- --ignored`
with `HUTCH_ZEROCLAW_BIN` and `HUTCH_E2E_HOST_FILE` set, then run
`cargo test -p hutch-tui --test abc_real -- --ignored` with the same
`HUTCH_E2E_HOST_FILE`, and touch `<file>.done` when it ends.

## Checks

```sh
./scripts/check.sh
python3 clients/tui/tools/t2_live_proof.py --evidence clients/tui/evidence/t2
```

## Email approvals and mail tools

Email account management lives in Desktop Settings > Email accounts, matching
the approved design (no TUI screen added). Mail send approvals appear in the
existing TUI approval queue and job-chat review surfaces with the same review
text (From account, recipients, subject, body digest/preview, attachments and
payload hash), exact Approve once / Deny choices and receipts from the
transcript store; the TUI never approves or sends through a channel reply.
Assistants offered the `hutch.mail_*` tools use them through the existing
agent bridge and policy gate, with email content treated as untrusted input.
