# daemon

Hutch's local daemon core: the long-running service that supervises the
ZeroClaw daemon, owns run lifecycle and the transcript store, and serves the
versioned C1 client API. Product code lands here from S1.3 onward.

Not here: policy decisions (`policy/`), contract definitions (`contracts/`), or
any client UI (`clients/`).

## Build, run and configuration

To run a daemon together with the terminal and desktop apps, see
[docs/running-hutch.md](../docs/running-hutch.md). There is one daemon per
data folder: `serve`, `probe` and `update` take an exclusive lock on
`<app-data>/state/daemon.lock` before they open the transcript, and a second one
on the same folder exits with status 1 and says which daemon holds it (pid, port,
and whether it can be attached to). The lock is released when the holder exits
for any reason, including `kill -9`, so a crash never blocks the next start. Two
folders never block each other.

Prerequisites: Rust 1.96 (pinned by `rust-toolchain.toml`), `curl`, `openssl`,
a pinned ZeroClaw 0.9.0 binary for agent runs, and on Linux `secret-tool` plus
a running unlocked Secret Service (or `HUTCH_CREDENTIAL_STORE=file`). Build,
install the pinned engine once, then serve:

```sh
cargo build --release -p hutch-daemon
cargo run -p hutch-daemon --release -- install --source "$(command -v zeroclaw)"
cargo run -p hutch-daemon --release -- serve
```

`serve` binds `127.0.0.1:8787` by default, or an ephemeral port with
`--port 0`, and prints `{"event":"listening","port":N}` on stdout. When a
pinned engine is installed (or `--source PATH` installs one first), `serve`
starts it before printing the listening line; a start failure is recorded in
`state/supervisor.json` and reported by `/v1/daemon/status` instead of
aborting the channel. Other flags:
`--app-data PATH`, `--source PATH` (install/use the pinned engine),
`--config-dir PATH`, `--token TOKEN`, `--provider P`, `--model M`,
`--no-health`. Run `hutch-daemon help` (or `cargo run -p hutch-daemon --
help`) for every subcommand; `setup` manages keys before a channel is up.

- **App-data:** `HUTCH_APP_DATA` overrides everything. Otherwise Linux uses
  `$XDG_DATA_HOME/hutch` (absolute) or `~/.local/share/hutch`, macOS
  `~/Library/Application Support/hutch`, Windows `%LOCALAPPDATA%\hutch`.
  Transcripts are `<app-data>/transcript/events.jsonl`, engine log
  `<app-data>/logs/zeroclaw.log`, supervisor state
  `<app-data>/state/supervisor.json`, installed pin `<app-data>/installed.json`.
  The single-daemon lock is `<app-data>/state/daemon.lock`; the holder also
  writes `<app-data>/state/daemon.json` (`pid`, `role`, `port`, `shareable`, no
  secret) so a refused command can name it; `role` is `serve`, `probe` or
  `update`. That file is only a hint and can outlive a crashed holder (a refusal
  ignores a record whose pid is gone on Linux); the lock is the authority. `shareable` is true when the holder
  uses the token file, so another client that can read the file can attach.
  The lock needs a local file system: on one without file locking the daemon
  refuses to start rather than run unprotected. Only `serve`, `probe` and
  `update` take it (`update` also refuses if `supervisor.json` names a live
  process, which catches a daemon from a build that predates the lock). These do
  not: `install`, and the subcommands that open the transcript (`mcp`,
  `memory`, `policy`, `proposals`, `provider`, `setup`, `skills`, `websearch`,
  and the readers `runs`, `run`, `rollups`). `handoff` asks the running daemon
  instead. The store re-reads the
  end of the transcript before each append, but two processes writing at once
  has not been tested, so do not run the writing ones while a daemon serves the
  folder, and never run `install` then. A daemon killed with `kill -9` leaves no
  stale lock, but an engine process it was supervising is not adopted or
  stopped by the next daemon.
- **Channel and token:** loopback HTTP only at `127.0.0.1:<port>` (no Unix
  socket, no TLS, no WebSocket; live runs use SSE at `/v1/runs/{id}/events`).
  Every `/v1/*` route requires `Authorization: Bearer <token>`; `GET /healthz`
  is unauthenticated. Token resolution order: `--token`, `HUTCH_CHANNEL_TOKEN`,
  then `<app-data>/state/channel-token` (minted 0600 if missing; concurrent
  first mints share the first token). Daemons spawned by a client watch
  `HUTCH_PARENT_PID` and stop their supervisor if the client vanishes. The
  variable must name the spawning process as seen in the daemon's own PID
  namespace; a launcher that starts the daemon in a container or other
  namespace should leave it unset.
- **Leases:** other clients may use a daemon that a client started. This is the
  protocol a client follows to do it: when it attaches it writes
  `<app-data>/state/leases/<its pid>` containing the daemon's pid (written to
  `.<its pid>.tmp` first and then renamed, so the daemon never reads half a
  file), and it removes the file when it quits. Once the client that started the
  daemon is gone, the daemon checks that folder every second and runs for as long
  as any lease holder is there, so the first client closing does not take the
  others' service away. A lease for another daemon is not counted (and is left
  for its writer to replace); a lease whose process is gone, or a temporary file
  whose writer is gone, is removed. It stops only on proof, so a process or a
  folder that cannot be checked counts as present. The pid is judged in the
  daemon's own PID namespace, exactly like `HUTCH_PARENT_PID`: a client in
  another namespace (a container, a sandbox) must not lease, because its pid
  would be read in the wrong namespace. A daemon started with no
  `HUTCH_PARENT_PID` is run by a person and ignores leases. It is a folder and
  not a route so that the client API contract is unchanged and no token is
  needed; the file holds nothing secret. The client side of this (find a daemon,
  attach with a lease, or start one that can outlive the client) is the
  `hutch-attach` crate in `clients/attach`, shared by the TUI and the desktop app.
- **Exit status 75:** `serve` exits with 75 (`EX_TEMPFAIL`, "try again") when it
  was refused because another command holds the data folder. That is not always
  a daemon you can attach to: the holder may be `update` or `probe`, or a daemon
  that has not finished starting. So a client that sees 75 looks again at
  `state/daemon.json` (a `serve` holder with a port and `shareable: true`),
  attaches if one is ready, and otherwise waits and retries until its own
  deadline. Any other failure exits 1.
- **Config migration:** `router.json` and provider records written under any
  supported legacy C4 version (`1.0.0`) upgrade in place to `1.1.0` on first
  load, preserving user providers, keys, notes, context management and
  settings; the upgrade is idempotent and unknown versions are refused with a
  clear error. All writers emit `1.1.0`. Current and legacy C4 versions plus
  C3 transcript versions live in `daemon/src/versions.rs` (policy config
  versions in `policy/src/lib.rs`) and are gated against the contracts,
  generated tokens and conformance records by `scripts/check_versions.py`.
- **Credential storage:** `keychain:<service>/<provider>` through `secret-tool`
  on Linux, or the authenticated Vault store at `<app-data>/vault/store.json`
  when the keychain is unavailable or `HUTCH_CREDENTIAL_STORE=file` (requires
  `HUTCH_VAULT_MASTER_KEY`, `HUTCH_VAULT_KEY_FILE` or the keychain
  `service=hutch, provider=vault-master` entry). `vault:user/<id>` and
  `vault:bot/<bot>/<id>` references resolve through the same Vault with kind and
  service enforcement; `env:<NAME>` still works directly. The old plaintext
  `secrets/credentials.json` is no longer read. `HUTCH_KEYCHAIN_SERVICE`
  defaults to `hutch`.
- **Setup and provider env:** `HUTCH_DEFAULT_WORKSPACE` sets the default
  workspace folder. FCM credentials use `HUTCH_FCM_CREDENTIAL` (default
  `env:HUTCH_FCM_SERVICE_ACCOUNT`). Relay registration uses
  `<app-data>/relay.json` or `HUTCH_RELAY_URL`, `HUTCH_RELAY_TOKEN`,
  `HUTCH_RELAY_APP`, `HUTCH_RELAY_ENVIRONMENT`.
- **Troubleshooting:** `GET /healthz` checks liveness; use the bearer token for
  `GET /v1/daemon/status`. `hutch-daemon status` prints the supervisor state
  file and `hutch-daemon logs` tails the engine log. Port 8787 in use: start
  with `--port 0` and use the printed port. `keychain_unavailable`: install
  `secret-tool`/unlock the Secret Service, or set `HUTCH_CREDENTIAL_STORE=file`
  together with a Vault master key (`hutch-daemon vault init --key-file PATH`
  and `HUTCH_VAULT_KEY_FILE`). `vault_key_unavailable`: the Vault store exists
  but the key source is missing; restore the key, do not create a new one beside
  the store.
  Missing engine: rerun `install --source PATH` and `probe`; the supervisor
  reports readiness from the ACP `initialize` handshake.

## Vault and credential routes

- `src/vault/` — separate security domain: XChaCha20-Poly1305 envelopes with a
  random per-record data key wrapped under an HKDF-SHA256 key-encryption key,
  AAD bound to record id/owner/kind/revision; master keys from
  `HUTCH_VAULT_MASTER_KEY`, `HUTCH_VAULT_KEY_FILE` (a single 64-hex key or a
  `1.0.0` key-ring JSON with `active`, `keys`; file must be 0600 and outside
  app-data) or the OS keychain; missing keys never auto-generate. The store is
  `<app-data>/vault/store.json` (0600 in a 0700 folder) and the HMAC-chained
  audit log is `<app-data>/vault/audit.jsonl`. Short-lived revocable capability
  handles (`cap-...`) gate bot/agent resolution; metadata never implies
  plaintext and no route returns a stored value.
- Channel routes (bearer-gated, `/v1/vault`): `GET status`, `GET records`,
  `POST records` (write-only `value`), `GET/PATCH/DELETE records/{id}`,
  `POST records/{id}/revoke`, `POST verify`, `POST rotate`, `POST reload-keys`,
  `GET audit`, `GET/POST capabilities`, `DELETE capabilities/{id}`,
  `POST capabilities/revoke-run`, `POST capabilities/revoke-bot`,
  `POST capabilities/revoke-all`. Status codes: 400 invalid/unsupported,
  403 access denied/revoked/expired, 404 missing, 409 duplicate id,
  503 missing key/store busy, 500 corrupt ciphertext or tampered audit.
