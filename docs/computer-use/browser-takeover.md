# Browser take-over, hand-back and the live panel

Date: 2026-12-29. Scope: level 0 Hutch browser only (one assistant-owned
headless Chrome with its own profile, pinned `agent-browser` 0.45.1, pinned
ZeroClaw 0.9.0). Desktop control stays not in this version. C1 `1.22.0`.

## 1. Research: how to show the browser safely

The browser is a security boundary: the agent's page is untrusted, the profile
holds that assistant's cookies, and every request already runs through Hutch's
loopback egress proxy. The person must be able to see and, after taking over,
use that same live page without leaving the boundary.

| Option | What was checked | Verdict |
| --- | --- | --- |
| Headed window (`agent-browser --headed`, `AGENT_BROWSER_HEADED`) | `agent-browser` 0.45.1 supports headed mode; Chrome still binds CDP on `127.0.0.1`. Switching a running session from headless to headed relaunches the browser: the probe returned `relaunchedBrowser: true` and the page was `about:blank`. The window title is the page title; no launch flag sets `<Agent> · Hutch`. Headed on a displayless host silently starts Xvfb, and an always-headed window is interactive before the person takes over. | Not chosen: loses the page on switch, needs a real display, exposes input before consent, and cannot honestly carry the design's window-title promise. |
| Screencast over agent-browser's stream | The pinned helper starts a stream server on an OS-chosen `127.0.0.1:<port>` and writes the port to `<socket dir>/<session>.stream` (0700 directory). It sends `frame` (base64 JPEG + viewport metadata), `status`, `url` and `tabs` JSON over WebSocket; it accepts `input_mouse`, `input_keyboard` and `input_insert_text`; browser-origin upgrades require same-origin, server-side clients on loopback need no Origin. Screencast starts when a client attaches and stops when the last client leaves. Measured frame at 640 px quality 50 is small (tens of KB) and static pages send no frames. | **Chosen.** Same page survives take-over, works headless, loopback-only, no stored pictures, and input is gated by the daemon's controller state. |
| Screenshot polling | `agent_browser_screenshot` writes files or image content; slower (one step per frame), still no way for the person to act, and adds an artifact/retention surface. | Not chosen for the live panel or take-over. |

Loopback checks from the real stack (probe with `ss -ltnp`): Chrome's
`--remote-debugging-port=0` listens on `127.0.0.1:<port>`; agent-browser's
stream listens on `127.0.0.1:<port>`; the Unix control socket is in a private
directory. Hutch now also passes `--remote-debugging-address=127.0.0.1`,
disables non-proxied WebRTC (existing), and keeps the proxy loopback-only.
Chrome stays headless; nothing binds a non-loopback interface.

**Socket path limit.** `agent-browser` 0.45.1 refuses a session socket path
over 103 bytes (`Session name '…' is too long. Socket path would be 105 bytes
(max 103)`). A deep app-data folder plus a long assistant id therefore broke
the browser start. `backend::socket_dir` keeps `<app-data>/computer/run` when
it fits, otherwise uses a short private `hutch-b-<hash>` folder under
`XDG_RUNTIME_DIR` (or the temp directory), and the live view uses the same
folder to read `<agent>.stream`.

## 2. How a run waits during a take-over

`Computer` keeps a `Control` per browser: state (`agent_controlled`, `paused`,
`take_over`), lease, last address, a condition variable and SSE watchers.

- `Computer::classify` and `Computer::call` first wait on the condition while
  the person has control or the browser is paused. The wait happens before a
  browser step, not inside one: no agent-browser `STEP_LIMIT` (40 s) or
  `CALL_TIMEOUT` (45 s) runs, the session is not marked `broken`, and the run
  stays `running` (no stalled state).
- Waiting checks the run's liveness every 200 ms and wakes on hand-back,
  resume, stop, or daemon shutdown. Stop/close wakes waiters with
  `409 browser_stopped`; an ended run wakes with `409 run_ended`.
- `takeover`, `handback`, `pause` and `resume` serialize on the browser step
  lock, so a step already in flight finishes first and no step starts while
  the person has control.
- Take-over clears page refs and marks the page taken-over. While the person
  has control, `POST .../input` is accepted; `GET .../live` relays frames.
  Hand-back refreshes the address, clears refs again and marks them changed;
  the agent's waiting or next call returns `409 browser_paused` with "the
  person had control… take computer_snapshot again" unless it is
  `computer_snapshot`, which reads a fresh untrusted page. The agent therefore
  sees the page the person left.
