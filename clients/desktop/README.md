# Desktop app

S2.1's design-system frontend (C5 tokens regenerated from the finished Figma
file, the reusable Web Components, the gallery, and the design-gate evidence)
and S2.2's Tauri shell around it: the window, hash routing, navigation, screens
and the live daemon status indicator.

## Run the shell

For a step-by-step run of the desktop app on its own, attached to a daemon you
started, or alongside the terminal app on one daemon, see
[docs/running-hutch.md](../../docs/running-hutch.md). The notes below are the
reference.

Prerequisites: Rust 1.96 (pinned by `rust-toolchain.toml`), a display for the
Tauri webview, `curl`, `openssl`, a pinned ZeroClaw engine, and on Linux
`secret-tool` plus an unlocked Secret Service (or `HUTCH_CREDENTIAL_STORE=file`).
Build the daemon and practice engine alongside the desktop shell so the app can
spawn them, install the pinned ZeroClaw engine once, then run:

```sh
cargo build --release -p hutch-daemon -p hutch-desktop --bins
cargo run -p hutch-daemon --release -- install --source "$(command -v zeroclaw)"
cargo run -p hutch-desktop --bin hutch-desktop --release
# or with isolated state:
HUTCH_APP_DATA=/tmp/hutch-dev cargo run -p hutch-desktop --bin hutch-desktop --release
```

The `--bins` build produces `hutch-daemon`, `hutch-desktop` and
`hutch-practice-acp` under `target/release/`. `hutch-desktop` searches beside
its own executable, the workspace `target/release` and `target/debug` folders,
`PATH`, and `HUTCH_DAEMON_BIN` for `hutch-daemon`; `hutch-practice-acp` is found
beside the executable or in the workspace target folders (rebuild it with
`cargo build -p hutch-desktop --bin hutch-practice-acp` if it is missing). On
headless Linux without a Secret Service, set `HUTCH_CREDENTIAL_STORE=file` so
the desktop and daemon share the 0600 secret file under
`<app-data>/secrets/credentials.json`.