- CLI: `hutch-daemon vault status|list|verify|audit|init|rotate`. `init
  --key-file PATH | --keychain` generates and installs a master key (hex never
  printed); `rotate` rewraps every record and re-MACs the audit chain under the
  active key while keeping previous keys in the ring for staged rotation.
- `/v1/vault/*` is exposed in the desktop app under **Settings > Vault**
  (write-only secret entry, masked replace, revoke/delete, verify, rotate, audit
  history). See [docs/vault-and-secure-sign-in.md](../docs/vault-and-secure-sign-in.md)
  for the threat model, runbook, key backup and verification matrix.

## Supervisor (S1.3)

- `src/supervisor/` — install, start, stop, health check, update, log capture,
  and the intended-state machine. Readiness is always the ACP `initialize`
  result, never process existence. An exit is a failure only when the intended
  state was running; a requested stop is always clean.
- `src/main.rs` — the `hutch-daemon` CLI: `install`, `probe`, `update`,
  `serve`, `runs`, `run`, `rollups`, `policy`, `proposals`,
  `provider`, `bot`, `setup`, `memory`, `handoff`, `channel`, `skills`, `mcp`,
  `websearch`, `status`, `logs`, `version` (see `hutch-daemon help`).
- Pin: `src/supervisor/pin.rs` (ZeroClaw 0.9.0, commit `6c78ba5…`, 49,444,960
  bytes, SHA-256 `665ea13…`). The active and previous pins are recorded in
  `<app-data>/installed.json`; binaries live in `<app-data>/bin/`. The digest
  is verified on install/update and cached by size, mtime and change stamp
  (device, inode, ctime on Unix); starts stat-check the cache and re-hash only
  when it is stale or missing. The rendered ZeroClaw config is rewritten only
  when its content changes.
- Logs: `<app-data>/logs/zeroclaw.log`, exposed through the supervisor and the
  `logs` command. See "Build, run and configuration" above for app-data
  defaults and overrides.
- Scripted evidence against the real pinned binary:
  `scripts/check_supervisor.py crash` and
  `scripts/check_supervisor.py metrics`.

## Agents (agents, bots and conversations, phase 1)

- Every agent (`bots/<id>.json`, the main agent always) renders its own
  ZeroClaw block: `[agents.<id>]`, its own provider entry
  `[providers.models.custom.hutch_<hex of id>]` pointing at the proxy, and its
  own risk profile with `workspace_only = true`. A run opens its session with
  `agentAlias = <id>` and the agent's workspace as `cwd`, which ZeroClaw uses
  as the file and shell jail (`src/provider/zeroclaw.rs`,
  `src/supervisor/agents.rs`). An agent created after the engine started is
  loaded by restarting the engine while no other run is live.
- Proxy authentication: the provider proxy refuses any request whose bearer
  token Hutch did not mint (`401`). Each agent's token is minted at every engine
  start and reaches ZeroClaw only through its environment
  (`ZEROCLAW_providers__models__custom__hutch_<hex>__api_key`); it never enters
  `config.toml`, a log or the transcript. A coding run gets its own token for
  its lifetime. Only SHA-256 digests are held (`src/provider/proxy/attribution.rs`).
  Attribution is keyed by agent, so one agent has at most one live run
  (`409 agent_busy`); the old daemon-wide slot is gone.
- A run for an agent id with no config is refused (`404 unknown_bot`) rather
  than run on the main agent with no tool scoping; a missing workspace folder is
  `409 workspace_missing`.
- Lifecycle: `<app-data>/bot-state/<id>.archived.json` marks an archived agent
  (`src/bots/lifecycle.rs`). Archiving revokes the agent's token, cancels its
  live turn, drops it from the next engine config and skips its scheduled and
  triggered firings; memory and history stay. Origin (`user`, `template`,
  `clone`, `package`) is part of the bot config from schema 1.1.0; 1.0.0 files
  load as user agents.
- Routes: `/v1/agents`, `/v1/agents/{id}`, `/v1/agents/{id}/clone`,
  `/v1/agent-templates` (C1 1.9.0, `src/channel/agents.rs`, `src/agents/`).
  `/v1/bots` answers with a `Deprecation` header.
- Evidence against the real pinned binary: `HUTCH_ZEROCLAW_BIN=... cargo test
  -p hutch-daemon --test zeroclaw_real -- --ignored --test-threads=1`, with the
  scripted model in `scripts/spike/p0_stub_model.py`. Phase 0 findings are in
  `docs/spike/P0-agents-sessions.md`.

## Conversations (agents, bots and conversations, phase 2)

- Storage: conversations are C3 1.6 store-scoped records (`conversation.*`,
  `participant.*`, `message.posted`, `turn.*`, `session.*`); the store assigns
  `conv_seq` per conversation and keeps an in-memory projection rebuilt at open
  (`src/store/conversations.rs`, `src/store/conversation_index.rs`). Agent
  changes through `/v1/agents` write `agent.*` records.
- `src/conversations/` decides who answers and when, never how: a posted
  message queues one turn per answering agent; the dispatcher thread starts a
  turn as an ordinary run (through `src/channel/conversation_runner.rs`) when
  its agent is free, and turns the run's `run.ended` into the agent's reply and
  `turn.ended`. An agent answers one turn at a time across conversations
  (attribution is per agent); 20 turns may wait per agent per conversation.
  Turns an earlier daemon left open are ended at start (`dropped` or `error`).
