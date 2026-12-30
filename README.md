# Hutch

Hutch is a local-first assistant that runs on your own machine. It can act
for you, and it asks before anything consequential: sending, paying,
deleting and signing are never covered by a standing rule. Private chats
save nothing but their cost. Your data stays on your device unless you
choose a cloud model, and then Hutch tells you plainly which provider sees
the chat.

Hutch is open source under the Apache-2.0 licence. See [LICENSE](LICENSE).

## Status

Hutch is in active development and has no public release or installers yet.
What is built and merged today:

- The local daemon: supervision, run lifecycle, transcript store, policy
  (allow, deny, or park for approval), approvals, bots and memory, skills
  and MCP hosting, routines and watchers, private run mode, context
  management for long runs, **Persistent mode** on hosted OpenAI API-key
  Responses API models (multi-turn verification loop with step, spend and
  deadline guardrails and cancellation), secret-scrubbed session export, and
  a lazy daemon-supervised local **Voice Mode** host (`hutch-voice`), a
  local-first **Video Studio** editing engine (`hutch-media` with pinned
  FFmpeg n9.1, lossless trims, silence cuts, captions, VFR→CFR normalization,
  9:16 reframing and hardware/CPU fallback), and a **Creator Studio** content
  planner and social scheduler (plans, multi-platform variants, constraint
  checks, approval gate, idempotent dispatch, built-in creator workflows and
  DryRun / Export Bundle adapters). The provider router now exposes an
  explicit model capability registry (vision, tool image results, parallel
  tool calls, Responses/Persistent, reasoning-effort schema, context window,
  prompt caching and optional off-peak windows) with canonical
  **DeepSeek-V4.1-Flash** aliases (`deepseek-flash`,
  `deepseek-v4.1-flash-1214` on direct DeepSeek and OpenRouter), normalized
  reasoning effort (`fast|balanced|deep|max` or `1..=100` slider → DeepSeek
  integer, OpenAI discrete tiers, Anthropic thinking budgets), multimodal
  tool/MCP image passthrough with size/MIME/EXIF guardrails, per-role model
  overrides (`default_agent`, `vision_qc`, `voice_fast`,
  `background_routine`), and an optional `prefer_off_peak` scheduling hint.
  Extensibility now rests on progressive-disclosure Skills (workspace
  `./.hutch/skills/`, user `~/.hutch/skills/`, app-data and built-in roots;
  tiny prompt catalog with on-demand `SKILL.md`/reference loading, enable/disable
  and reload) and a lazy-supervised MCP runtime (stdio + Streamable HTTP/SSE,
  schema cache, idle reap, secret injection/redaction, permission tiers,
  multimodal artifact results and curated GitHub presets plus a zero-auth
  dry-run/export-bundle fallback; see [docs/creator-skills-mcp.md](docs/creator-skills-mcp.md)).
- A desktop client (Tauri) and a terminal client with the same surfaces:
  Feed, Activity, Assistants, Routines and Files. Supported Responses API
  models carry a Persistent mode toggle, and completed sessions export as
  Markdown or JSON from the Desktop Export menu, command palette, slash
  commands and the TUI palette/slash commands. Desktop Files previews local
  workspace `.html`/`.htm` files inline in a sandboxed iframe on a token-gated
  loopback origin (Preview/Source, relative assets and links, guarded external
  links, live reload on edit); the terminal shows HTML source with a
  Desktop-only preview note and never executes it. Desktop Appearance offers
  Screen reader Auto / On / Off with native landmarks, browse-mode keyboard
  passthrough and polite/assertive live cues; the TUI respects the same
  preference by stilling decorative motion while keeping state words.
- The start of the phone companion: a push path from the daemon, QR pairing
  with a short-lived single-use code, Ed25519-signed phone approvals that the
  daemon verifies, unpairing, and an Android proof app. The full mobile shell
  is next. The push-only relay forwarder is built: a stateless content-free
  wake path through FCM/APNs while direct connections carry the data path.
  Accounts and Relay + Sync subscriptions live in `accounts/` (Stripe test-mode
  checkout, signed webhook entitlement, encrypted sync blobs) with a complete
  secure sign-in system: Argon2id passwords, email verification, server-side
  cookie sessions with refresh rotation/replay revocation, CSRF/Origin checks,
  TOTP two-step verification with single-use recovery codes, password reset,
  verified email change, account deletion, session/device management,
  throttling, audit and functional sign-in/account pages in the Hutch palette.
  The desktop Settings > Relay and sharing surface renders the active and
  lapsed states. See [docs/authentication.md](docs/authentication.md) and
  [accounts/README.md](accounts/README.md).