- Idle reaping skips any browser that is paused or taken over. The helper's
  own idle shutdown is disabled (`AGENT_BROWSER_IDLE_TIMEOUT_MS=0`); Hutch's
  reaper closes idle agent-controlled browsers after five minutes and resets
  the timer on hand-back.

## 3. Routes and session states (C1 1.22.0)

| Route | Behaviour |
| --- | --- |
| `GET /v1/computer/sessions` | Adds `state`: `agent_controlled`, `paused` or `take_over`. |
| `POST /v1/computer/sessions/{agent}/takeover` | Moves control to the person. Idempotent while already taken over. 404 `no_browser`; 503 if the browser died. |
| `POST .../handback` | Returns control to the agent. Idempotent while agent controlled; 409 `not_taken_over` from paused. |
| `POST .../pause` / `.../resume` | Pauses/resumes the agent; 409 `person_has_control` during take-over. |
| `POST .../input` | One validated mouse, keyboard or insert-text message; 409 `not_taken_over` unless taken over; 400 `invalid_input` for stream control messages or out-of-range values; bounded 4 KiB. |
| `GET .../live` | SSE while a panel is open: initial `state`, then state changes and `frame`/`status`/`url`/`tabs`. 404 `no_browser`, 503 if the stream is not ready. The last viewer leaving closes the helper connection (unless the person is in control); hand-back closes it when no panel is watching, and a stream failure sends `error` then closes so the panel reconnects. |

Controller changes append an unmapped record to the leased run
(`source: hutch:computer`, `reason: computer.session.state`) with `state`,
`from_state`, `reason` (`start`, `takeover`, `handback`, `pause`, `resume`),
`run_id`, `url` and on hand-back `old_url`/`new_url`/`page_changed`/
`url_changed`. `GET /v1/runs/{run}/screen` renders these as session rows. The
desktop panel opens from the existing run event stream (no polling) and gets
frames from `/live` only while it is mounted.

## 4. Threat model and edge cases

- **Authorization.** Every route is bearer-token C1; the agent bridge offers
  none of them. The webview reaches only `/v1/computer/*` through the Tauri
  allowlist; the helper's stream port is never given to the page or an iframe.
- **Input gating.** Input is refused unless `state == take_over`; the route
  whitelists three message types, copies a fixed field set, drops unknown
  fields (`config`, `command`, etc.), bounds text/coordinates/modifiers and
  rejects other stream commands.
- **Frames.** Headless Chrome frames are relayed only on the authenticated
  SSE while a panel is subscribed; the helper sends frames only on change and
  stops when the last subscriber leaves; nothing is written to disk, logs or
  the model. Secret/password fields are still covered by the existing fill
  refusal and observe wrapper for agent calls; the person's own typing is not
  recorded.
- **Races.** Take-over versus an in-flight step is serialized by the session
  lock; a call waiting while paused then taken over sees the cleared page and
  gets `browser_paused` (except snapshot); stop during a wait wakes all
  waiters; concurrent control requests are idempotent or 409; daemon shutdown
  closes controls, lives and browsers.
- **Repeated/large input.** Take-over/hand-back/pause/resume repeat safely;
  input message > 4 KiB, non-finite/out-of-range coordinates, unknown event
  types and unknown fields are refused or dropped; frame size is capped by
  the helper config (640×400, quality 50, 4 fps max) and the stream reader
  rejects lines over 2 MiB.
- **Missing browser / dead stream.** 404 `no_browser` for control, input and
  live; 503 `live_unavailable` if the helper stream port file is missing or
  the WebSocket cannot connect; a failed address read on hand-back answers 502
  (and ends a broken or exited browser) while leaving control with the person.
- **Private runs / disk.** No frame, input or page text is persisted; the live
  route is loopback-only and the daemon's own token is required. A private-run
  live suppression rule is still not added; frames are never stored (M6's
  approval-picture rule does suppress private-run pictures).

## 5. Surfaces

- **Daemon:** `computer/control.rs` (state, wait, input validation),
  `computer/live.rs` + `computer/ws.rs` (loopback stream client),
  `computer/takeover.rs` (transitions, input, subscriptions),
  `computer/backend.rs::socket_dir`, `channel/computer_live.rs`, updated
  `/v1/computer/sessions` and `/v1/runs/{run}/screen`.
- **Desktop:** chat right rail live panel (`views/computer-panel.js`,
  `computer-panel-bind.js`, `shell-computer-panel.css`): preview with browser
  chrome/address, live state + shape/word, action sentence, action count from
  the run transcript, Stop/Take over/Hand back/Resume, take-over banner
  (Figma AH01/AH04), pointer/keyboard/wheel forwarding only while taken over
  with Esc releasing the keyboard, and a Tauri `computer_watch` SSE bridge.