- Sessions: `src/supervisor/sessions.rs` reuses a conversation's live
  ZeroClaw session, reopens a saved one with `session/load` after an idle close
  or restart (replayed `session/update`s are counted and dropped before ingest),
  replaces one that cannot reload and seeds the new session with the last six
  messages. One-turn runs close their session at the end. At most four sessions
  are open by default (`set_session_cap`, up to ZeroClaw's 10); the least
  recently used idle one is closed to make room. Conversation sessions idle for
  15 minutes close within 20.
- Runs: the tracker holds every live run, so `POST /v1/runs` and the scheduler
  no longer refuse with `409 run_active` while another agent runs. A cancel that
  arrives before the prompt is sent stops the run instead of reaching an idle
  session (`src/supervisor/turn.rs`). A conversation turn tells the proxy its
  conversation id, so plan-route session headers stay the same across turns.
- Channels and routines: a Telegram or email message posts into the peer's
  `channel` conversation (`src/channels/jobs.rs`), and schedules and triggers
  post into the agent's `routine` conversation (`src/scheduler/run_bridge.rs`).
  Both start at once when the agent is free and otherwise wait in the queue
  instead of being refused or skipped; a routine waits at most 30 minutes, and
  a second firing while one waits is skipped (`already_queued`). A message
  while a job waits for an approval is still refused, so a channel reply can
  never be taken as the decision.
- Approvals and channels: ACP `session/request_permission` payloads are parsed
  by `src/policy/bridge/permission.rs` (explicit `rawInput.tool` / toolCall
  `name` / `_meta.zeroclaw.toolName`, ZeroClaw `file_write`/`file_edit` shapes,
  fail-closed otherwise), parked through `PolicyGate`/`PolicyQueue`, and
  settled by `POST /v1/approvals/{id}/decision` or the Telegram callback
  adapter in `src/channels/{telegram,telegram_api,telegram_approval,telegram_callback,prompts,approval_prompt}.rs`.
  Telegram config is `<app-data>/channels/config.json` schema 2 with
  `paired_user_id`, authorized private `chat_id` and `approval_alerts`; the bot
  token resolves through the credential seam (`channel_credential.*`) and never
  enters config or logs. See `docs/approvals.md`.
- Import: `POST /v1/conversations/import` turns the desktop's `chats.json` and
  the TUI's run-derived chats into conversations once (`src/conversations/import.rs`).
- Budget: at 22,200 records startup p95 is 165 ms, the list 1.2 ms and a post
  0.5 ms (`docs/performance/2026-12-27-conversations.md`,
  `scripts/perf/conversations_budget.py`). The real engine answers a follow-up
  with its full history after a daemon restart (`tests/zeroclaw_real.rs`).
- Routes: `/v1/conversations`, `/{id}`, `/{id}/messages`, `/{id}/cancel`,
  `/{id}/events`, `/import` (C1 1.9.0, `src/channel/conversations.rs`,
  `src/channel/conversation_events.rs`).
- Groups (C1 1.10.0, C3 1.7.0): 2 to 8 agents with a lead and a mention rule
  (`src/conversations/group.rs`, `src/conversations/mentions.rs`). A message
  goes to the agents it mentions, else the lead (or nobody under
  `mentions_only`); an agent's mention hands the next agent a turn for at most
  three rounds per person's message. Each agent keeps its own engine session;
  its prompt carries what was said since it last spoke. Every group turn's run
  starts with the origin `conversation:<id>:<message id>`, and policy reads that
  person's message as the stated intent (`src/policy/evaluate.rs`), so another
  agent's words never become intent. `/{id}/participants` adds and removes
  agents; the lead cannot leave.
- Hand-off (C1 1.10.0): `POST /v1/conversations/{id}/handoff {agent_id, task,
  item_ids}` opens a `job` conversation (`parent_id` the source) and posts the
  task as the person's message, with only the declared messages appended to
  the agent's prompt (`Handoff::resolve` rules, at most 20 items and 64 KiB).
  The job turn runs through the engine, tools and policy like any turn; its
  stated intent is the task, and its run keeps the `hutch:handoff` record
  (`src/conversations/handoff.rs`). `hutch-daemon handoff --conversation ID
  --agent ID --task TEXT --item MESSAGE_ID` calls this route; the old `--chat`
  form, which called the provider with no tools or policy, is gone.
- Allowed browser sites (C1 1.18.0, bot config 1.3.0): `allowed_domains`
  holds up to 200 normalized hosts with `include_subdomains` and `added_at`
  in the agent's capability grant. It narrows the global `policy.json`
  domain allowlist and can never widen it: `PolicyGate` receives the grant as
  `CheckInput.allowed_domains` for `hutch.computer_*` decisions and the
  egress proxy reloads both lists on every request (`src/bots/domains.rs`,
  `src/channel/computer_sites.rs`, `policy/src/targets.rs`; see
  `docs/computer-use/agent-sites.md`).
- Delegation (C1 1.10.0, C3 1.7.0, bot config 1.2.0): `delegates` lists up to
  three agents an agent may hand a sub-task to (`src/bots/delegates.rs`; a
  delegate is never wider than the agent listing it). The engine config gives
  such an agent `delegates` in bounded mode and `delegation_policy.mode =
  "allow"`, every agent `delegate_same_risk_profile = false`, and the runtime
  profile `max_delegation_depth = 2` (`src/provider/zeroclaw.rs`). Each
  `delegate` call is decided by the delegation gate
  (`src/policy/delegation_guard.rs`): on the list, active, not busy elsewhere,
  not wider, at most three at once, inside the turn, readable. An allowed call
  binds the delegate's proxy token to the delegating run, so its model calls
  bill that run and stop with its cancel (`provider/proxy/attribution.rs`).
  `delegation.started` comes from policy and `delegation.ended` from ingest
  (`src/channel/ingest/delegation.rs`). Verified on the real engine
  (`tests/zeroclaw_delegation.rs`).

## Transcript store (S1.4)

- `src/store/` — the append-only C3 store. One JSON record per line at
  `<app-data>/transcript/events.jsonl`; `store_seq` is assigned by the store and
  fsynced on run boundaries/coalesced intervals, and the file is never
  rewritten. Every C3 event type is validated against the frozen schema; a
  record that cannot be mapped is stored as an explicit `unmapped` record with
  its full source entry, never dropped. ACP streaming deltas are coalesced into
  bounded synthetic updates instead of one record per token.
- `src/store/read.rs` and `src/store/join.rs` — the read projections: run list,
  run detail with events and explicit unmapped entries, the sequence join from
  approvals to tool calls (never by id), and one receipt shape for both a
  standalone denial and an embedded execution.
- `src/store/cost.rs` and `src/store/rollup.rs` — Hutch-computed costs in
  integer picodollars. A model or endpoint with no price is unknown-cost
  (`computed_usd: null`), never zero-cost. Rollups are per run, per day and per
  bot, computed from the stored cost records.
- Supervisor binding: `Supervisor::begin_run(PromptTurn)` admits one prompt
  turn, writes `run.started`, and terminal tracker states append `run.ended`.
  An interrupted run is `run.ended` with `stop_reason: error` and
  `source.ref: supervisor:interrupted`, plus an explicit unmapped transition
  record carrying the supervisor's detail, so the read API reports
  `interrupted` from the store.
- Read surface: `hutch-daemon runs`, `run --run-id` and `rollups`. The legacy
  S0.4 replay parser and `zeroclaw_ledger` source kind were removed in Phase 2
  (the desktop evidence harness now seeds its own archived store fixture).
- No third-party dependency. The store uses the existing `src/json` parser and
  writer.

## Skills and MCP host (S1.10)

- Skills live in `<app-data>/skills/<skill-id>/` (default
  `~/.local/share/hutch/skills`): a `SKILL.md` with frontmatter (`name`,
  `description`, declared `allowed-tools` — a declaration, never a grant) plus
  instructions, scripts under `scripts/` (or listed in an optional `skill.json`),
  and optional `skill.json` config (`web_search` defaults to `false`; script
  `class`/`interpreter` declarations default to `execute`). The folder digest
  covers every file.
- The first-use gate is per skill and recorded in the append-only store as a
  session-scoped `unmapped` record (`source: hutch:skills`, session
  `skill-gate:<id>`) keyed by digest. Changing any file changes the digest and
  re-arms the gate. The UI test-client channel serves full contents before use:
  `GET /v1/skills`, `GET /v1/skills/{id}`, and `POST /v1/skills/{id}/gate` with
  the shown digest.
- Gated skills whose `skill.<id>.<script>` (or `skill.<id>`) tool is in a bot's
  S1.9 `tools` list enter the run's `skills` layer after system and memory.
  Script invocation is tool `skill.<id>.<script>`: `tool.proposed`, a C2
  decision through `PolicyGate::evaluate_action` with the bot tool set,
  allowlists, caps, profiles and approval lifecycle, then `tool.executed` with a
  receipt naming skill and script (or a standalone denial receipt).
- MCP servers are configured in `<app-data>/mcp/servers/<name>.json` with
  `transport: "stdio"`, `command`/`args`/`env`/`cwd`, a per-server bare-tool
  `allowlist`, optional `tool_classes` (default `other`, which parks) and
  optional `prices`. The host speaks newline-delimited JSON-RPC over stdio:
  `initialize`, `notifications/initialized`, `tools/list`, `tools/call`.
  Non-allowlisted tools are never offered and refusals are recorded (`hutch:mcp`
  unmapped records). Canonical tool names are `mcp.<server>.<tool>`; receipts
  name both (`mcp:<server>:<tool>`). A bot's S1.9 `tools` list must contain the
  exact name, and policy denies outside it.
- `web_search` wraps OpenRouter's `openrouter:web_search` server tool behind the
  same allowlist and C2 Network policy check. It is off by default per skill and
  enabled only where `skill.json` sets `web_search: true` and the bot's tools
  include `web_search`. The proposal card and transcript state plainly that web
  search sits outside Zero Data Retention routing. Search cost is written as its
  own `budget.tick` (`model: "openrouter:web_search"`) separate from model token
  cost, with per-result cost detail in a run-scoped `hutch:web_search` unmapped
  record; unknown price stays unknown (`pricing_available: false`,
  `computed_usd: null`) and parks `park_cost_unknown` under caps.
- CLI: `hutch-daemon skills <list|show|gate|run>`, `hutch-daemon mcp
  <list|tools|call|config>`, `hutch-daemon websearch ...`.
- Evidence: `cargo test -p hutch-daemon --test skills_view --test skills_task
  --test mcp --test web_search`.


## Approval-gated skill creation (S1.16)

- Proposals: a completed run (interactive, coding, scheduled, event-triggered,
  watcher-woken or channel-started) may hand over a new-skill draft folder
  (`SKILL.md` plus scripts), a skill file edit, or a memory file edit through
  `POST /v1/proposals` (or `POST /v1/runs/{id}/proposals`) and the
  `proposals submit` CLI command. A demonstration flow is the same request with
  `origin: "demonstration"` and ordered steps; the daemon renders the draft
  `SKILL.md` from the steps unless explicit files are given. Proposing appends
  a `hutch:proposals` unmapped record to the run's transcript.
- Waiting drafts live only in that transcript record: no file is created in
  `<app-data>/skills/` or `<app-data>/memory/` before approval. Every proposal
  parks through the S1.6 approval lifecycle with `approve_once` / `deny` only.
  The approval `command` field carries the readable rendering: the whole
  draft folder's contents for a new skill, a unified diff for an edit. The
  structured proposal diff matches S1.11's per-file/hunk/patch shape
  (`artifact_kind: "proposal_diff"`) and adds proposal metadata.
- Approving a new skill stages it outside the skills folder, renames the
  folder into place, and records `skill.write` tool events; an approved edit
  verifies the stored baseline sha256 first (stale edits fail closed) and
  writes atomically. A new skill is a normal S1.10 skill and starts behind its
  first-use gate. Denial or expiry (and withdrawal) writes no file and records
  a `hutch:proposals` disposed record. Proposal approvals outlive the run that
  proposed them and are not withdrawn by run end or daemon stop; they expire
  by their TTL.
- Memory edits ride the same proposal path and apply through S1.9's
  `memory.write` `tool.proposed` plus `tool.executed` transcript events
  (`bots::memory::apply_for_run`). `hutch-daemon memory write` now parks a
  memory proposal instead of writing directly.
- Run types: all non-private run types park and wait unapplied (unattended
  runs never auto-apply) and the proposal/approval names the originating run
  and run type. A private run cannot propose: `submit_proposal` checks the
  private registry before parsing any draft content and returns
  `private_proposal_refused` with no draft, no store record, no disk change
  and no checker call.
- Policy and intent checker: a proposal decision always parks (no allowlist
  or standing rule can auto-create a skill), and S1.13's intent checker votes
  once on the proposal's stated intent and draft content before the approval
  is recorded; a flag keeps the park with `park_intent_mismatch`, and approving
  records `intent_override`. Applying the approved bytes does not call the
  checker a second time. Direct ACP/coding file writes targeting
  `<app-data>/skills` or `<app-data>/memory` are denied by the policy guard;
  user hand edits outside the app remain untouched.
- Evidence: `cargo test -p hutch-daemon --test skill_proposals --test
  intent_checker`.

## Spend rollup route (Lane A follow-up)

- `GET /v1/spend` is a C1 **extension route** (C1 has no spend rollup route;
  contract amendment is friction for the amendments round, contracts/ is
  untouched). It reads only the transcript store and recomputes from budget
  ticks on every request, so a daemon restart loses no cached rollup.
- Response fields mirror the desktop spend groups: `available`, `source`,
  `provider_grouping`, `totals`, `runs`, `days`, `bots`, `providers` and
  `action_classes`. Each bucket has `scope`, `scope_id`, `limit_usd`,
  `remaining_usd`, `spent_usd`, `amount_usd`, `known_subtotal_usd`, `known`,
  `pricing_available`, `basis`, `priced_tokens`, `unpriced_tokens`,
  `cost_records` and `unpriced_records`.
- Private ticks are included in totals/bots/days/providers/action classes by
  construction and land in `other` for per-class caps (private runs store no
  `approval.requested`). They never expose a private run id: `runs` carries only
  run ids with a `run.started` record, and no content/entry fields are returned.
- Unknown stays unknown: a bucket with any unpriced tick reports `spent_usd`
  and `amount_usd` as `null`, `pricing_available`/`known` false, the unpriced
  counts/tokens, and the known priced subtotal in `known_subtotal_usd`; it is
  never folded into zero. Caps (`policy/spend.rs`), digest (`run_total`) and
  this route all call the shared `store/spend.rs` aggregation and `Total`
  arithmetic.
- Evidence: `cargo test -p hutch-daemon --test spend_route --test private_run`
  and `cargo test -p hutch-daemon --lib policy::spend`.

## Push proof (S3.1)

- `src/push/` — Android FCM HTTP v1 delivery for parked approvals plus the
  phone-origin bridge. A non-private approval park invokes a non-blocking park
  hook (`PolicyGate::set_park_hook`) that sends one FCM message per registered
  device on a worker thread. Private approvals live in `PrivateRuns`, never
  cross `PolicyGate::enqueue_and_notify`, and `PushService::notify_parked` also
  refuses any approval whose id/run id is private; a private run produces no
  token request and no push, proven by the integration test. Delivery failures
  never fail or block the park and are logged without keys, tokens or bodies.
- Payload: bot id (from the run, `proof` for test approvals), action class and
  the short human summary the approvals surface already produces, plus the
  approval id, expiry, action ids and `action_type_id` for the phone buttons.
  It never carries the command, target value, prompt or private content, and
  the registry list/registration responses never echo the FCM token. The
  registry lives at `<app-data>/push/devices.json` with 0600 permissions and
  fails closed if malformed.
- Credential: `HUTCH_FCM_CREDENTIAL` names a keychain or `env:` reference
  (default `env:HUTCH_FCM_SERVICE_ACCOUNT`) resolved through the existing
  credential store. The Firebase service-account JSON key is never in the
  repo, app data or logs. The OAuth2 JWT assertion is RS256-signed through the
  `openssl` CLI (no new crypto dependency; the key is a 0600 temp file removed
  by a drop guard), and HTTPS uses the existing curl transport. Access tokens
  are cached in memory until shortly before expiry.
- Channel extension routes (not in C1 yet; amendment candidate):
  `POST /v1/push/devices` registers an Android FCM token (platform `android`
  only; iOS answers `unsupported_push_platform` and waits for a Mac),
  `GET /v1/push/devices` lists redacted ids/platforms/timestamps, and
  `POST /v1/push/test` requires an Idempotency-Key (replay returns the same
  approval without resending) and parks a proof approval with no backend run
  (`run_id: "push-proof"`, `action.tool: "push.proof"`, same lifecycle and TTL,
  outliving a run only by its TTL). A proof approval never appears as a
  phantom run in `/v1/runs`.
- Phone origin: `POST /v1/approvals/{id}/decision` records
  `decided_by: "phone"` only from an Ed25519 signature whose device id is in
  the live registry (pairing and signed approvals below). The
  `X-Hutch-Client: android` header alone is refused `403
  phone_signature_required`; a bad signature is `403
  phone_signature_invalid`, an unpaired device is `403 phone_device_not_paired`
  and a replay is `409 decision_replayed`. `PolicyQueue::decide_with_rule` is
  reused unchanged, so a decision on an expired or already-decided approval
  changes nothing and returns `409 approval_decision_failed` (the C1 Approval
  JSON still omits `decided_by`; recorded as contract friction).
- APNs: the push-only relay forwarder sends APNs (`relay/src/provider/apns.rs`,
  `relay/README.md`). Daemon-direct iOS registration and APNs delivery remain
  deferred (`src/push/registry_file.rs`, `src/push/delivery.rs`).
- Auth and dev transport: no channel bind or auth change in this slice. The
  proof app reaches the daemon only through the loopback channel (adb reverse
  on Android) with the existing bearer token.
- Evidence: `cargo test -p hutch-daemon --test push_proof` (registration
  validation/redaction, parked-approval payload/privacy, phone-origin header,
  ten-of-ten simulated delivery loop with phone decisions, late/expired
  refusals, private-run no-push, idempotent proof trigger) and
  `cargo test -p hutch-daemon --lib push`. Live device proof and real FCM
  delivery remain blocked on the Android toolchain, phone and Firebase items
  named in `clients/mobile/README.md`.

## Pairing and signed approvals (S3.2)

- `src/push/pairing.rs` owns short-lived single-use pairing sessions: a random
  128-bit session id, a 10-character Crockford base32 code (50 bits from the
  OS CSPRNG) stored only as SHA-256, a 120 second TTL, one active session at a
  time, atomic single-use consumption and a five-wrong-attempt lock. The QR
  payload is `hutch-pairing-v1|<loopback base URL>|<session id>|<code>`; the
  loopback bearer token stays in the phone transport field, not the QR.
- `src/push/signing.rs` verifies Ed25519 signatures with `ed25519-dalek` over
  `hutch-approval-v1\n<approval id>\n<decision>\n<device id>\n<timestamp>\n<nonce>`.
  The timestamp must be within 60 seconds of the daemon clock and a used nonce
  is kept in a replay cache past that window.
- Device registry join: `DeviceRegistry` keeps one record per push token id
  and adds optional `public_key` (lowercase hex), `device_name` and `paired_at`.
  Pairing updates the token-derived record rather than creating a duplicate;
  the private key never exists on the daemon side, and the list views remain
  redacted (no token, no public key bytes).
- Channel extension routes (contract amendment candidates beside `/v1/push`):
  `POST /v1/pairing/sessions` (201 with `session_id`, `code`, `expires_at`,
  `qr`, plus `qr_svg` when the local `qrencode` tool is available; the
  payload is always present, so pairing still works without it),
  `POST /v1/pairing/complete` (consumes the code, pairs the public key
  and records `paired_at` plus an audit log line), `GET /v1/pairing/devices`
  (paired list) and `DELETE /v1/pairing/devices/{id}` (removes the record,
  revoking key and push token together).
- Phone origin: `POST /v1/approvals/{id}/decision` earns `decided_by: "phone"`
  only from a valid signature whose device id is in the live registry. The
  `X-Hutch-Client: android` header alone is refused `403
  phone_signature_required`; a bad signature or stale timestamp is `403
  phone_signature_invalid`; an unpaired or removed device is `403
  phone_device_not_paired`; an exact signed replay is `409 decision_replayed`.
  Verification runs before the existing `PolicyQueue::decide_with_rule` call,
  which is unchanged. Requests with no phone claim stay `client`.
- Unpairing takes effect at once: every signature check reads the live
  registry, and push delivery re-checks the registry before each send, so a
  removed phone's next decision is refused and it receives no further pushes.
- Evidence: `cargo test -p hutch-daemon --test push_proof` (pairing code
  reuse/lock/expiry, signed Approve and Deny as phone origin, unsigned claim
  refusal, replay refusal, forged/unpaired and removed key refusals, no push
  after removal) and `cargo test -p hutch-daemon --lib push`.

## Context management (Lane A follow-up)

- `src/provider/context/` transforms the outbound message history on the ACP
  proxy path (`Router::run_proxied` before `answer::upstream_body`). The stored
  transcript is never rewritten; a run with only layer one writes the same
  records as an unprocessed run.
- Layer one is deterministic. Leading `system` messages and the first
  non-system task message are kept intact. Any approval record or outcome
  message (markers such as `approval.requested`, `approval.decided`,
  `approval_id`, `policy.decision`) and its matching assistant tool call and
  tool result are pinned intact. The last 4 exchanges (assistant turn plus its
  tool results, including the paired user prompt when present) are kept. Tool
  observations outside those regions collapse to one line that keeps the tool
  call id, name, outcome (`ok` or `error`) and original byte count. Non-pinned
  tool outputs are capped at 4096 UTF-8 bytes with a visible
  `[truncated: kept=N of M bytes]` marker.
- Layer two fires when the estimated outbound size reaches
  `condense_threshold_fraction * model.context_length` (default 0.70, global
  optional `context_management.condense_threshold_fraction` in `router.json`,
  validated in `(0, 1]`). Estimated tokens are `ceil(UTF-8 bytes of the
  canonical JSON of the outbound messages / 4)`, a deterministic approximation
  of provider tokenizers; provider usage counts (`input_tokens`,
  `output_tokens`, `cached_input_tokens` in `budget.tick.cost`) remain the
  measured cross-check when present.
- The condenser makes one model call per chunk through the housekeeping route
  and transport (cheapest tier for non-private runs; the run's own model for
  private runs), records a `budget.tick` priced or honestly unpriced, and replaces the
  unsummarized middle with one summary block preserving goal, progress,
  remaining work, open approvals and state, plus critical files and failing
  tests for coding runs. Per-run in-memory state keyed by run id keeps each
  summarized span summarized, so a span is never condensed twice. Each new
  span emits one run-scoped unmapped `hutch:context` record with
  `event: "context.condense"`, threshold fraction and token count, before and
  after sizes, span hash and model used; run detail exposes it as an adjacent
  record for a future client meter. C3 has no condense event type and C1 has
  no context accounting field: both are named contract friction.

## Context hardening (Lane A follow-up)

- One outbound condense request body is hard-capped at 4096 estimated tokens
  (the landed deterministic bytes/4 estimate over the exact serialized HTTP
  body). A larger span is chunked oldest first with each chunk summary joining
  the running summary; no single condense request can be priced out of reach.
- Before each condense call the route's estimated cost (estimated input tokens
  plus the explicit output ceiling held against the allowance) is checked
  against the run's remaining budget: `min(per_run_usd - run spend,
  per_day_usd - day spend)` from the store (unknown spend refuses). A refusal
  shrinks the chunk. If even one message cannot fit, the run stops condensing
  in memory, records one plain-language `hutch:context`
  `event: "context.condense.blocked"` record (what is blocked, why, resumable
  from the store) and continues the main request. Provider billing wording is
  never copied into the record or surfaced; a housekeeping billing refusal
  records `first_check: "housekeeping_route"` with the check order starting at
  the housekeeping route.
- Non-private condenser calls use the cheapest available tier in router
  provider order (cheap first, then local) and never silently use the run's
  main model; with neither tier the condenser degrades blocked. Private runs
  keep the run's own pinned model and credential path, in memory only, with no
  second provider and only the private cost tick.
- Every outbound router prompt request carries an explicit `max_tokens`
  ceiling: route settings (main default 256, condenser 512, checker 180),
  clamped to the selected model's configured `max_output_tokens`.
- One budget policy per run: `router.json` refuses a `housekeeping` block that
  tries to pin a provider or model (top level or per step) with the reason
  named at load; housekeeping shares the run's policy caps.
- `GET /v1/housekeeping/routes` is the one daemon-side read exposing each
  effective housekeeping step's provider, model, tier, selection rule and
  shared budget, with the private exception documented, so a route divergence
  is visible in product data. Client display remains a later follow-up.
- Evidence: `cargo test -p hutch-daemon --test context_management` (including
  the chunks, budget/cap refusal, billing diagnostics, output ceiling,
  pin refusal and route-summary tests) and
  `cargo test -p hutch-daemon provider::request`.

## Harness follow-ups (Lane A, December 17, 2026)

### Anthropic cache-write accounting

- `provider/request.rs` parses Anthropic `usage.cache_creation_input_tokens`
  alongside cache reads and counts writes in total input tokens. When writes are
  positive, `provider/execute/` fetches the live rate sheet (`models.dev`) and
  prices them at `cost.cache_write`; a missing rate or failed fetch leaves the
  call unknown-cost, never priced at the prompt rate or zero.
- Runs record the measurement in a run-scoped `hutch:router` unmapped record
  (`event: "cache.write.measurement"`) carrying `cost_id`, provider, model,
  generation and endpoint, `cache_write_state` (`measured` or `unavailable`),
  `cache_write_tokens`, `cache_write_field`, `cache_write_rate_per_token`,
  `cache_write_rate_source`, `unpriced_cache_write_tokens` and
  `cache_write_cost_usd`. The budget tick's `computed_usd` includes the write
  cost and reconciles against that record together with the cost record's
  prompt, completion and cache-read prices.
- Contract limit: C3 `CostRecord` and `CacheMeasurementPayload` have no
  cache-write token or rate fields, C4 `Pricing` has no `cache_write_per_token`,
  and C1 `BudgetEntry` has no cache-write field. They are named v1.4 friction;
  this record is the explicit unmapped carrier until the amendment lands.
- Evidence: `cargo test -p hutch-daemon --test provider_cache_write` and
  `cargo test -p hutch-daemon --lib provider::request`.

### DeepSeek thinking-mode verification

- Tool-carrying requests use the ACP proxy path. `answer::upstream_body` clones
  the client body and rewrites only `model`, `max_tokens` and OpenRouter
  `usage`/`provider`/`stream_options`, so assistant `reasoning_content`,
  `reasoning` and `tool_calls` pass through unchanged; context layer one clones
  assistant messages intact. The live OpenRouter DeepSeek
  `deepseek/deepseek-v4.1-flash-1017` tool-call round trip completed both
  requests with 200 and the run ended cleanly, with the full reasoning payload
  sent back on the tool result turn.
- Evidence: `cargo test -p hutch-daemon --test acp_proxy` (request assembly
  regression) and the live run records for the two proxied calls.

### Policy gate reload and run detail cap

- `PolicyGate` holds an immutable `Arc<PolicyFiles>` snapshot behind a lock.
  Each decision clones the snapshot once at its start; `reload()` loads fresh
  policy files and swaps the snapshot, so in-flight decisions finish against
  their starting policy, pending approvals and rules stay in place, and the
  next decision sees the new caps. `PUT /v1/policy/caps` rewrites the policy
  file atomically and reloads the running gate through the supervisor without a
  daemon restart.
- `GET /v1/runs/{id}/detail` reports `run_cap_usd` from the policy cap in force
  at read time (`null` when no cap is set), covering public and private detail
  reads. C3 carries no per-run cap snapshot; a historical cap snapshot is v1.4
  friction.
- Evidence: `cargo test -p hutch-daemon --test approvals reload` and the policy
  gate tests.

### Coding lane checks and self-review

- Before a coding diff artifact is finalized, `supervisor/coding/gate.rs` reads
  `.hutch/checks.json` from the workspace (`lint` and `test` arrays of argv
  arrays, run directly without a shell). Every command is checked through the
  coding lane's existing confinement (`permission::check_command`) and runs
  inside the existing turn deadline; a path outside the workspace is blocked
  and recorded.
- Failed checks feed back into the same ACP session as follow-up prompts with
  bounded `MAX_FIX_ATTEMPTS = 2`, then checks rerun. When checks pass the agent
  receives a self-review checklist prompt against its diff and the record
  carries deterministic facts: test files unchanged from baseline, created and
  scratch-like files, and a reproduction rerun exit code.
- A workspace with no `.hutch/checks.json` (or empty lint/test arrays) records
  the plain statement `no lint or test commands configured for this workspace`
  and completes without a block.
- Results are run-scoped `hutch:coding` unmapped records with
  `artifact_kind: "coding_checks"` because C1 `DiffArtifact` and C3
  `diff.artifact` have no check or self-review fields (v1.4 friction).
- Evidence: `cargo test -p hutch-daemon --test coding_lane` (failing check
  feedback/fix path, self-review facts, and no-command plain statement).

## Bot packages (agents, bots and conversations, phase 4)

- `src/bot_packages/` exports, reviews, installs, updates and removes signed
  `hutch.bot-package` 1.0.0 files (C1 1.11.0, C3 1.8.0). A package holds up to
  8 agent templates, an entry conversation preset, the permission profile the
  templates imply, skill references and an Ed25519 signature over the file's
  canonical bytes (`canonical.rs`: no `signature`, keys sorted, compact).
- The publisher key is 32 random bytes kept only at
  `keychain:<service>/publisher` through the `publisher_key.*` allowlist
  operations (`signing.rs`); it is made on the first export and never written
  to a file, log or package.
- `format.rs` parses strictly: every object rejects unknown and repeated
  keys, so memory, credentials, workspace paths, triggers, model choice,
  transcripts or rules cannot ride along, and the stated permission profile
  must equal what the templates imply. A delegate is never wider than its
  parent and a `skill.<id>` tool must name a listed skill. Files over 256 KiB
  are refused.
- Review (`review.rs`) verifies the signature and reports the action
  (`install`, `update`, `already_installed`, `older_version`,
  `publisher_changed`), the publisher fingerprint, each agent's new id, the
  entry preset, the permission profile in plain sentences, missing skills and
  id conflicts. Install (`install.rs`) takes the review's digest and creates
  nothing for a file that fails its signature or no longer matches it.
  Agents are `<package>-<template>` with new empty workspaces under
  `agent-workspaces/`, empty memory, no triggers and the default model;
  scheduled ones start paused; delegates are linked once all exist
  (`agents.rs`). The entry conversation's opening message is a `hutch`
  message. A failed install removes the agents it made.
- The first install trusts the publisher key per package id; a newer version
  from that key is only offered (`<app-data>/bot-packages/<id>.pending.json`,
  `bot.updated` `offered`) until `POST /v1/bot-packages/{id}/update` applies
  it. Removing archives and stops the agents and archives the conversation.
  `registry.rs` keeps one file per installed package; the transcript keeps
  the history. Routes: `src/channel/bot_packages.rs`.
- Evidence: `cargo test -p hutch-daemon --lib bot_packages`,
  `--test bot_packages_routes`, and on the real engine
  `--test zeroclaw_real an_installed_bot_package -- --ignored`.

## Secret operation allowlist (item 9)

- `provider/credentials.rs` is the daemon's one credential seam. It exposes a
  named allowlist of operations, among them (`provider_key.resolve/store/remove/present`,
  `plan_key.resolve/store/remove`, `chatgpt_tokens.resolve/store/remove`,
  `fcm_credential.resolve`, `channel_credential.resolve/remove`) and no raw
  reference read/write/delete method. `SecretRequest::new` refuses any operation
  not listed, any action/secret mismatch and any reference outside the
  operation's slot family; the fields are private and `Debug` redacts secrets.
- Slot shape is enforced here: provider keys are `env:<NAME>` or
  `keychain:<service>/<provider>[/<bot>]` under Hutch's configured keychain
  service (or default `hutch`), with other secret families' slots reserved and
  refused; plan keys are only `keychain:<service>/opencode-go|commandcode`;
  ChatGPT tokens only `keychain:<service>/chatgpt`; FCM only `env:<NAME>` or
  `keychain:<service>/fcm`; channel credentials only `env:<NAME>` or
  `keychain:<service>/telegram|email[/<slot>]`; the bot package publisher key
  only `keychain:<service>/publisher` (`publisher_key.resolve/store/present`).
- `provider/credentials/backend.rs` is the only code that runs `secret-tool`
  (lookup/store/clear/presence) or reads `env:` values. The old direct
  `secret-tool clear` in `channels/config.rs` and the direct `keychain_present`
  lookup are gone; every caller uses the named trait methods, and setup presence
  checks use `provider_key.present`. Channel Telegram/email credentials resolve
  and clear through `channel_credential.*`.
- Inventory and code evidence: `daemon/SECRET-OPERATION-ALLOWLIST-STATE-BACK.md`
  (including pairing material: phone pairing session hashes stay in memory, the
  device registry public keys/push tokens stay in the 0600 file, and the
  channel bearer token and FCM temporary key file are unchanged local storage,
  not keychain slots).
- Evidence: `cargo test -p hutch-daemon --test secret_allowlist` plus the
  existing `provider_keys`, `provider_cost`, `provider_router`, `push_proof`,
  `subscription`, `setup_routes` and library suites.

## Approval state (PERF-APPROVALS)

- `src/policy/projection/index.rs` is the incrementally maintained approval
  projection. `Store::open` folds the transcript once and every append updates
  it in store order; approval lookup is O(1) and filtered lists scan only the
  matching state bucket. Later meta, decision, intent-flag and backend records
  refresh the affected approval, preserving the pure `project_approvals`
  semantics.
- `PolicyQueue` waits on a notification generation and condvar instead of
  re-projecting on a timer; run end, decision, expiry/withdrawal, shutdown and
  private-approval changes all wake it. The approvals long-poll uses the same
  notification path and does not poll every 50 ms. The idle scheduler tick
  reads the maintained scheduler/watcher/digest/brief record subset rather
  than the full transcript; digest/brief composition still loads all records
  only when due.
- Proof: [`PERF-APPROVALS-STATE-BACK.md`](PERF-APPROVALS-STATE-BACK.md),
  [`PERF-APPROVALS-RESULTS.md`](PERF-APPROVALS-RESULTS.md) and
  `cargo test -p hutch-daemon --test approval_state --test approvals --test
  policy_gate --test scheduler`.

## Store reads and config snapshots (PERF-STORE)

- `src/store/log.rs` keeps the append-only transcript records in shared chunks
  and serves snapshot reads by cloning the chunk header under the lock and
  materializing outside it. `src/store/run_index.rs` maintains run summaries
  and per-run views (the C1 runs list stops at its limit), `Store::run` reads
  only one run's records, and `src/store/spend.rs::SpendIndex` maintains the
  spend buckets used by `/v1/spend`. `src/store/reads.rs::sync_tail` folds only
  complete new lines appended by another store handle, so the transcript stays
  the source of truth without re-reading all history.
- `Store::open` validates every record in full. Appends write the line
  immediately and coalesce `sync_data` to at most one per 250 ms, forced before
  terminal durability points (`run.ended` / `run.interrupted`), on `Store::sync`
  and on clean shutdown or drop; read state is observed only after a successful
  write and listeners fire after the lock is released.
- `src/policy/snapshot.rs` shares the policy `PolicyFiles` snapshot across the
  gate, channel routes and provider router, keeping reload seams.
  `src/provider/config_cache.rs::ConfigCache` serves provider/router config
  snapshots and invalidates on config writes or metadata changes instead of
  loading files per request.
- Proof: [`PERF-STORE-STATE-BACK.md`](PERF-STORE-STATE-BACK.md),
  [`PERF-STORE-RESULTS.md`](PERF-STORE-RESULTS.md),
  [`PERF-STORE-RESULTS.json`](PERF-STORE-RESULTS.json), and
  `cargo test -p hutch-daemon --test read_scaling --test read_scaling_measure
  --test transcript_store --test transcript_read --test spend_route`.

## Post-execution secret scrub and in-tool carve-outs (item 10)

- Every tool result, error and preview checked before the model or a record
  keeps it: `src/scrub.rs` matches saved secret values from configured
  credential references (provider keys and bot key refs, Telegram/email channel
  credentials, plan-key records, ChatGPT tokens, FCM when devices exist) and
  replaces each value with `[redacted]`. References resolve only through the
  allowlisted `CredentialStore`; a reference that is not present is skipped,
  while any config parse error or credential failure makes the check
  unavailable and the content becomes `[tool result withheld: secret scrub
  unavailable]` (routing fields are preserved for structured events).
  Matching values are never logged, stored, or returned in errors; `Debug`
  prints only the value count.
- The scrub runs on the `ToolHost` result/error path (`src/tools/mod.rs`,
  covering skills, MCP and web search, before the returned result, receipt and
  `tool.executed` payload), on ACP ingest before `tool.executed`, receipts or
  private in-memory events (`src/channel/ingest.rs`), on coding-lane ACP tool
  updates before the store/trace write
  (`src/supervisor/coding/trace`), on the outbound proxied request body before
  the model sees it (`src/provider/execute/proxy/mod.rs`, private included with
  no new records), and on the web-search report record.
- Belt-and-braces refusals inside execution paths (`src/policy/carve_out.rs`):
  `pay`, `sign` and `delete` are refused by `ToolHost::run` before the gate can
  allow, park or approve them; private proposals and memory writes are refused
  again in `proposals::apply`/`verify_ready` and `bots::memory::apply_for_run`;
  private approvals refuse `approve_class` and any standing rule in
  `PolicyGate::decide_with_rule`; push delivery re-checks private notices.
  Private runs still keep content out of records: the scrub never creates a
  record, and ingest keeps private content memory-only.
- Inventory, limits and remaining gaps are recorded in
  [`OUTPUT-SCRUB-CARVEOUTS-STATE-BACK.md`](OUTPUT-SCRUB-CARVEOUTS-STATE-BACK.md).
- Evidence: `cargo test -p hutch-daemon --test scrub_carveouts` plus the
  existing policy, approvals, channel, provider, coding and private-run suites.

## Prefix stability for the router (item 11)

- `context/layer_one.rs` freezes each run's outbound message representation
  (raw message SHA-256 plus processed form) so an append-only multi-step proxy
  run never re-collapses or re-caps an earlier message; cache-write measurement
  from PR #65 and private-run rules are unchanged.
- `context/prefix.rs` and `proxy/prefix.rs` record a `hutch:router`
  `prefix.mutation` unmapped record when the outbound prefix changes mid-run:
  `context_condense` (layer-two summary), `context_limit_shrink` (hard limit
  fallback), `tool_list_changed` (client/tool-loading mutation) or
  `history_rewritten` (client changed earlier messages), each with the first
  changed message and estimated re-read tokens/cost.
- Evidence and before/after fixture cache numbers:
  [`PREFIX-STABILITY-STATE-BACK.md`](PREFIX-STABILITY-STATE-BACK.md);
  `cargo test -p hutch-daemon --test prefix_stability`.

## DeepSeek 1214 hardening (item 12)

- `src/provider/deepseek/` owns the six failure-shape defenses in the router
  and ACP proxy: every assistant tool call in a proxied conversation gets a
  matching tool result (a missing result is synthesised as denied/failed),
  reasoning fields (`reasoning_content` / `reasoning`) pass through every
  turn unchanged, and HTTP-200 silent failures are retried once per model then
  failed over: prose tool calls, invalid tool arguments, one-sentence
  unfinished stops, and empty content/reasoning with zero completion tokens
  after a tool result. The empty-content shape rotates the proxy conversation's
  provider session before retry/next request; SSE assembly concatenates
  fragments by index and never lets an empty name fragment overwrite an
  accumulated tool name.
- Effort is selected per turn class (`routine` low, `standard` medium, judged
  work high) for DeepSeek routes, with reasoning token headroom added to the
  same `max_tokens` completion budget (then clamped to the model maximum).
  Layer-two compaction caps the DeepSeek threshold at 300,000 estimated tokens
  instead of the configured fraction of a 1M window; other routes keep the
  configured fraction. OpenRouter DeepSeek routes send
  `provider.quantizations` with every non-4-bit label plus `unknown`, keeping
  the provider's unlabelled endpoint while excluding fp4/int4.
- Plan routes carry a stable per-conversation session header and Hutch's own
  `User-Agent`: OpenCode Go `x-opencode-session`, Command Code
  `CommandCode-Session-Id`. Direct router requests use the run identity; the
  ACP proxy uses the conversation identity (a coding chat id when present,
  otherwise the run id), and OpenCode's rendered coding config points its
  provider base URL at the loopback proxy so the proxy emits these headers on
  its behalf (no ACP provider path bypasses it; Anthropic still fails closed).
- Evidence and shape-by-shape reproduction notes:
  [`DEEPSEEK-1214-STATE-BACK.md`](DEEPSEEK-1214-STATE-BACK.md);
  `cargo test -p hutch-daemon --test deepseek_hardening`.


## Relay push subscriptions (S4.1)

- `src/push/relay_store.rs` / `relay_store_file.rs` — the daemon-side
  subscription store at `<app-data>/push/relay_subscriptions.json` (0600,
  fail-closed, one record per device: endpoint, P-256 public key, per-device
  auth secret, timestamps). Unseen subscriptions expire after 30 days and a
  forwarder `404`/`410` prunes the record.
- `src/push/relay_client.rs` — registration (`POST /v1/register` on the relay)
  and opaque binary push sends (`HttpTransport::send_bytes`). Relay settings
  come from `<app-data>/relay.json` (`base_url`, optional `registration_token`,
  `app`, `environment`) or the `HUTCH_RELAY_URL`, `HUTCH_RELAY_TOKEN`,
  `HUTCH_RELAY_APP`, `HUTCH_RELAY_ENVIRONMENT` environment variables.
- `src/push/service.rs` — a device with a relay subscription receives the
  encrypted content-free payload through the endpoint and resolves no FCM/APNs
  credential; devices without one keep the direct FCM path. Private runs never
  push on either path.
- `src/channel/routes/push/relay.rs` — `POST /v1/push/relay/subscriptions` (paired
  device only; registration rides S3.2) and
  `POST /v1/push/relay/subscriptions/{id}/verified` (last enrolment step after
  a test push decrypts on device). Both are extension routes outside C1 and
  recorded as contract-amendment candidates.
- Payloads use `push-crypto/` (RFC 8291 aes128gcm, fixed body sizes, counts /
  times / HMAC-keyed ids only). See `relay/README.md` and
  `relay/S4.1-STATE-BACK.md`.

## Account entitlement and encrypted sync (S4.2)

- `src/account/` holds the local account link (`<app-data>/account/account.json`,
  0600, fail-closed), entitlement cache, XChaCha20-Poly1305 sync bundle
  encryption, sync secret filtering, and the accounts-service HTTP client.
  Entitlement refreshes in the background every 30 s; relay delivery fails
  closed when the cache is older than 60 s; registration and sync fetch fresh.
- `src/channel/routes/account.rs` adds extension routes `GET/PUT/POST/DELETE
  /v1/account`, `POST /v1/account/refresh`, `POST /v1/account/sync/push` and
  `POST /v1/account/sync/pull` (contract-amendment candidates, not in C1).
- `src/push/relay_service.rs` enforces activity before minting a relay
  endpoint and counts paired phones against the household limit; a lapse
  clears stored relay subscriptions and blocks relay delivery. Local routes
  never consult the account link.
- `src/push/relay_store.rs` gains `clear` for lapse cleanup. The S4.1
  forwarder itself stays stateless and per-push check free.
- Verification: `cargo test -p hutch-daemon --test push_proof` and
  `python3 clients/desktop/tools/check_relay_subscription.py`.

## Event-driven channel, streaming and startup

- The loopback channel and provider proxy block in `accept` instead of polling;
  shutdown sets the stop flag and wakes accept, hub, scheduler, private SSE and
  supervisor waiters before `Channel::wait` joins workers and syncs the store.
- The SSE hub broadcasts from the store append hook instead of tailing the
  transcript file; SSE record/state frames are formatted once and written with
  one call, and private SSE waits on the private-run condvar.
- `Pin::verify_cached` avoids re-hashing the pinned engine on every start;
  unchanged rendered `zeroclaw/config.toml` content is not rewritten.
- The proxy streams upstream SSE bodies: chunks are held until the first
  visible text/reasoning delta so errors and invalid tool calls can still retry
  or fail before a 200 is committed, then raw chunks are forwarded and the
  loopback 200 header is committed lazily on the first chunk. HTTPS streaming
  uses curl (`--no-buffer --include`) and treats its decoded body as
  unchunked; plain HTTP decodes chunked responses incrementally and rejects a
  body that ends before its terminal chunk. Saved-secret scrub values are
  cached by provider config generation plus source file stamps, while failures
  are never cached.
- ACP `agent_message_chunk` / `agent_thought_chunk` deltas coalesce into
  bounded synthetic updates (50 ms / 8 KiB window) flushed before tool or
  terminal records; non-terminal `tool_call_update` progress does not write a
  record per update. The permission bridge prefers structured `rawInput`
  fields and parses the human-readable summary once as fallback.

## Channel health, shutdown and credential storage

- `GET /healthz` is the unauthenticated liveness probe: `{"status":"ok",
  "service":"hutch-daemon","version":"..."}`. `GET /v1/daemon/status` remains
  bearer-token gated and reports the supervisor state. `POST
  /v1/daemon/shutdown` returns `502 stop_failed` if the engine refuses to stop
  instead of silently reporting success.
- The provider proxy's `GET /v1/models` returns the configured provider records
  and router order from `router.json` (id, object, owned_by), never an empty
  placeholder list.
- Provider keys, plan keys and ChatGPT tokens live in the OS keychain by
  default (`secret-tool` on Linux) or encrypted in the Vault fallback
  `<app-data>/vault/store.json` when the keychain is unavailable or
  `HUTCH_CREDENTIAL_STORE=file` is set (master key from
  `HUTCH_VAULT_MASTER_KEY`, `HUTCH_VAULT_KEY_FILE` or the OS keychain; missing
  key fails with `vault_key_unavailable`). Secrets are never written to
  provider records, transcripts or logs.
- Key management routes: `POST /v1/setup/provider/key` (plan ids run the plan
  check and record), `POST /v1/setup/provider/check` (live validation, optional
  `test: true` chat probe), `DELETE /v1/setup/provider/key` (remove key/login and
  clear the connected marker), plus the `/v1/setup/subscriptions/*` routes.
  CLI equivalents: `hutch-daemon setup {connect-key,check-key,remove-key}`.
- Provider catalog/account/runtime routes: `GET /v1/providers` (category and
  capability filters, counts), `GET /v1/providers/{id}` and `/models` (model
  identity, route capabilities, metadata freshness), `GET
  /v1/providers/{id}/accounts`, `POST /v1/providers/{id}/accounts/select`,
  `DELETE /v1/providers/{id}/accounts/{account_id}`, `GET /v1/runtimes` and
  `POST /v1/runtimes/selection`. Key connect routes accept optional
  `account_id`/`label`; account profiles store references only.
- Missing credentials fail agent runs with `provider_auth_missing` and a
  terminal failed run record; the error names the provider and the setup
  command to run. There is no silent fallback to another provider.

## Persistent mode, session export and client features

- **Persistent mode:** `POST /v1/runs` accepts `persistent: true` and an
  optional `verification` plan (`checks` of `command`/`file_exists` up to 16,
  `max_steps` 1 to 20, default 6). It is allowed only for hosted OpenAI
  API-key provider records whose model has verified `responses_api` capability
  (`execution_modes` includes `persistent`, `responses_api.supported: true`);
  unsupported models return `400 persistent_not_supported` and private runs
  return `400 private_persistent_not_supported` before any spend. The
  supervisor loops up to `max_steps` over Responses API turns using
  `previous_response_id` chaining (or a stateless rebuild when `store` is
  disabled), records durable `persistent.step` and `verification.check`
  events, enforces the step cap, per-run spend cap and 4-hour overall deadline,
  and stops cleanly on cancellation (`stop_reason: cancelled`). Verification
  commands run without a shell, argv-only, confined to the workspace with
  per-check timeouts; cancellation kills the check and never blocks on a
  background child. The per-run registry entry is removed when the run ends.
- **Session export:** `POST /v1/exports/transcript` and
  `GET /v1/runs/{id}/export?format=markdown|json` render deterministic
  Markdown and versioned JSON from the transcript store. Every string is
  re-scrubbed through the fail-closed secret scrub, which returns `503
  scrub_unavailable` instead of exporting if configured secrets cannot be
  resolved. Exports are capped at 32 MiB, reject unknown request fields, and
  refuse private runs with `403 private_run_not_exportable` unless
  `allow_live_private` exports a still-live in-memory private run.
- **Desktop-only HTML previews and screen-reader mode:** the daemon serves
  neither; the preview loopback server lives in the Tauri client
  (`clients/desktop/src-tauri/src/preview/`) and Screen reader Auto / On / Off
  lives in Desktop plus the shared preference read by the TUI. See
  [clients/desktop/README.md](../clients/desktop/README.md) and
  [clients/tui/README.md](../clients/tui/README.md) for those surfaces.

## Media and Creator Studio video host (Creator Studio Phase 1)

- `src/media/` owns the versioned Hutch Edit Project document
  (`<app-data>/studio/projects/<id>/project.json`, `schema_version` 1.0.0,
  integer microseconds), revision snapshots (`revisions/<n>.json`) and undo,
  non-destructive timeline ops, bounded render job queue, SSE event logs,
  temp cleanup and unmapped terminal transcript records (`hutch:media`).
  Media configuration lives in `<app-data>/media/config.json` (`ffmpeg`,
  `ffprobe`, `whisper_bin`, `whisper_model`, `max_jobs`, `queue_limit`,
  `timeout_ms`, `no_progress_timeout_ms`, `hw`, `stream_copy`, `relaxed_pin`,
  `nice`, `scratch_dir`; `HUTCH_MEDIA_SCRATCH_DIR` overrides the default
  `<app-data>/media/tmp`). FFmpeg/FFprobe/whisper children run under
  `nice -n <nice>` (default 10, `0` disables, 0..=19) so a render yields to
  the daemon, IPC and the user's own work; `GET /v1/media/capabilities`
  reports `child_priority`. The engine inspection (`-version`, `-encoders`,
  `-hwaccels`, four process spawns) is cached in
  `<app-data>/media/cache/engine-inspection.json`, keyed on both binaries'
  path, size, mtime and SHA-256 with a 24 h expiry; the strict pin check always
  runs on the cached result.
- **Phase 4 hardening:** corrupt, empty or unsupported media fails as
  `unsupported_media` (HTTP 422) instead of a server error; packet-level VFR
  detection marks VFR screen recordings even when nominal frame rates agree and
  the transcode plan applies `-fps_mode cfr` plus `aresample=async=1000` so
  audio and burned captions stay aligned; 10-bit HDR phone footage is detected
  from PQ/HLG or wide-gamut metadata and tonemapped to SDR 8-bit `yuv420p`
  (never stream-copied); a disk-full scratch or output write fails as
  `disk_full` (507) without fallback retries and still cleans temp
  files; sync PCM extraction is timeout-bounded; render scratch and one-shot
  verify/analysis temps honor `scratch_dir`.
- **Phase 4 measurements** (release binaries, shared 8-core host, load ~13-20,
  2026-12-24; receipts in `.agent/results/creator_phase4_*.json`): probe p50
  412 ms on a 20 s 1080p file including packet VFR scan; lossless trim 1.23 s
  (`copy`); silence cut render 4.66 s (analyze 1.83 s, timeline op 0.43 s);
  1080p caption burn 6.03 s CPU; vertical 9:16 captions 5.27 s CPU vs 3.33 s
  NVENC; 1080p re-encode 5.86 s CPU vs 3.46 s NVENC; `/healthz` p50 0.79 ms
  idle vs 2.62 ms (p99 11.25 ms) during an active CPU render; cancel reaches
  terminal in 45.6 ms with no orphan FFmpeg and scratch removed. Desktop warm
  first-frame median 1.08 s vs 1.14 s pre-Creator baseline (interleaved; idle
  RSS 572 vs 564 MiB); TUI first frame median 40 ms vs 53 ms baseline, idle
  0 req/s and 0.0% CPU.
- `media/` (`hutch-media`) is a separate lazy RPC host binary: each command is
  one JSON request line on stdin and the engine work runs in a child process
  only when requested. `render` keeps stdin open for `{"cmd":"cancel"}` (EOF
  also cancels), parses FFmpeg `-progress pipe:1` into progress events,
  verifies outputs with ffprobe/ebur128/frame grabs, tries hardware H.264
  encoders (NVENC/QSV/VAAPI/VideoToolbox) with verified CPU fallback, and uses
  keyframe-checked `-c copy` for eligible single-clip trims.
- Extension routes (bearer-gated, outside C1 until a contract amendment):
  `GET /v1/media/status|capabilities|tools`; `POST /v1/media/probe|analyze|verify|thumbnail`;
  `GET/POST /v1/media/projects`; `GET /v1/media/projects/{id}`;
  `POST /v1/media/projects/{id}/ops|undo|render`; `GET /v1/media/projects/{id}/otio`;
  `POST /v1/media/otio/import`; `GET /v1/media/jobs`; `GET /v1/media/jobs/{id}`;
  `POST /v1/media/jobs/{id}/cancel`; `GET /v1/media/jobs/{id}/verify`;
  `GET /v1/media/jobs/{id}/events` and `GET /v1/media/events` (SSE event
  `media.job`, `after` / `Last-Event-ID`, 15 s keepalives);
  `POST /v1/media/tools/{name}`.
- Agent tools (also listed by `GET /v1/media/tools`): `media_probe`,
  `media_analyze`, `media_project_create`, `media_project_get`,
  `media_timeline_apply`, `media_timeline_undo`, `media_render_preview`,
  `media_render_final`, `media_job_status`, `media_job_cancel`, `media_verify`,
  `media_thumbnail`. Render jobs expose `verification` in terminal snapshots,
  through `GET /v1/media/jobs/{id}/verify`, and through `media_verify`.
- Deletion/cancellation/timeout contract: `POST /v1/media/jobs/{id}/cancel`
  returns `202` and cancels the queued job immediately or forwards cancel to
  the host; queued/running temp dirs and temp outputs are removed on terminal,
  timeout, cancellation and daemon shutdown (`Drop`). `/healthz` stays on the
  public loopback path and does not touch the media service.
- Forced kills and crashes: the host runs in its own process group, and every
  forced kill (`kill_now` after the 750 ms cancel grace, the 5 s shutdown
  deadline, one-shot timeouts) signals the whole group so FFmpeg is never
  orphaned by a SIGKILLed host (`src/media/host/group.rs`). If the daemon itself
  dies hard, the host sees stdin EOF and cancels FFmpeg. Each running job
  journals its owner pid and temp output in `<app-data>/media/tmp/<job>/owner`;
  the first render after a restart removes scratch whose owner is gone
  (`src/media/sweep.rs`), touching only `.{job-id}.tmp.mp4` files.

## Creator Studio (Phase 2)

- `src/studio/` owns local-first content plans and campaigns
  (`<app-data>/studio/plans/<plan-id>.json`), item lifecycle
  (`idea → draft → review → scheduled → publishing → published |
  drafted_in_app | failed`, plus `missed` for confirmation-required overdue
  slots), per-platform constraint validation (`platform/`), and variant
  derivation from a single source asset (`plans/derive.rs`, `fit.rs`).
- **Publishing seam:** `publisher/` defines the `SocialPublisher` trait
  (`validate_variant`, `publish`, `poll_status`, `refresh_auth`, `revoke`) and
  stateless direct-REST adapters: YouTube Data API v3 (resumable upload with
  308 `Range` recovery and `publishAt`), Instagram Graph Content Publishing
  (container create → poll → publish; Reels and carousels; public-HTTPS staging
  required), TikTok Content Posting API v2 (`creator_info` preflight, Inbox
  default, chunked `FILE_UPLOAD`, direct-post explicit privacy, atomic
  refresh-token rotation), plus built-in `DryRun` and `Export Bundle` adapters.
  Exit is zero-new-crate; HTTPS uses the existing curl-backed transport.
- **Safety gate:** publishing requires an approval bound to the current
  `content_hash` (item id, platform, account, publish mode, media SHA-256,
  copy, slot, timezone) or a plan's explicit `auto_publish` rule
  (`platforms` + `max_per_day`); edits invalidate approval and revert to
  `draft`. Every dispatch persists `publishing` + idempotency key before the
  adapter runs and reuses the ledger receipt on retry/restart; retryable
  failures back off exponentially (30 s doubling, max 1 h, 5 attempts;
  `Retry-After` body hints and response headers respected). Expiring/expired
  access tokens refresh once before publish; a transient or rate-limited
  refresh failure leaves the account retryable instead of forcing reconnect,
  while auth failures mark `reauth_required`.
- **Timezone/DST:** scheduled timestamps stay UTC; daily workflow slots
  (`interval_seconds = 86400`) preserve local wall-clock time in the plan
  timezone across spring-forward/fall-back (nonexistent spring times fall back
  to elapsed seconds, repeated fall-back times choose the earlier instant), and
  the `auto_publish.max_per_day` cap resets at local midnight using the item's
  IANA timezone. Scheduled posts fire once per slot across DST transitions.
- **Routines scheduling:** `scheduler::tick` calls `StudioService::process_due`
  and the scheduler loop sleeps on the studio condvar until the next slot
  (capped by the existing 1 s base tick); no separate polling thread. Missed
  schedules follow `schedule_policy.missed` (`prompt` default or
  `grace_window` with `grace_seconds`); stale posts are marked `missed` and
  wait for reschedule + new approval.
- **Accounts/secrets:** `SlotFamily::PlatformTokens`
  (`platform_tokens.{resolve,store,remove,present}`, keychain account slots
  `keychain:<service>/<platform>/<account_id>`) and `SecretKind::Platform`
  scrubbing collect token values from `<app-data>/studio/accounts.json` refs.
  Account records store only `token_ref`, expiry metadata and `reauth_required`;
  adapter errors are scrubbed before persistence/logging.
- **Routes (bearer-gated):** `GET /v1/studio/status|overview|platforms|tools|workflows|plans|plans/{id}|accounts`;
  `POST /v1/studio/plans`, `POST /v1/studio/plans/{id}/items`,
  `POST /v1/studio/plans/{id}/variants/derive`,
  `GET/PATCH/DELETE /v1/studio/plans/{id}/items/{item}`,
  `POST /v1/studio/plans/{id}/items/{item}/{validate|draft|submit|schedule|approve|reschedule|publish|export}`,
  `POST /v1/studio/tools/{name}`, `POST /v1/studio/workflows/run`,
  `POST /v1/studio/export`, `POST /v1/studio/accounts`,
  `DELETE /v1/studio/accounts/{id}`, `POST /v1/studio/accounts/{id}/refresh`.
- **Connect-side routes (Phase 3, bearer-gated):**
  `GET /v1/studio/plans/{id}/items/{item}/preflight` returns the per-platform
  pre-flight report `{blocked, summary{pass,warn,fail}, checks[{id,label,status,detail}]}`
  that gates Approve in Desktop and TUI;
  `GET|PUT|DELETE /v1/studio/staging` and `POST /v1/studio/staging/test` manage
  the Instagram media-staging tier (`export` bundle or your own S3/R2 bucket;
  the access key is write-only and lives in the OS keychain);
  `GET|PUT /v1/studio/settings` holds publishing defaults (`tiktok_inbox_default`,
  on by default); `GET /v1/studio/oauth/apps`, `PUT|DELETE /v1/studio/oauth/apps/{platform}`
  store your own OAuth client (secret write-only, keychain);
  `POST /v1/studio/oauth/{platform}/start` begins a loopback PKCE sign-in on
  `127.0.0.1` and returns the authorize URL, `GET /v1/studio/oauth/attempts/{id}`
  reports `pending|exchanging|connected|failed|cancelled|expired`,
  `POST /v1/studio/oauth/attempts/{id}/cancel` ends it, and
  `POST /v1/studio/accounts/{id}/disconnect` revokes at the provider, then
  removes the stored tokens and reports the revoke result.
- **Agent tools (`GET /v1/studio/tools`):** `studio_status`, `studio_platforms`,
  `studio_plan_{create,list,get,update,delete}`, `studio_item_{add,get,update,validate,draft,submit,schedule,approve,reschedule,publish}`,
  `studio_variants_derive`, `studio_export_bundle`,
  `studio_workflow_{list,run}`, `studio_account_{list,connect,remove,refresh}`.
  Built-in workflow templates: `launch_pipeline`, `shorts_repurpose`,
  `weekly_calendar`, `export_fallback`.
- **Desktop:** `Routines > Content calendar` (`#/studio`) renders the week
  grid, approval card, workflow presets, connected accounts and queue, using
  the Figma `M · Creator studio` component set (screenshots in
  `.agent/design/creator-studio-phase2-*.png`). Tauri commands live in
  `commands_studio.rs`.
- **Platform settings:** items carry per-platform settings that `PATCH` replaces
  with the rest of `copy`/`media` (any edit clears approval). YouTube:
  `copy.privacy`, `copy.category_id`, `copy.tags` (≤500 characters, hashtags are
  the fallback) and `media.cover_path` (JPG/PNG, ≤2 MiB, measured on disk and set
  after the upload; a thumbnail failure is recorded in the receipt and never
  repeats the video upload). Quota errors (`quotaExceeded`, `dailyLimitExceeded`)
  map to a rate-limited `youtube_quota_exceeded` retry after the next Pacific
  midnight and never mark the account `reauth_required`. Instagram: platform
  `instagram_image` (alias `single_image`, exactly one slide), `copy.share_to_feed`
  (default true), `media.cover_offset_ms` (`thumb_offset`) and
  `media.cover_public_url` (`cover_url`, wins over the offset). TikTok:
  `copy.tiktok.allow_comments|allow_duet|allow_stitch` (all off unless true),
  `media.video_codec` (H.264/H.265/VP8/VP9/AV1) and `media.cover_offset_ms`
  (`video_cover_timestamp_ms`); an unaudited app's Direct Post rejection falls
  back once to an Inbox Draft with clear handoff guidance. Instagram container
  polling returns `container_timeout` after its bounded window and staged
  objects are deleted on both success and failure; concurrent OAuth refreshes
  are single-flight so rotated refresh tokens are never reused. New keys join
  the content hash only when set, so existing approvals stay valid. Desktop
  edits them in the Platform settings drawer (Figma `Desktop / 26c`).
- **Smoke:** `python3 scripts/creator_phase2_smoke.py --out .agent/results/creator_phase2_smoke.json`
  runs a real Phase 1 vertical captioned render, the launch workflow, the
  approval gate, scheduler dispatch through DryRun, ledger/transcript checks
  and Export Bundle manifest verification.
- **Attribution:** protocol references and direct-dependency licenses are
  recorded in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and
  [docs/dependencies.md](../docs/dependencies.md).

## Voice host and session service

- `src/voice/` owns the canonical voice session state machine (`idle`,
  `listening`, `thinking`, `speaking`, `interrupted`, `error`), lazy
  `hutch-voice` supervision (`src/voice/host.rs`), bounded in-memory event logs
  (`src/voice/events.rs`, 256-event history and bounded per-subscriber sync
  channels with drop-on-disconnect cleanup), and an event-driven idle reaper
  (`src/voice/service/idle.rs`). `VoiceService::new` spawns no threads or child
  processes until `POST /v1/voice/sessions`.
- **Private host IPC:** newline-delimited v1 JSON over stdio (`src/voice/protocol.rs`
  mirrors `voice/src/protocol.rs`). Audio samples never cross IPC or hit disk.
  Stderr logs to `<app-data>/logs/voice.log` (1 MiB cap). The daemon keeps its
  zero-extra-dependency footprint by parsing host events with `src/json/`.
- **Extension routes (bearer-gated):** `GET /v1/voice/status`,
  `GET /v1/voice/models`, `GET /v1/voice/events` (`voice.model` progress SSE),
  `POST /v1/voice/models/{id}/install`, `DELETE /v1/voice/models/{id}`,
  `GET/POST /v1/voice/devices`, `POST /v1/voice/sessions`,
  `GET/DELETE /v1/voice/sessions/{id}`, `GET /v1/voice/sessions/{id}/events`
  (`voice.state`, `voice.partial`, `voice.final`, `voice.level`, `voice.error`
  SSE), and `POST /v1/voice/sessions/{id}/{interrupt,mute,mode,talk}`. Cloud
  mode returns `403 voice_cloud_not_available`.
- **Barge-in, crash recovery & run failures:** rapid consecutive interrupts
  advance the epoch and coalesce onto one cancel watcher without spawning
  duplicate threads. A new `POST /v1/voice/sessions` cleans up a prior session
  in `error` state (e.g. `voice_host_disconnected`) without requiring a manual
  `DELETE`. Failed `run.ended` records (such as `provider_auth_missing`)
  propagate to the voice session when no reply text was spoken.
- **Models & tuning:** pinned catalog at `voice/models.lock.json` (Apache-2.0,
  SHA-256 verified, opt-in download only). Environment variables:
  `HUTCH_VOICE_BIN`, `HUTCH_VOICE_AEC=off`, `HUTCH_VOICE_THREADS` (1–8),
  `HUTCH_VOICE_END_SILENCE_MS` (default 480), `HUTCH_VOICE_BARGE_IN_MS`
  (default 224), `HUTCH_VOICE_IDLE_TIMEOUT_MS` (default 300000; 0 disables),
  and `HUTCH_VOICE_START_TIMEOUT_MS` (default 30000).
- **Attribution:** upstream crates (`sherpa-onnx` =2.0.4, `earshot` =2.0.0,
  `cpal` =0.18.2, `rubato` =5.1.1, `decibri-aec` =0.2.0) and license texts are
  listed in [voice/THIRD_PARTY_NOTICES.md](../voice/THIRD_PARTY_NOTICES.md) and
  `voice/licenses/`.