- **Approvals:** the full human-in-the-loop loop is wired: ACP permission
  requests create real pending approvals (including ZeroClaw's native
  `file_write`/`file_edit` payloads), decisions resume or deny execution
  exactly once, persistent permissions stay desktop/phone-only, Telegram can
  send one-time Approve once / Deny buttons to the paired private chat, and the
  desktop inbox/detail/scope dialog follow the approved Figma AN designs. See
  [docs/approvals.md](docs/approvals.md) for configuration, Telegram setup,
  security rules, readiness and tests.

- **Browser take-over and live panel:** an assistant's browser can be paused,
  taken over in a live panel beside the chat (frames and input stay on
  loopback; nothing is stored), and handed back; the run waits without
  counting as stalled and the agent's next snapshot sees the changed page.
  See [docs/computer-use/browser-takeover.md](docs/computer-use/browser-takeover.md).

The build order and every slice card live in [BUILD-PLAN.md](BUILD-PLAN.md).
The product direction lives in [HUTCH-REBOOT-PLAN.md](HUTCH-REBOOT-PLAN.md).
Both are working documents, kept in the open on purpose.

## Layout

- `daemon/` is the local daemon core and the C1 client API plus the named
  extension routes listed in [daemon/README.md](daemon/README.md).
- `voice/` is the standalone `hutch-voice` local audio host (streaming ASR,
  Kokoro TTS, `earshot` VAD, `decibri-aec` echo cancellation and `cpal` I/O),
  supervised lazily by the daemon over private stdio JSONL.
- `policy/` is the policy layer: allow, deny, or park, with reason codes.
- `clients/` holds the desktop, terminal and mobile clients. They speak the C1
  client API plus named extension routes (`/v1/setup/*`, `/v1/spend`,
  `/v1/policy/caps`, `/v1/providers/keys`, `/v1/private/model`, `/v1/coding/*`,
  `/v1/pairing/*`, `/v1/push/*`, `/v1/account/*`, `/v1/skills*`, `/v1/mcp/*`, `/v1/brief`,
  `/v1/digest`, `/v1/proposals`, `/v1/housekeeping/routes`) and never call a
  provider, a tool, or daemon internals directly. See
  [clients/desktop/README.md](clients/desktop/README.md),
  [clients/tui/README.md](clients/tui/README.md) and
  [clients/mobile/README.md](clients/mobile/README.md).
- `contracts/` holds the C1 to C5 contracts between the parts.
- `relay/` is the push-only relay forwarder (stateless endpoint sealing, FCM/APNs forwarding) and `push-crypto/` holds the shared RFC 8291 payload code.
- `accounts/` is the web-side account, Stripe test-mode checkout, entitlement webhook and opaque encrypted-sync service (S4.2).
- `docs/` holds product docs, including the dependency list and performance baselines.
- `scripts/perf/` holds the deterministic fixture generator and load-gated
  performance measurement harness; see its [README](scripts/perf/README.md).

## Prerequisites

There are no installers yet, so building from source is the only way to run
Hutch today.

- Rust toolchain pinned by `rust-toolchain.toml` (1.96.0 with `rustfmt` and
  `clippy`).
- Credential storage: on Linux the default is `secret-tool` plus a running,
  unlocked Secret Service. Vault-backed `vault:user/<id>` and
  `vault:bot/<bot>/<id>` references are stored encrypted at rest in
  `<app-data>/vault/` with XChaCha20-Poly1305 and require a master key from
  `HUTCH_VAULT_MASTER_KEY`, `HUTCH_VAULT_KEY_FILE` (0600, outside app-data) or
  the OS keychain (`hutch-daemon vault init --key-file PATH`). On headless
  Linux, macOS or Windows, or with `HUTCH_CREDENTIAL_STORE=file`, keychain
  slots fall back to that same encrypted Vault store instead of a plaintext
  file. The old plaintext `<app-data>/secrets/credentials.json` is no longer
  read; re-enter those keys once.
- `curl` and `openssl` for provider HTTP and push signing.
- For building `hutch-voice` on Linux: ALSA dev headers (`libasound2-dev` or
  `alsa-lib-devel`), `pkg-config`, and a C++ toolchain for the pinned
  `sherpa-onnx` static library archive (set `SHERPA_ONNX_ARCHIVE_DIR` for
  offline reproducible builds).
- ZeroClaw 0.9.0 (commit `6c78ba5…`) for agent runs: the official release
  binary for your target, which `hutch-daemon install --release` downloads and
  checks against the hashes in `daemon/src/supervisor/release.rs` (it needs
  `curl` and `tar`). The S0.1 source build (49,444,960 bytes, SHA-256
  `665ea13…`, no plugin host) still installs with `--source`.
- For Video Studio / Creator Studio media: FFmpeg `n9.1` and FFprobe on
  `PATH` (or set `HUTCH_FFMPEG_BIN` / `HUTCH_FFPROBE_BIN`; the pinned build
  hashes live in `media/upstream.lock.json`, and `HUTCH_MEDIA_RELAXED_PIN=1`
  allows another local FFmpeg for development). Build `hutch-media`; optional
  hardware encoding uses NVENC/QSV/VAAPI/VideoToolbox with verified CPU
  fallback. Optional captions transcription needs `whisper.cpp` (`whisper-cli`)
  plus a model file configured in `<app-data>/media/config.json`.