- **Terminal:** Figma screen 65 as `Screen::ComputerLive`: live line for the
  first open browser, its run's `/screen` rows, open sessions, keys `s` stop,
  `t` take over, `h` hand back, `space`/`p` pause/resume, `r` refresh, `esc`
  back; no picture is drawn in the terminal.
- **Figma (file `lqUxHTLyVIWyqEMw2Fwo1G`, saved version
  `2438514600553153717`):** AH01 `1041:60727` / spec `1041:61065`, AH04
  `1042:61668` / spec `1042:61991`, TUI screen 65 `1054:11926` / spec
  `1055:11513`. Copy, four-column specs (with ACCESSIBILITY cells), TUI 65
  live-line shortcut, refresh key and frame name updated and reviewed;
  screenshots in `.agent/figma-evidence/browser-takeover/`.
- **Stream input probe (pinned agent-browser 0.45.1):** the live stream's
  source and a real WebSocket probe confirmed `input_mouse`,
  `input_insert_text` and `input_keyboard`; a click focused the input,
  Backspace deleted, Tab moved focus and Enter with `text: "\\r"` clicked the
  focused button (the desktop panel now sends that text on Enter); wheel
  scrolled (`[0, 120]`) and right-click fired `contextmenu` once.
  `ss -ltnp` showed the helper stream on `127.0.0.1:39643`, Chrome CDP on
  `127.0.0.1:41661` and the test page on `127.0.0.1:38992`; nothing bound a
  non-loopback interface.

## 6. Verification (run on origin/main 40c0620 + this slice)

- Unit and route tests: `cargo test -p hutch-daemon --lib computer` (45
  passed, includes input validation, wait wake-on-resume/close, socket path
  length, control closed guard); `cargo test -p hutch-daemon --test scheduler
  computer -- --test-threads=1` (13 passed, includes session controls with no
  browser); `node --test clients/desktop/web/tests/*.test.js` (529 passed);
  `node --test clients/mobile/tests/*.mjs` (26 passed); `cargo test -p
  hutch-tui --test t12_computer_live --test t12_computer_approval --test
  t11_computer` (14 passed). `python3 scripts/check_limits.py`,
  `check_versions.py`, `check_deps.py` and `cargo fmt --all -- --check`
  passed. `HUTCH_VAULT_MASTER_KEY=<64 hex> ./scripts/check.sh` ended with
  `ALL CHECKS PASSED` (the headless vault tests need a master key; the
  `computer_approval_policy` fixture also grants `127.0.0.1` to its assistant
  for C1 1.21's per-assistant site gate).
- Real browser (ignored, debug profile, `agent-browser` 0.45.1 SHA
  `02a8212b…`, Chrome for Testing `159.0.8154.6`): `cargo test -p hutch-daemon
  --test computer_takeover_real -- --ignored --test-threads=1` — 2 passed
  (169.06 s): take over clears input gate, `/live` delivers a real frame, an
  agent snapshot blocks during take-over, person input clicks/types via the
  same loopback stream, hand-back wakes the call with "Applied: changed"
  wrapped as untrusted, state records appended; second test covers
  pause/resume waiting and stop waking a call.
- Real engine (ignored, debug profile, pinned ZeroClaw `0.9.0 (6c78ba5)`,
  real agent-browser, Chrome for Testing `159.0.8154.6`): `cargo test -p
  hutch-daemon --test computer_takeover_real_engine -- --ignored
  --test-threads=1` — 1 passed (130.41 s): the scripted model opens and
  snapshots through the real daemon routes; the person takes over, reads a
  live frame, types and clicks, hands back; the run stays `running` while
  waiting, completes, and the transcript contains the changed page;
  `/v1/runs/{run}/screen` shows both controller records.

### Not verified / limits

- Both real suites ran in the debug test profile (not a release build); the
  release workspace was not rebuilt for this receipt.
- Live Tauri window rendering of the panel and the full desktop E2E harness
  were not exercised with a real browser; web view tests and the Rust Tauri
  command tests cover the markup, route allowlist and SSE forwarding.
- The terminal cannot draw frames or forward pointer input; take-over from the
  TUI pauses the agent and the person works in the desktop live panel (the
  screen says so). Desktop-only live interaction is not a phone feature yet.
- Headed Chrome is not used or supported for take-over; a window-title UI is
  intentionally absent.
- No OS-level browser sandbox/namespace beyond the existing loopback proxy,
  WebRTC disable, cleared env and profile isolation; same-user local processes
  remain inside the trust boundary. Private-run live frames are not specially
  suppressed in this slice (frames are still not stored).