The shell attaches over loopback HTTP, with the bearer token, to the daemon that
is already serving the data folder (a terminal app's, say), or starts
`hutch-daemon serve --port 0` for the folder when there is none. It uses the
folder's shared token, `<app-data>/state/channel-token` (mode `0600`), so a
terminal app can attach to the same daemon, and the daemon's output goes to
`<app-data>/logs/daemon.log`. Closing the window stops a daemon the shell
started, unless another client is using it; one it attached to, or one at
`HUTCH_DAEMON_URL`, is never stopped by it. The daemon starts the installed pinned engine
before it reports listening, so a complete profile reaches a running engine on
cold launch. The desktop bundle declares the icon set in `src-tauri/icons/` (see
[Bundles and icons](#bundles-and-icons)) and enables the GTK
app id (`com.hutch.desktop`) so Wayland compositors associate the window with
Hutch's desktop entry and icon. Setting `HUTCH_DAEMON_URL` attaches to an
already running service, using `HUTCH_CHANNEL_TOKEN` or
`<app-data>/state/channel-token` when no token env var is set:

```sh
HUTCH_DAEMON_URL=http://127.0.0.1:8787 \
HUTCH_CHANNEL_TOKEN="$(cat ~/.local/share/hutch/state/channel-token)" \
cargo run -p hutch-desktop --bin hutch-desktop --release
```

Connection state is explicit: `daemon_status` reports `connection` as
`connecting`, `connected`, `disconnected` or `error`. The UI shows a global
banner with a Retry control for the non-connected states and never reads the
on-disk supervisor state file as a fallback (`--status-json` remains the
diagnostic adapter). Setup, provider keys, provider login and workspace calls
use the live daemon's `/v1/setup/*` routes (including
`GET /v1/setup/options`), and ChatGPT sign-in starts/cancels the daemon's real
PKCE attempt (callback on `127.0.0.1:1455` or a free loopback port). Set
`HUTCH_NO_BROWSER=1` in tests to keep the browser launch closed while still
exposing the authorize URL. Desktop Settings > Connections manages hosted keys
(test/remove/replace), plan keys (OpenCode Go, Command Code) and the ChatGPT
sign-in/sign-out surface.

### Flags, environment and troubleshooting

Flags: `--app-data PATH`, `--status-json [--app-data PATH]`,
`--search-json QUERY`, `--selftest NAME [--expect-daemon-state STATE]`,
`--version`, `--help`. `--help` prints the same flag and environment summary.

Environment: `HUTCH_APP_DATA` (app-data folder; default follows
`$XDG_DATA_HOME/hutch` or `~/.local/share/hutch` on Linux),
`HUTCH_DAEMON_URL`, `HUTCH_CHANNEL_TOKEN`, `HUTCH_NO_DAEMON_SPAWN=1` (skip the
startup spawn until Retry/settings need the service), `HUTCH_DAEMON_BIN`,
`HUTCH_ZEROCLAW_BIN` (passed to the daemon as `--source` when no engine is
installed), `HUTCH_CREDENTIAL_STORE=file`, `HUTCH_KEYCHAIN_SERVICE`,
`HUTCH_DEFAULT_WORKSPACE`, `HUTCH_PROVIDER`, `HUTCH_MODEL`,
`HUTCH_INITIAL_ROUTE`, `HUTCH_NO_BROWSER=1`. Harness variables:
`HUTCH_SHELL_LOG`, `HUTCH_SHELL_EXIT_AFTER_FRAME_MS`,
`HUTCH_SHELL_SELFTEST_VISIBLE`, `HUTCH_SELFTEST_SHOT_DIR`, `HUTCH_EXPORT_ROOT`,
`HUTCH_SCREEN_READER=1|0` (overrides Auto screen-reader detection only).

- **Disconnected or error banner:** build `hutch-daemon` or set
  `HUTCH_DAEMON_BIN`; for attach check `HUTCH_DAEMON_URL` and the token (a 401
  means it does not match `<app-data>/state/channel-token`). Retry re-runs the
  connection attempt.
- **`keychain_unavailable` or a missing key:** install `secret-tool` and unlock
  the Secret Service on Linux, or set `HUTCH_CREDENTIAL_STORE=file` for both
  desktop and daemon. Settings shows the key reference and whether it is
  present.
- **Practice onboarding cannot find its engine:** rebuild
  `hutch-practice-acp` with `cargo build -p hutch-desktop --bin hutch-practice-acp`
  (or `--bins` as above). The source falls back to an error rather than the
  desktop executable.
- **Engine will not start:** install the pinned engine with
  `cargo run -p hutch-daemon --release -- install --source PATH` and read
  `<app-data>/logs/zeroclaw.log` (or `hutch-daemon logs`).

The shell loads `web/shell.html`. All views (chats, Activity, Feed, Files,
Assistants, Routines, Memory, Spend, standing rules and Settings) read from the
live daemon channel (`/v1/*` routes) and the local stores; see "GUI completion"
below. The design gallery is reachable from the topbar menu or `#/gallery`, and
remains a static page at `web/index.html`.

## Run the gallery

```sh
python3 -m http.server 8765 --directory clients/desktop/web
# open http://127.0.0.1:8765/
```

Views: `?view=colors`, `type`, `scales`, `components`, `controls`, `chat`,
`cards`, `avatars`, `accessibility`, `gate`, or the default `all`.
Modes: `?mode=dark`, `light` or `both`. Add `&reduce=1` for reduced motion.

The gallery is a static frontend. It has no npm project, no build step and no
runtime font service; Geist and Geist Mono are bundled under `assets/fonts/`
with the SIL OFL licence and provenance.

## Regenerate the tokens

1. In the Figma desktop app, import
   `clients/desktop/design/figma-plugin/manifest.json` as a development plugin
   (Plugins → Development → Import plugin from manifest). Run it on
   **Hutch — Design Foundation**; run it from **02 Desktop app** if you also want
   the component inventory. Download the JSON and save it as
   `clients/desktop/design/figma-export.json`.
2. Run:

   ```sh
   python3 clients/desktop/tools/generate_tokens.py
   ```

The generator reads the explicit role mapping in `design/token-mapping.json`
and the accessibility requirements in `design/accessibility-spec.json`. It
writes the marked generated files under `web/src/tokens/`, `tokens.json`, and the
C5 diff at `design/evidence/token-diff.md`. Never edit a generated file by hand;
change the Figma file and re-run.

The exporter also includes the avatar and icon SVG maps in the JSON. The runtime
copies are committed under `web/src/assets/avatars/` and `web/src/assets/icons/`;
refresh those files from the export if the Figma art changes.

## GUI completion (D1)

Every desktop surface reads live data: the Tauri backend serves chats, bots,
memory, Activity, Feed, rules, routines, search, Files and settings from the
daemon channel and the local stores, with no fixture store or seed file left in
the runtime source. The sidebar and onboarding carry the Visor mark and vector
wordmark from the brand sheet; the main chat shows the live Needs you panel and
recorded-runs status line from the daemon view. The private chat is main's S2.11 surface composed from
`private-chat.js`, `private-controller*.js`, `private-preview-flow.js` and
`private-view.js`.

Layout: `shell-main` never scrolls on split views (split panes use `flex: 1 1 0` with contained inner scrolling). Chat and private chat keep
the composer pinned while only the thread scrolls; Assistants, Settings, Feed,
Files and the run drawer scroll their own inner panes; list pages (Activity,
Routines, Spend, Approvals, Search) scroll inside `shell-main`. Route changes
replace the main element so per-screen listeners never double-fire.

Composer and shortcuts: `shortcuts.js` is the catalog (~30 actions from Figma
47) and `keybindings.js` dispatches it; conflicts are detected on rebinding, and
`Mod+Enter` only approves when an approval card has focus, never from the
composer. In the composer, `/` and `@` popovers support arrow-key navigation
and Enter, `running` swaps send for Stop, a typed follow-up offers queue or
steer, long pastes become files, outside attachments ask first, and the cap
button reads and writes the real policy caps (preserving day and class caps).
Model and mode pickers use the daemon's catalog and preferences. Session
export lives in the topbar `...` menu and the global command palette (`Mod+Shift+K`):
Export as Markdown (`.md`, also `Mod+Shift+E`) and Export as JSON (`.json`), plus
`/export markdown` and `/export json` in the composer. Exports call
`POST /v1/exports/transcript` (secret-scrubbed, fail-closed), ask for a path with
the native save picker (falling back to the settings export root), write
atomically without overwriting, and show the exact saved path. Private chats are
disabled unless a live private run is open, in which case the in-memory run can
be exported without persisting it. The composer
box has a token min-height and its textarea auto-grows from one line up to
`min(--composer-max-height, 30vh)` before scrolling internally, so long drafts
and short windows keep the composer in view without growing the page. Drafts
are kept per chat while the app is open. The approval preview and draft-letter
wrap use the sunken surface and primary text tokens in both themes.

Persistent mode: the model popover marks host models whose daemon catalog
entry has verified Responses API capability (`execution_modes` includes
`persistent` and `responses_api.supported` is true) and offers a Persistent
toggle saved on the bot. Unsupported models hide the toggle and show why;
local, private and non-Responses models stay standard. A Persistent run shows
its execution mode, each `persistent.step` and each `verification.check` in
the run timeline and receipts, with Stop calling the same cancel route; the
daemon enforces the step, spend and deadline guardrails. Session export covers
completed Persistent sessions like any other saved run.

Files and inline HTML previews: when a `.html` or `.htm` file in Files lives
inside the configured workspace, the detail panel renders a Preview section
inside the Files panel with Back/Forward/Reload, the current relative path,
Preview/Source, Open in browser and a status line. Preview loads a token-gated
`127.0.0.1:<ephemeral>` origin in an iframe with
`sandbox="allow-scripts allow-same-origin"` and no top-navigation, popup, form,
download or modal permissions; the token URL is revoked when leaving the file,
and watchers reload the validated page after debounced HTML/CSS/JS edits.
Relative assets, ES modules and same-origin `fetch` work; external http(s)
links open through the system browser, other schemes and forms are blocked, and
the self-only CSP plus distinct origin keep preview scripts away from
`window.__TAURI__`, IPC and the parent shell. Source shows escaped text with no
execution. Files outside the workspace, drafts, non-HTML files, missing files
and files over 32 MiB show honest states instead of an iframe. Paths are
canonicalized and confined to the workspace (traversal, encoded separators,
symlinks, dotfiles, drives/UNC and NUL rejected). The storage uses no new
dependency (`getrandom` 0.3 is reused). Run
`python3 clients/desktop/tools/check_preview.py` for the live multi-file
webview proof; evidence lands in `design/evidence/html-preview.json`. TUI Files
shows HTML source with the Desktop-only preview note and never executes HTML.

Settings has routed tabs, each with its own heading: General, Appearance
(theme, contrast, text size, density, motion and Screen reader applied live),
Rules (real standing rules with edit and revoke), Connections (provider keys
and the Email accounts link), Channels (the daemon's `channels/config.json`
schema with secrets in the keychain), Email accounts, Models, Voice,
Creator & Social, Phone, Brief and updates, Data and privacy, and Relay and
sharing. Relay and sharing renders the S4.2 Desktop 19 state (plan, household
devices, what goes through the relay) from the daemon's account entitlement, and
switches to the Desktop 19b lapsed state (what stopped, what keeps working,
nothing deleted) when the subscription or trial is not active. The account
entitlement is cached by the daemon and refreshed over the loopback channel;
the desktop never sells and holds no Stripe key or card data.

## Video Studio and Creator Studio

The Video Studio (`#/creator`, also Files > Open in Video studio), Content
calendar (`#/studio`, also Routines > Content calendar) and Creator & Social
settings views load by dynamic import only, so they add no startup bundle or
idle requests; the TUI respects the same daemon state.

- **Requirements:** build and run `hutch-media` beside `hutch-daemon`, with
  FFmpeg/FFprobe `n9.1` pinned (`media/upstream.lock.json`; set
  `HUTCH_MEDIA_RELAXED_PIN=1` only for a development FFmpeg). Hardware encoders
  (NVENC/QSV/VAAPI/VideoToolbox) are optional and fall back to CPU after output
  verification. Configure optional `scratch_dir` (or
  `HUTCH_MEDIA_SCRATCH_DIR`) when app-data
  `/tmp` space is small. Optional captions transcription needs a `whisper.cpp`
  binary/model path in `<app-data>/media/config.json`.
- **Video Studio:** safe-zone overlays (Off, Shorts, Reels, TikTok, All),
  caption collision hint, quick actions (Remove silences, Generate captions,
  Reframe 9:16, Extract thumbnail, Generate B-roll, Undo), export presets
  (YouTube, Shorts, Reels, TikTok), live SSE render progress with Cancel,
  decoder/blob/preview-token release when leaving the view, and a thumbnail
  result card. The workspace video list mirrors Files, and "Open in Video
  studio" links a file directly.
- **Content calendar and Post Inspector:** week grid and queue filterable by
  platform and state, platform-aware inspector with daemon pre-flight badges,
  Approve & Schedule, Send to TikTok Drafts (default inbox), Export Bundle, Dry
  Run, Reschedule, Cancel/release slot, and platform settings (YouTube privacy,
  category, tags, thumbnail; Instagram share-to-feed/cover; TikTok
  comments/duet/stitch/cover).
- **Creator & Social settings:** per-platform loopback OAuth connect/cancel/
  disconnect with token health, write-only client id/secret (secret in the OS
  keychain), Instagram staging (Export Bundle or S3/R2 access keys in the
  keychain), TikTok inbox-draft default, missed-schedule behaviour, approval
  requirement, hardware encoding preference and detected encoder note.
- **Keybindings:** creator actions are ordinary labelled buttons, links and
  form controls; there are no creator-specific global key chords. The standard
  desktop shortcuts still apply: `Mod+4` Routines/content calendar, `Mod+5`
  Files, `Mod+,` Settings, `Mod+Shift+K` command palette, `Mod+K` search and
  `Escape` closes an open dialog/modal. Every action is reachable by keyboard
  focus and announced in screen-reader browse mode.

## Screen-reader mode (Auto / On / Off)

Appearance adds `Screen reader` with `Auto`, `On` and `Off` persisted as
`appearance.screen_reader` in `<app-data>/desktop/preferences.json` (default
`auto`). `Auto` follows the computer's screen reader without blocking first
paint: the probe runs off the UI thread after `shell_first_frame`, caches for
5 minutes, and falls back to Off. Linux probes `org.a11y.Status`
ScreenReaderEnabled via gdbus/busctl then gsettings; macOS checks the VoiceOver
process; Windows reads `SPI_GETSCREENREADER` through PowerShell and falls back
to the Narrator process. `HUTCH_SCREEN_READER=1|0` overrides `Auto` only;
explicit `On` and `Off` always win. The Appearance row shows the resolved
state beside Auto (`Auto (Off)` or `Auto (Active)`).

Resolved On keeps native browse-mode semantics (landmarks, `<ol>` messages and
run steps, `role="log"` with `aria-live="off"`, a verbose heading per route,
composer `aria-expanded` synced on popovers, no `role="application"`), leaves
plain arrow/Space/Enter/letter keys to the screen reader while Mod shortcuts
and modal Escape still work, and runs two debounced live regions outside the
main outlet: polite `#sr-announcer` (thinking, tool milestones, Finished /
Stopped) and assertive `#sr-alert` (approvals, failed/interrupted runs, cancel
failures, errors). The polite queue spaces announcements by at least 800 ms,
dedupes text for 2 s, coalesces tool bursts and clears pending cues on terminal
or assertive transitions; Off keeps both regions empty. Focus never moves for a
live announcement; route changes keep moving focus to the heading and closing a
modal returns focus to the opener. Live proof:
`python3 clients/desktop/tools/check_screen_reader.py` (evidence at
`design/evidence/screen-reader.json`) covers Chat, Files, Feed and Settings
under Auto/On/Off and env overrides.

## Voice mode

- The composer microphone starts local voice on this computer: click for quick
  push-to-talk dictation (hold Space or the Hold to talk button, release to
  send), hold for 450 ms or Shift-click for hands-free Voice Mode. The shortcut
  `Mod+Shift+T` (catalog action `talk`) enters hands-free mode. An active
  session keeps the mic button in its live state (`is-active`, `is-dictating`,
  `is-muted`).
- The live pane is non-modal: it sits under the top bar next to the sidebar
  rather than covering the window, and it never takes focus from the composer.
  It renders only daemon session SSE events (`voice.state`, `voice.partial`,
  `voice.final`, `voice.level`, `voice.error`, `voice.transport`) through
  `shell/voice-model.js`. Display states are Starting, Listening, Thinking,
  Speaking, Interrupted and Error; mute is a separate flag (a Muted badge while
  listening, a "Mic muted" chip while Hutch is speaking). A throttled 32-bar
  meter, You/Hutch captions and a control row that shows only what can act now:
  Mute/Unmute (or Hold to talk in push-to-talk), Interrupt only while Hutch is
  thinking or speaking, Switch to text and End voice; errors offer Voice
  settings and Type instead. Space mutes (or holds to talk in push-to-talk) and
  Esc switches to text while the pane is focused. Only the regions that changed
  are repainted, state changes are announced once to screen readers, and a
  failed control call keeps the session alive with an inline notice. No
  constant polling runs: voice is idle until the user starts or stops a
  session, and the meter updates only from SSE `voice.level`.
- Switching chats/routes or closing the window releases the voice session and
  stops both SSE readers; ending voice unsubscribes, stops the session and
  refreshes chats so the final transcript's normal run appears in the
  transcript store. `main.rs` also releases the session on app shutdown.
- Settings > Voice shows live daemon status, devices (microphone/speaker),
  conversation mode (hands-free or push-to-talk, sent as `session_mode`),
  barge-in (sent as `barge_in`; off gates the microphone while Hutch talks and
  leaves only Interrupt), numbered voice selector, the speech and voice models
  in use (a picker appears only when two or more are installed), opt-in
  install progress streamed over `voice.model`
  SSE, and first-run microphone/model guidance. Local is the only available
  provider; Cloud is shown disabled and the daemon still refuses
  `voice_cloud_not_available`. Missing model, device
  (`voice_device_unavailable` / `voice_device_disconnected`), and missing API key
  (`provider_auth_missing`) errors render recovery guidance pointing to Voice
  settings or Connections instead of a dead panel.
- **Hardware and recovery notes:** on Linux, `cpal` uses the active
  PipeWire/PulseAudio/ALSA default device unless you pin one in Settings >
  Voice; headphones are recommended for hands-free barge-in. `decibri-aec`
  automatically falls back to half-duplex after repeated empty barge-ins. On
  mid-session unplug/device change the host attempts one automatic reopen; if
  that fails, reconnect the device and start Voice Mode again. Abrupt window
  close shuts down the SSE socket immediately and stops the host session.
- **Verification:** `cargo test -p hutch-desktop`, Node tests in
  `web/tests/voice-mode.test.js`, `--selftest voice` and `--selftest voice-error`
  (harnessed by `.agent/voice_phase2_e2e.py`). Upstream notices live in
  [voice/THIRD_PARTY_NOTICES.md](../../voice/THIRD_PARTY_NOTICES.md).

## Agents, bots and conversations

The sidebar's Agents, Bots and Conversations screens implement Figma sections
P to W of the Desktop app page and talk to the daemon's C1 1.11 routes. The
older Assistants screens stay reachable at `#/assistants` for the settings
they still carry (caps, rules, memory files).

- Agents (`#/agents`, `web/src/shell/views/agents.js`, `agent.js`): the
  directory with filters and templates, an empty state, and one agent's
  overview, instructions, tools, workspace and memory, and delegation tabs.
  New agent, Duplicate (empty memory, new folder, a scheduled copy starts
  paused) and Archive or Restore call `/v1/agents`.
- Conversations (`#/conversations`, `conversations.js`, `conversation.js`):
  the index with kind and archived filters, New conversation (direct or a
  group with a lead and mention rule), the thread with live records, who is
  answering or waiting, Stop all, the @mention list, a group's members panel
  (add, remove, make lead, mention rule), Hand off a job with the messages
  you tick, and archive. "Bring in earlier chats" imports `chats.json` once
  through `/v1/conversations/import`.
- Bots (`#/bots`, `bots.js`): installed packages, Install from file with the
  review dialog that lists every permission in plain words, accepting an
  offered update, Remove, and New bot, which exports a signed file and saves
  it where you choose.

`src-tauri/src/commands_abc.rs` is the bridge: `abc_request` passes only GET,
POST, PATCH and DELETE under `/v1/agents`, `/v1/agent-templates`,
`/v1/conversations` and `/v1/bot-packages`, refuses any path with characters
outside plain URL ones (no header injection, no `..`) and the event streams,
and forwards the caller's Idempotency-Key so a retried action replays the
daemon's first answer. `conversation_watch` reads one conversation's SSE and
emits `conversation-event`, resuming from the last `conv_seq` after a drop;
the thread applies records by `conv_seq`, so a repeat changes nothing. The
daemon authorizes every call itself. Package files are read up to 256 KiB.

Deviations from the designs: the new sidebar icons in Figma section P are not
in the token pipeline yet, so the sidebar uses the existing `users`, `tag`
and `message` icons; bot drafts (R01), testing a bot in a throwaway profile
(R04), folders and pins (S01) and the notify setting (T04) have no daemon
support and are not shown; per-tier permission rows in the install review
(R06) show the daemon's plain-sentence profile instead, because tiers come
from the person's own policy, not from the package.

End-to-end selftest on the real engine: start
`HUTCH_ZEROCLAW_BIN=… HUTCH_E2E_HOST_FILE=/tmp/e2e.json cargo test -p
hutch-daemon --test desktop_e2e_host -- --ignored`, then run
`hutch-desktop --selftest abc` with `HUTCH_DAEMON_URL`,
`HUTCH_CHANNEL_TOKEN`, `HUTCH_APP_DATA` and `HUTCH_SELFTEST_WORKSPACE` from
that file (under `xvfb-run` when headless), and `touch /tmp/e2e.json.done`.
It creates, edits, delegates, duplicates and archives agents through the
screens, starts a group and gets both agents' replies live in the thread,
and reviews and installs an exported bot after a tampered copy is refused.

## Per-surface detail (S2.3 to S2.11)

The desktop approvals inbox, review detail, permission scope dialog, settled
outcomes and state matrix follow the Figma AN section
(`1129:67932`/`1130:68354`/`1130:68631`/`1130:69230`/`1130:69890`, tablet
`1130:75644`): compact waiting cards with risk/expiry/real actions, redacted
argument previews with hidden-value counts, desktop/phone-only persistent scope
dialog, per-card refusal notices, independent request handling, and loading /
empty / unavailable / disconnected states. Telegram settings capture the
authorized private chat id through Find me and send one-time approval buttons
when enabled (`settings-telegram-guide.js`). See
[docs/approvals.md](../../docs/approvals.md).

The run view, receipts and replay, spend, presence, approvals, morning brief,
onboarding, Tasks and deliverables, and the private chat surface each keep
their detailed contracts, harness commands and evidence paths in
[docs/shell-surfaces.md](docs/shell-surfaces.md).

## Performance: bounded screen loads and idle traffic

Screen loads read through a short-lived shared GET cache (2 s TTL, cleared on
writes and presence refreshes), so boot and the routed screen share bots, runs,
approvals and policy reads. The chat list classifies task runs from the run
list's `origin` field instead of fetching up to 100 run details. The Approvals
screen reads the approval list once, fetches run details only for pending or
focused cards, and builds settled cards from the approval record; embedded
Activity/main-chat/Feed views use pending or brief approval scopes. Presence is
event-driven at idle (active-run SSE plus a local transcript file check, with a
60 s status heartbeat). Freshness bounds, edge cases and test names are in
[PERF-DESKTOP-STATE-BACK.md](PERF-DESKTOP-STATE-BACK.md); the fresh request
census, first-frame clocks and 300-second idle trace are in
[PERF-DESKTOP-RESULTS.md](PERF-DESKTOP-RESULTS.md) and
[PERF-DESKTOP-RESULTS.json](PERF-DESKTOP-RESULTS.json), produced by:

```sh
python3 clients/desktop/tools/measure_perf_desktop.py
```

That tool also reads the frame log's `skeleton` and `boot` stage marks and reports
`skeleton_ms`, `boot_ms`, `skeleton_to_boot_ms` and `boot_to_screen_ms` beside
the existing spawn/setup/first-frame clocks.

## Performance: shell first paint, command concurrency and onboarding cache

The shell skeleton is static in `shell.html` and paints before any boot data
load; the theme script runs first and the full stylesheets load asynchronously
while the critical skeleton layout is inline. The frame log records
`navigation`, `parse`, `skeleton`, `boot` and `first_frame` stages, so spawn to
skeleton and boot versus screen costs are reported separately. Boot data still
loads in parallel; the screen render runs after it.

All Tauri commands run with `#[tauri::command(async)]` on the Tauri async
runtime instead of blocking the IPC/main-thread path, so a cheap invoke returns
while a delayed heavy command is in flight.

Boot keeps only critical data before first paint (`appInfo`, chat list,
assistants, daemon status and preferences); secondary route views and screen
binders are dynamically imported on demand, and presence, shortcuts, chat brief,
caps and main-chat approvals hydrate after `shell_first_frame`. Pending
hydration is tied to the chat it was started for, so navigating to another chat
discards stale reads. The derived chat list shares one computation for the 2 s
read-cache TTL keyed by app-data, client base URL and cache generation; local
chat writes and a fresh daemon attach clear it, and cache invalidation bumps the
generation.

The provider/setup catalog is read live from `GET /v1/setup/options`; there is
no subprocess spawn or on-disk catalog copy. Presence and daemon-status events
update only the affected DOM nodes, nav badge and connection banner; they never
replace the sidebar, topbar or route screen.

Measurements, edge cases, and test names are in
[PERF-SHELL-STATE-BACK.md](PERF-SHELL-STATE-BACK.md); stage clocks for the
1,000 / 2,000 / 4,000-record baseline fixtures and onboarding cold/warm opens
are in [PERF-SHELL-RESULTS.md](PERF-SHELL-RESULTS.md) and
[PERF-SHELL-RESULTS.json](PERF-SHELL-RESULTS.json), produced by:

```sh
python3 clients/desktop/tools/measure_perf_shell.py --sizes 1000,2000,4000
python3 clients/desktop/tools/check_invoke_concurrency.py
python3 clients/desktop/tools/check_render_counts.py
python3 clients/desktop/tools/measure_shell_assets.py
```

## Quick start and ready-made tasks

A person who isn't connected yet opens on the quick start (Figma section AL),
not the step-by-step setup. They pick one of four starting points and press
Start; Hutch then makes the default Hutch folder and sets it as the workspace
(`onboarding_use_default_workspace`), looks for Ollama, downloads the starter
model that suits the computer's memory (`onboarding_starter`: Qwen3 4B from
7 GiB of memory up, otherwise Qwen3 1.7B, and the smaller one when memory
can't be read, which the screen says), connects it with the same tested call
as the full setup, completes setup and sends the chosen task in the main chat.
Without Ollama it offers ollama.com, a free Groq key (tested before it counts)
or the full setup's paid services. "Set things up myself" opens the full
setup, which the selftests use.

Empty chats show the six ready-made tasks (`shell/ready-made-tasks.js`). Each
is an ordinary prompt sent through the normal chat path, so the usual
approvals apply; "Make the long thing short" only fills the composer, and "A
chat that keeps nothing" opens the private chat.

## Bundles and icons

`src-tauri/tauri.conf.json` lists the icons the Linux, macOS and Windows bundlers
need: `32x32.png`, `128x128.png`, `128x128@2x.png`, `icon.icns`, `icon.ico`, plus
`icon.png`, which the window uses. They are made from one picture,
`src-tauri/icons/icon-source.svg` (the visor mark on the primary-colour tile).
`icons/icon.png` comes first in the list on purpose: Tauri embeds the first `.png`
as the window icon.
`python3 clients/desktop/tools/check_icons.py` checks the list, its order and the
files (sizes, RGBA, an `.ico` with a 256 image); it runs in `check.sh` and in
`cargo test --workspace`. To remake the set after changing the picture you need an
SVG-to-PNG tool (`rsvg-convert` here) and the Tauri CLI; neither is a project
dependency. From `clients/desktop/src-tauri`:

```bash
work="$(mktemp -d)"
rsvg-convert -w 1024 -h 1024 icons/icon-source.svg -o "$work/icon-source.png"
cargo tauri icon "$work/icon-source.png" -o "$work/icons"
cp "$work"/icons/{32x32.png,128x128.png,128x128@2x.png,icon.icns,icon.ico,icon.png} icons/
rm -rf "$work"
python3 ../tools/check_icons.py
```

`cargo tauri build --bundles deb` (Linux, with the Tauri CLI) makes a package of
the app alone; the app then finds `hutch-daemon` beside its own executable,
through `HUTCH_DAEMON_BIN` or on `PATH`. For the full installer, with the
daemon, the terminal app, the practice engine and the pinned ZeroClaw archive
inside, see [docs/release.md](../../docs/release.md).

## Checks

```sh
./clients/desktop/check.sh
node --test clients/desktop/web/tests/*.test.js
python3 clients/desktop/tools/check_gui_integration.py  # Phase 3 live-daemon GUI proof
python3 clients/desktop/tools/check_screen_reader.py  # Screen-reader mode live accessibility proof
python3 clients/desktop/tools/check_relay_subscription.py  # S4.2 end-to-end proof
```

This re-runs the generator and confirms the generated files are byte-identical,
then fails if a component contains a raw colour or a raw visual pixel size
(outside the reviewed `web/src/tokens/metrics.css`). It then writes and prints the
WCAG contrast table. The repository gate is separate:

```sh
./scripts/check.sh
```

S2.2's scripted evidence, against the real pinned ZeroClaw binary:

```sh
python3 clients/desktop/tools/check_daemon_states.py  # running, crashed, stopped, unreachable
python3 clients/desktop/tools/check_shell.py          # job-chat four routes + search exclusion
python3 clients/desktop/tools/measure_shell_first_frame.py
```

The checks leave no probe or daemon process running; they kill every pid they
recorded and report whether any survived.

## Design gate evidence

- `design/evidence/design-gate.md` — the checklist with exact numbers.
- `design/evidence/design-gate.html` — gallery screenshots beside the Figma frames.
- `design/evidence/contrast.md` — the computed contrast table.
- `design/evidence/token-diff.md` — every value that differs from the C5 snapshot.
- `design/evidence/gallery/` — the gallery screenshots, dark and light.
- `design/evidence/figma/` — the exported Figma frames.

The gate passes 11/11 contrast pairs, 31/31 desktop targets, the Figma keyboard
order, 4/4 approval action labels, 40/40 avatar cells and reduced motion. See the
checklist for the exact numbers and the deliberate differences.

## Evidence

- `design/evidence/daemon-states.json` — the real-binary running, crashed,
  stopped and unreachable cases, with the mapped state and the UI selftest.
- `design/evidence/job-chat.json` — the job-chat pass and its four routes.
- `design/evidence/search-exclusion.json` — the private-chat exclusion and the
  four search flows.
- `design/evidence/first-frame-s2.2.md` — the shell's cold and warm first frame.

## First frame

`design/evidence/first-frame.md` records the S2.1 gallery measurement on this
machine. `design/evidence/first-frame-s2.2.md` records the shell's main-chat
route. Both are over the 1,000 ms tracking budget; that is the S0.8 obligation 3
risk, reported rather than waived. The launch gate is measured on reference
hardware later in Phase 1.

The shell harness is `tools/measure_shell_first_frame.py`; it builds the release
binary, records the spawn epoch, and parses the shell's first-frame log hook.

## Dependencies

The shell adds `tauri`, `tauri-build`, `serde` and `serde_json`, named in
`docs/dependencies.md` with what they replace. There is no npm project. Fonts
are assets under the SIL OFL; the reusable components are native custom
elements; the gallery is plain ES modules and CSS.

## Email accounts and Mail in chat

**Settings > Email accounts** (also linked from **Settings > Connections**)
implements the approved AP Figma section: provider chooser (Gmail, Microsoft
365/Outlook, custom IMAP/SMTP), pre-browser OAuth review with server, loopback
callback, least-privilege scopes, optional mailbox-action permission and
keychain storage note, waiting state with 10-minute countdown, cancel and
reopen link, IMAP/SMTP manual form with a real Test connection action before
saving (TLS required unless the explicit local plaintext opt-in is used),
account facts/capabilities/error states, reconnect, default sender choice,
disconnect confirmation (what stops, what stays, how to undo) and an honest
empty state. OAuth client credentials are bring-your-own and stored only in
the OS keychain (`PUT /v1/mail/providers/{provider}/app`) or supplied with
`HUTCH_MAIL_GOOGLE_CLIENT_ID`/`_SECRET` and
`HUTCH_MAIL_MICROSOFT_CLIENT_ID`/`_SECRET`. Optional `gmail.modify` /
`Mail.ReadWrite` is requested only when the review checkbox is ticked; leave it
off for least privilege and reconnect later to enable archive/labels/mark read.

Chat renders Mail cards for assistant runs that used mail tools: search result
rows with Read / Draft reply / Archive (with Undo), thread messages with sender,
recipient, attachment metadata and reply headers, and draft cards with Edit
draft / Review & send (account picker included; expired/disabled accounts are
marked). Review & send parks the existing approval dock with the exact From
account, To/Cc/Bcc, subject, body preview/digest and attachment list; only
exactly one Approve once executes it. Compose supports new, reply and existing
drafts with the same approval/receipt rules. All calls use the loopback daemon
`/v1/mail/*` routes through Tauri commands; the shell never contacts a mail
provider and never reads a secret value. See
[../../docs/email-accounts.md](../../docs/email-accounts.md).

## Coding workspace

The desktop shell includes the **Code** section (`#/code`, `#/code/new`,
`#/code/sessions`, `#/code/sessions/:id`, `#/code/engines`) for OpenCode and
Command Code through the daemon's `/v1/coding/*` routes. The webview reaches
only declared routes through Tauri; coding runs reuse the existing run event
stream (`subscribe_run`) for real conversation/tool/approval updates. Session
drafts and per-screen UI state live in `state.codingUi`; all displayed counts,
diffs, checks, approvals and costs come from daemon responses and the
transcript store. See [docs/coding-workspace.md](../../docs/coding-workspace.md).