- A display for the desktop GUI (Tauri webview). The TUI needs a UTF-8 terminal
  of at least 80x24 cells.

## Build and install the pinned engine

Build the binaries and install the pinned engine into app-data once:

```sh
cargo build --release -p hutch-daemon -p hutch-media -p hutch-voice -p hutch-desktop --bins
cargo run -p hutch-daemon --release -- install --release
```

The build produces `hutch-daemon`, `hutch-media`, `hutch-voice`, `hutch-desktop` and
`hutch-practice-acp` under `target/release/`. `install --release` fetches ZeroClaw's
official v0.9.0 release for this target and refuses it unless the archive and the
binary match the pinned SHA-256. To install a binary you already have, use
`install --source PATH`: with no pin flags Hutch picks the release pin or the S0.1
source-build pin by the file's size and then checks its full SHA-256.

> **New to running Hutch?** Follow [docs/running-hutch.md](docs/running-hutch.md):
> one page for the terminal app, the desktop app, or both on one daemon, with
> stopping and troubleshooting. The sections below are the reference.

## Run the daemon

```sh
cargo run -p hutch-daemon --release -- serve
```

`serve` binds loopback HTTP at `127.0.0.1:8787` by default and prints
`{"event":"listening","port":8787}` on stdout. Use `--port 0` for an ephemeral
port (the desktop and TUI do this and read it from `state/daemon.json`), `--app-data PATH`
to isolate state, `--source PATH` to install/use a pinned engine, and
`--provider` / `--model` to set the default route. The channel is loopback only:
plain HTTP/1.1 with bearer-token auth, no TLS, no WebSocket; live runs use SSE
at `/v1/runs/{id}/events`. Liveness and status:

```sh
curl http://127.0.0.1:8787/healthz
curl -H "Authorization: Bearer $(cat ~/.local/share/hutch/state/channel-token)" \
  http://127.0.0.1:8787/v1/daemon/status
```

`HUTCH_APP_DATA` overrides the app-data folder; `XDG_DATA_HOME` changes the
Linux `~/.local/share` prefix (macOS: `~/Library/Application Support/hutch`;
Windows: `%LOCALAPPDATA%\hutch`). Stop a manual daemon with
`POST /v1/daemon/shutdown` using the same bearer token (a clean stop), or Ctrl-C
(ends the daemon at once; `hutch-daemon status` may then print `stale state`,
which the next `serve` replaces).
`hutch-daemon help` lists every subcommand; `hutch-daemon logs` tails the engine
log.

## Run the desktop GUI

```sh
cargo run -p hutch-desktop --bin hutch-desktop --release
```

The desktop shell spawns `hutch-daemon serve --port 0` and attaches over the
loopback channel. It looks for `hutch-daemon` beside the executable, in the
workspace `target/{release,debug}` folders, on `PATH`, or at
`HUTCH_DAEMON_BIN`. `hutch-practice-acp` is found beside the executable or in
the workspace target folders; rebuild it with
`cargo build -p hutch-desktop --bin hutch-practice-acp` if it is missing. To
attach to an already running daemon instead:

```sh
HUTCH_DAEMON_URL=http://127.0.0.1:8787 \
HUTCH_CHANNEL_TOKEN="$(cat ~/.local/share/hutch/state/channel-token)" \
cargo run -p hutch-desktop --bin hutch-desktop --release
```

`--app-data PATH` (or `HUTCH_APP_DATA`) isolates the desktop state, for example
`HUTCH_APP_DATA=/tmp/hutch-dev cargo run -p hutch-desktop --bin hutch-desktop --release`.
See [clients/desktop/README.md](clients/desktop/README.md) for the connection
states, setup routes, gallery and checks.

## Run the TUI

```sh
cargo build -p hutch-daemon
cargo run -p hutch-tui
```

Build the daemon in the same profile first: the TUI looks for `hutch-daemon`
via `HUTCH_DAEMON_BIN`, beside its own executable, or on `PATH`. It first
attaches to a daemon already serving the data folder (another terminal's, or one
you started); otherwise it starts `hutch-daemon serve --port 0` for others to
attach to, using the token in `<data folder>/state/channel-token`. To use a daemon
you name, set `HUTCH_DAEMON_URL` (the token is `HUTCH_CHANNEL_TOKEN` if set, else
the token file). [docs/running-hutch.md](docs/running-hutch.md) has the full
picture. Useful flags and environment
variables: `--app-data PATH`, `--screen start|first-run|chat|activity|feed|routines|files|settings|providers|themes`,
`HUTCH_APP_DATA`, `HUTCH_ZEROCLAW_BIN`, `HUTCH_CREDENTIAL_STORE=file`,
`HUTCH_TUI_ASCII=1` (ASCII glyph fallback), `HUTCH_TUI_NO_MOUSE=1` and
`HUTCH_TUI_TIMING_LOG=FILE`. See [clients/tui/README.md](clients/tui/README.md)
for screens and the shipped stubs; `cargo run -p hutch-tui -- --help` prints the
options.

## Runtime and performance behavior

- The daemon channel uses blocking accept and condvar/event waits rather than
  fixed poll loops; clean shutdown wakes accept, SSE, scheduler and supervisor
  waiters, then joins workers and syncs the transcript store.
- Transcript appends coalesce `sync_data` to at most one per 250 ms, force a
  sync at `run.ended` / `run.interrupted`, on clean shutdown and on store drop,
  and coalesce ACP token deltas into bounded synthetic updates instead of one
  record per token.
- The provider proxy streams upstream SSE chunks on first visible content and
  commits its loopback 200 header lazily; verified ZeroClaw binaries are cached
  by size, mtime and change stamp, unchanged engine config is not rewritten, and
  resolved secret-scrub values are cached per provider config generation with
  failures never cached.
- The TUI paints its first frame once the channel connects and loads state
  asynchronously with no idle polling; the desktop lazily imports secondary
  views and defers secondary boot reads until after the first frame. Cold
  launch of either client brings up the daemon channel and auto-starts an
  installed pinned engine; legacy 1.0.0 router/provider configs migrate to
  1.1.0 on load. Record/config writers take their schema versions from
  `daemon/src/versions.rs` and `policy/src/lib.rs`, and `scripts/check.sh` runs
  `scripts/check_versions.py` to fail contract/version drift. The deterministic
  fixture and baseline harness lives under `scripts/perf/`.

## Video Studio and Creator Studio

Creator Studio plans content locally under `<app-data>/studio/plans/` and
dispatches approved posts from the existing `Routines` scheduler on a
condition variable (no dedicated polling thread).

- **Video editing requirements and setup:** build `hutch-media` beside the
  daemon (`cargo build --release -p hutch-daemon -p hutch-media`). The media
  config is `<app-data>/media/config.json`: `ffmpeg`/`ffprobe` (pinned n9.1,
  `relaxed_pin` only for development), `whisper_bin`/`whisper_model` for
  optional word captions, `max_jobs` (1..4), `queue_limit`, `timeout_ms`,
  `no_progress_timeout_ms`, `hw` (`auto`/`cpu`/`nvenc`/`qsv`/`vaapi`/
  `videotoolbox`), `stream_copy` (`auto`/`never`/`always`), `nice` (0..19,
  default 10) and `scratch_dir` (default `<app-data>/media/tmp`; also
  `HUTCH_MEDIA_SCRATCH_DIR`). Use a scratch directory on the render volume when
  `/tmp` or the app-data disk is small; disk-full renders fail with 507 and
  clean their temp files. Hardware encoders fall back to libx264 after output
  verification. VFR screen recordings are detected from packets and normalized
  to CFR with audio resampling; 10-bit HDR phone footage is tonemapped to SDR
  8-bit `yuv420p` (never stream-copied) for Instagram/TikTok; corrupt/unsupported
  files return 422 with no retry loop.
- **Video Studio:** open `#/creator` in Desktop or Files > Open in
  Video studio; it offers safe-zone overlays (Off, Shorts, Reels, TikTok, All),
  quick actions (Remove silences, Generate captions, Reframe 9:16, Extract
  thumbnail, Generate B-roll, Undo), export presets (YouTube, Shorts, Reels,
  TikTok), live SSE render progress with Cancel, and thumbnail/caption cards.
  The TUI `/studio` screen shows render jobs and the content queue. See
  [clients/desktop/README.md](clients/desktop/README.md#video-studio-and-creator-studio)
  and [clients/tui/README.md](clients/tui/README.md#creator-studio).
- **Content calendar:** open `#/studio` (Routines sidebar item) in Desktop for
  the week grid, hash-bound approval card, workflow presets, connected accounts
  and upcoming queue. Plans are linked to one source asset and derived into
  per-platform variants with local constraint validation.
- **Platforms and social setup:** YouTube Long/Shorts (`youtube_long`,
  `youtube_short`), Instagram Reels/Carousels (`instagram_reel`,
  `instagram_carousel`, `instagram_image`), TikTok Video/Carousels
  (`tiktok_video`, `tiktok_carousel`), plus X, LinkedIn and Bluesky text posts
  (planning, DryRun and Export Bundle; direct adapters are YouTube, Instagram
  and TikTok). Connect accounts in Desktop **Settings > Creator & Social**:
  bring your own OAuth app client id/secret per platform (secrets stay in the
  OS keychain), use the loopback sign-in, check token health, and set
  Instagram staging (Export Bundle zero-cloud default, or your own S3/R2 bucket
  access keys in the keychain). TikTok defaults to Inbox drafts
  (`tiktok_inbox_default`), with direct post requiring explicit privacy. If an
  unaudited app rejects TikTok Direct Post, Hutch switches that publish to an
  Inbox Draft with clear phone-finish guidance instead of retrying.
- **Safety gate:** an item can only publish when its approval is bound to the
  current content hash or when a plan's explicit `auto_publish` rule matches
  its platform/account/local-day limit. Any edit reverts the item to `draft`.
- **Idempotency and backoff:** the content-derived idempotency key and
  `publishing` state are written before dispatch; retries and daemon restarts
  reuse the same ledger receipt, so posts are not duplicated. Rate limits and
  5xx errors retry with exponential backoff (30 s doubling, capped at 1 h),
  honoring provider `Retry-After` headers (YouTube quota pauses until the
  Pacific reset without a retry storm; an Instagram container timeout cleans up
  any temporarily staged assets); expired access tokens refresh once before
  publish under a single-flight lock, and a transient refresh failure keeps the
  account retryable.
- **Missed schedules and DST:** each plan chooses `schedule_policy.missed` =
  `prompt` (default; overdue slots become `missed` and wait for confirmation) or
  `grace_window` (publish within `grace_seconds`, then `missed`). Stale posts
  are never published blindly. Scheduled slots are stored in UTC; daily
  workflow slots keep their local wall-clock time across DST in the plan
  timezone, and the auto-publish daily cap resets at local midnight.
- **Accounts and secrets:** `platform_tokens.*` operations live behind the
  existing allowlisted `CredentialStore` (OS keychain or 0600 file fallback)
  and `SecretKind::Platform` scrubbing. Tokens are never returned, logged or
  recorded; expiry is detected on reads and on every scheduler tick, and TikTok
  refresh tokens rotate atomically.
- **Export Bundle:** a zero-cloud folder per item with media/slides, cover,
  captions, copy, metadata, `manifest.sha256` and an upload checklist.
- **Agent tools and presets:** `/v1/studio/tools` lists 25 structured
  `studio_*` tools. Four built-in workflow templates (`launch_pipeline`,
  `shorts_repurpose`, `weekly_calendar`, `export_fallback`) run plan creation,
  variant derivation, validation and draft scheduling.

Routes live under bearer-gated `/v1/studio/*`: `status`, `overview`,
`platforms`, `tools`, `workflows`, `plans` CRUD, item lifecycle actions
(`validate`, `draft`, `submit`, `schedule`, `approve`, `reschedule`, `publish`,
`export`), `variants/derive`, `accounts`, `preflight`, `staging`, `settings`,
`oauth` and `export`. Media routes live under `/v1/media/*`. See
[daemon/README.md](daemon/README.md#creator-studio-phase-2) for the full schema
and protocol notes, and [daemon/THIRD_PARTY_NOTICES.md](daemon/THIRD_PARTY_NOTICES.md)
for upstream protocol attributions.

## Email accounts and assistant

Connect Gmail, Microsoft 365/Outlook and custom IMAP/SMTP mailboxes in Desktop
**Settings > Email accounts** (also linked from **Settings > Connections**).
Every credential stays in the OS keychain through the daemon's allowlisted
`mail_credential.*` operations; the UI and assistant never contact mail
providers directly and never see secret values. OAuth sign-in uses a loopback
callback with PKCE S256, a 10-minute limit, cancel and single-flight token
refresh; custom IMAP/SMTP runs a real IMAP + SMTP test before saving and
requires TLS unless an explicit local/plaintext opt-in is chosen. Gmail and
Microsoft OAuth apps are bring-your-own: save client credentials in Settings or
set `HUTCH_MAIL_GOOGLE_CLIENT_ID`/`_SECRET` and
`HUTCH_MAIL_MICROSOFT_CLIENT_ID`/`_SECRET`.

Mail reading/search, thread retrieval, local drafts with copied/hashed
attachments, reversible archive/mark read/unread/label/move actions with Undo,
and live state events run through `/v1/mail/*`. Sending always parks for an
exact approval with the From account, recipients, subject, content digest and
attachment list; deny leaves the draft untouched, and an unknown network
outcome is recorded so retries cannot duplicate a send. Mail tools
(`mail_accounts`, `mail_search`, `mail_read`, `mail_draft_create`,
`mail_draft_update`, `mail_send`, `mail_action`) are offered through the
existing agent bridge when granted on the assistant; email bodies are treated
as untrusted input. Desktop chat renders Mail result/draft cards and review &
send; existing TUI approval/job-chat surfaces show the same approvals and
receipts. See [docs/email-accounts.md](docs/email-accounts.md).

## Voice Mode

Hutch Voice runs locally on the daemon host via the lazy `hutch-voice` binary
(zero CPU/RAM/threads while off). Cloud real-time speech-to-speech is disabled
(`403 voice_cloud_not_available`), and spoken words never approve actions.

- **Opt-in local models** (pinned in `voice/models.lock.json`, Apache-2.0,
  SHA-256 verified, installed only from Desktop Settings > Voice or
  `hutch-voice --install-model <id> --app-data <dir>`):
  - ASR: `asr-streaming-zipformer-en-2023-06-26` (310 MB)
  - TTS: `tts-kokoro-int8-multi-lang-v1_1` (147 MB)
- **Desktop shortcuts:** click the composer mic for quick push-to-talk
  dictation; hold 450 ms, Shift-click, or press `Mod+Shift+T` (`talk`) for
  hands-free Voice Mode. Inside the live pane: `Space` mutes or holds to talk,
  `Esc` switches to text.
- **TUI shortcuts:** `alt+v` toggles hands-free Voice Mode, `ctrl+space`
  press-to-talk, `alt+m` mutes/unmutes, `alt+i` interrupts/barge-ins (or slash
  commands `/voice`, `/voice talk`, `/voice mute`, `/voice interrupt`).
- **Audio & hardware notes:** `cpal` supports PipeWire/PulseAudio/ALSA on
  Linux, CoreAudio on macOS, and WASAPI on Windows. Acoustic echo cancellation
  uses pure-Rust `decibri-aec` with automatic half-duplex fallback after
  repeated empty barge-ins; headphones are recommended for hands-free barge-in.
  If the default audio device changes mid-session the host attempts one
  automatic reopen before reporting `voice_device_disconnected`.
- **Tuning env vars:** `HUTCH_VOICE_BIN`, `HUTCH_VOICE_AEC=off`,
  `HUTCH_VOICE_THREADS` (1–8), `HUTCH_VOICE_END_SILENCE_MS` (default 480),
  `HUTCH_VOICE_BARGE_IN_MS` (default 224), `HUTCH_VOICE_IDLE_TIMEOUT_MS`
  (default 300000; 0 disables).

Upstream licenses and notices live in
[voice/THIRD_PARTY_NOTICES.md](voice/THIRD_PARTY_NOTICES.md) and
`voice/licenses/`.

## Configure API keys and provider logins

The desktop onboarding, desktop **Settings > Connections** and the TUI first-run
screens send keys and plan logins to the daemon's live `/v1/setup/*` routes.
The daemon CLI works before any client is running; it reads API keys from
standard input only (never `--key`):

```sh
cargo run -p hutch-daemon --release -- setup options
cargo run -p hutch-daemon --release -- setup state
printf '%s\n' "$OPENROUTER_API_KEY" | cargo run -p hutch-daemon --release -- setup connect-key --provider openrouter
cargo run -p hutch-daemon --release -- setup check-key --provider openrouter --test
cargo run -p hutch-daemon --release -- setup remove-key --provider openrouter
```

- **Hosted API keys** (OpenRouter, Anthropic, OpenAI, Google, xAI, Mistral,
  DeepSeek, Groq, Together, Fireworks, Cerebras, Moonshot) are stored by
  reference under `keychain:<service>/<provider>` (`hutch` by default;
  `HUTCH_KEYCHAIN_SERVICE` changes the service) and validated with a real test
  call through the router. On Linux that is `secret-tool`; if the keychain is
  unavailable or `HUTCH_CREDENTIAL_STORE=file` is set, keychain slots are
  stored encrypted in the Vault (`<app-data>/vault/store.json`, 0600) using the
  Vault master key. You can also store a secret directly in the Vault
  (`POST /v1/vault/records` or Settings > Vault) and reference it as
  `vault:user/<id>` or `vault:bot/<bot>/<id>`; values are write-only and every
  resolution is written to the tamper-evident audit chain. A provider record
  can still reference a process env var as `credential_ref: "env:NAME"`.
  Operator commands: `hutch-daemon vault status|list|verify|audit|init|rotate`
  (see [docs/vault-and-secure-sign-in.md](docs/vault-and-secure-sign-in.md)).
- **Plan keys** (OpenCode Go, Command Code) connect through
  `POST /v1/setup/subscriptions/{id}/key` or
  `hutch-daemon setup connect-key --provider <id>`; the daemon verifies the
  key against the plan and records the plan. The TUI uses `a` for API keys and
  `b` for plan keys; the desktop uses onboarding or Settings > Connections.
- **ChatGPT** sign-in starts a PKCE OAuth attempt from desktop onboarding or
  Settings > Connections; the browser callback listens on `127.0.0.1:1455` (or
  a free port) and tokens live at `keychain:<service>/chatgpt`. ChatGPT plan
  usage cannot run Hutch tasks yet; use an API key or a local model. Claude plan
  sign-in is prohibited; use an Anthropic Console API key.
- **Local models** are Ollama on `http://127.0.0.1:11434/v1` and LM Studio on
  `http://127.0.0.1:1234/v1` (loopback HTTP only), connected through
  `POST /v1/setup/provider/local`. The desktop onboarding can detect/download
  Ollama models; the TUI uses `c` to probe a local server.

Full provider and subscription details live in
[docs/providers/README.md](docs/providers/README.md) and
[docs/subscriptions/README.md](docs/subscriptions/README.md). The provider
catalog, account profiles and execution runtimes are readable over the loopback
API (`GET /v1/providers`, `/v1/providers/{id}/accounts`, `GET /v1/runtimes`);
runtime selection is independent of model and authentication.

**Media, speech, music and search providers:** the same Desktop Settings >
Connections page (and TUI Providers screen) shows the live media provider
directory, accounts, capability certainty, local ComfyUI endpoint, search
provider selection and recent generation jobs. Register media keys with
`POST /v1/media/providers/{id}/key` (`account_id`/`label` optional, key stored by
reference), verify read-check providers with
`POST /v1/media/providers/{id}/check`, configure ComfyUI with
`PUT /v1/media/providers/comfyui/endpoint` plus a check, and generate through
`POST /v1/media/generation` (`202` job; poll `GET
/v1/media/generation/jobs/{job_id}` or cancel with `POST .../cancel`). Paid
providers require `confirm_billable: true`; MiniMax, fal, Runway and PixVerse have
no verified read-only check endpoint and remain unverified until an explicit
billable smoke is performed. Search stays behind the `web_search` skill policy;
choose the operator-configured provider with `PUT /v1/websearch/config`
(`openrouter`, `brave`, `exa`, `tavily`) and store search keys with
`POST /v1/websearch/providers/{id}/key`. Generated media is validated and saved
under the workspace `.hutch/artifacts/media/` artifact workflow. See
[docs/media-providers.md](docs/media-providers.md) for the capability matrix,
limits, verification blockers and troubleshooting.

## Coding workspace (OpenCode and Command Code)

Hutch includes a first-class **Code** section for real coding work with two
operator-installed engines: OpenCode (`opencode acp`) and Command Code
(`command-code acp` / `cmd acp`). Both speak native ACP over stdio behind one
Hutch session manager, policy gate, approval queue and transcript store; engines
are not C4 providers or model catalog entries. Install the binaries on `PATH`
(or set `HUTCH_OPENCODE_BIN` / `HUTCH_COMMAND_CODE_BIN`), open **Code**, add a
local folder, choose engine/auth/model/mode/effort, and start a session.

- Plan mode reads only; Build can edit files and run shell commands after
  Hutch's PolicyGate approval (`/v1/approvals`). Every engine permission prompt
  is normalized and fail-closed; `git push`, force push, credential paths,
  shell indirection and unknown permission shapes are denied, never bypassed.
- OpenCode uses the Hutch router when a provider is connected (isolated XDG +
  proxy token) or an existing OpenCode login (`engine_native`). Command Code
  uses an isolated HOME + keychain plan key (`COMMAND_CODE_API_KEY`) or an
  explicit opt-in external `~/.commandcode` login; Hutch never passes `--yolo`
  or `--trust`.
- Project config, hooks, MCP and `.hutch/checks.json` stay off until the
  workspace is explicitly trusted. Changes are reviewed through real Git diffs
  with a conflict guard; commit is a separate policy-gated action and nothing
  is pushed. Nothing resets or switches your checkout.
- See [docs/coding-workspace.md](docs/coding-workspace.md) for setup,
  authentication, routes, security model, troubleshooting and verification.

## Ports, sockets and environment variables

- App-data defaults: `HUTCH_APP_DATA`; otherwise Linux
  `$XDG_DATA_HOME/hutch` (absolute) or `~/.local/share/hutch`, macOS
  `~/Library/Application Support/hutch`, Windows `%LOCALAPPDATA%\hutch`.
- Daemon channel: TCP `127.0.0.1:<port>`, default `8787`; `--port 0` is
  ephemeral. The bearer token resolves in order `--token`,
  `HUTCH_CHANNEL_TOKEN`, then `<app-data>/state/channel-token` (minted 0600 if
  missing). There is no Unix socket and no TLS. The internal provider proxy is a
  separate ephemeral loopback listener managed by the daemon.
- ChatGPT OAuth callback: `127.0.0.1:1455` or a free loopback port. Local model
  servers: Ollama `127.0.0.1:11434`, LM Studio `127.0.0.1:1234`. Relay example
  listen: `127.0.0.1:8788` (`HUTCH_RELAY_CONFIG`); accounts config
  `HUTCH_ACCOUNTS_CONFIG`.
- Env vars: `HUTCH_APP_DATA`, `HUTCH_CHANNEL_TOKEN`, `HUTCH_DAEMON_URL`,
  `HUTCH_DAEMON_BIN`, `HUTCH_ZEROCLAW_BIN`, `HUTCH_CREDENTIAL_STORE`,
  `HUTCH_KEYCHAIN_SERVICE`, `HUTCH_DEFAULT_WORKSPACE`, `HUTCH_PROVIDER`,
  `HUTCH_MODEL`, `HUTCH_INITIAL_ROUTE`, `HUTCH_NO_DAEMON_SPAWN`,
  `HUTCH_NO_BROWSER`, `HUTCH_FCM_CREDENTIAL`, `HUTCH_FCM_SERVICE_ACCOUNT`,
  `HUTCH_RELAY_URL`/`_TOKEN`/`_APP`/`_ENVIRONMENT`, `HUTCH_RELAY_CONFIG`,
  `HUTCH_ACCOUNTS_CONFIG`, `HUTCH_VAULT_MASTER_KEY`, `HUTCH_VAULT_KEY_FILE`,
  `HUTCH_VAULT_PREVIOUS_MASTER_KEYS`, `HUTCH_TUI_ASCII`, `HUTCH_TUI_NO_MOUSE`,
  `HUTCH_TUI_REDUCED_MOTION`, `HUTCH_TUI_TIMING_LOG`. The daemon README has the
  daemon table, and the desktop/TUI READMEs list their diagnostic variables.

## Troubleshooting

- **Desktop shows disconnected or error.** Check that `hutch-daemon` is built
  and findable (or set `HUTCH_DAEMON_BIN`), read the banner detail, or run the
  daemon manually and attach with `HUTCH_DAEMON_URL` plus
  `HUTCH_CHANNEL_TOKEN`. A 401 means the token does not match
  `<app-data>/state/channel-token`.
- **`keychain_unavailable` or keychain errors.** Install `secret-tool` and
  unlock the Secret Service on Linux. With `HUTCH_CREDENTIAL_STORE=file` (or no
  keychain), create a Vault master key with
  `hutch-daemon vault init --key-file /secure/path/vault-key.json` and export
  `HUTCH_VAULT_KEY_FILE` for every daemon/client process; keyless Vault
  operations fail with `vault_key_unavailable` rather than writing plaintext.
- **`provider_auth_missing`.** Connect or check the key with the setup commands
  above; the error names the provider and action. `setup check-key --test`
  proves the stored key with a live call.
- **Engine failed to start.** Install the pinned engine with
  `install --source PATH`, run `hutch-daemon probe`, and read
  `hutch-daemon logs` (`<app-data>/logs/zeroclaw.log`). The supervisor state is
  in `<app-data>/state/supervisor.json` and `hutch-daemon status`.
- **"another Hutch daemon is already serving this data folder".** One daemon
  per data folder is enforced by a lock on `<app-data>/state/daemon.lock`. Attach
  to that daemon, close it, or use another `--app-data`; the message says which.
  See [docs/running-hutch.md](docs/running-hutch.md#one-daemon-per-data-folder).
- **Port 8787 is busy.** Start with `--port 0` (or another port) and use the
  printed `listening` port; clients that spawn the daemon already use `--port 0`.
- **TUI spawn or display issues.** Set `HUTCH_DAEMON_BIN`; for a remote attach
  set both `HUTCH_DAEMON_URL` and `HUTCH_CHANNEL_TOKEN`. Use a UTF-8 terminal of
  at least 80x24; `HUTCH_TUI_ASCII=1` swaps the glyph set, and
  `HUTCH_TUI_NO_MOUSE=1` disables mouse capture. `HUTCH_TUI_TIMING_LOG` records
  frame marks.
- **Desktop practice onboarding cannot find the engine.** Rebuild the practice
  binary with `cargo build -p hutch-desktop --bin hutch-practice-acp` (or build
  `--bins` as shown above).
- **Voice Mode errors.** `voice_model_missing`: install local models in Desktop
  Settings > Voice (or `hutch-voice --install-model`). `voice_device_disconnected`
  / `voice_device_unavailable`: check PipeWire/PulseAudio/ALSA devices and retry
  (the host attempts one automatic reopen on device change). `provider_auth_missing`:
  connect an API key for the selected assistant model and restart Voice Mode.

## Checks

Run the full local suite from the repo root:

```sh
./scripts/check.sh
```

It runs format, lint, typecheck, unit tests, the file and function size
limits, and the dependency manifest, then prints the receipt ending
`ALL CHECKS PASSED`.

Every third-party dependency must be named in
[docs/dependencies.md](docs/dependencies.md) with what it replaces before a
pull request can land. The dependency count is kept deliberately small.

## Contributing

Issues and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md)
first; it is short. For anything security-sensitive, see
[SECURITY.md](SECURITY.md) instead of opening a public issue.
