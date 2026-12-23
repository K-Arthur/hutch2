# Hutch Phase 0 Architecture & Performance Baseline Audit

Date: 2026-12-22
Commit audited: `8647ef6` (`fix(review): finalize Phase 5 review fixes and drop AUDIT.md`)
Scope: read-only audit. No application code was edited. Raw measurement artifacts live under
`.agent/audit/` (gitignored, not part of the change).

Host: 8 logical CPUs, kernel `7.3.7-2-cachyos`, 23.8 GiB RAM, Wayland session. Machine was
shared during some measurements (load average 2.4–8.2); each baseline phase recorded load in the
raw JSON. **Important method caveat:** `/tmp` is a 100% full tmpfs on this host, so
`scripts/perf/measure_baseline.py` fixtures (created with `tempfile.mkdtemp` in `/tmp`) measure
store I/O against RAM. The btrfs reruns below (`/home` device) show the real disk cost of
per-record `sync_data`; both are recorded so the difference is not hidden.

---

## Part 1 — ZeroClaw Coupling Map

### 1.1 Direct dependencies and wrappers

ZeroClaw is not linked as a crate. Hutch ships a pinned external binary and drives it over stdio
ACP (JSON-RPC 2.0, newline framed), with every model call routed back through a Hutch loopback
HTTP proxy.

| Area | Path / symbols | What it depends on ZeroClaw for |
|---|---|---|
| Supervisor / lifecycle | `daemon/src/supervisor/` (`9343` lines total): `mod.rs`, `lifecycle.rs`, `runtime/child.rs`, `runtime/mod.rs`, `runtime/config.rs`, `runtime/permission.rs`, `acp.rs`, `turn.rs`, `state/`, `install.rs`, `pin.rs`, `settings.rs`, `paths.rs`, `logs.rs` | Spawns `<binary> acp`, installs/verifies a 49,444,960-byte pinned binary, writes `zeroclaw/config.toml`, sends `initialize` / `session/new` / `session/prompt` / `session/cancel` / `session/stop`, health-checks via `initialize`, stores state in `state/supervisor.json`, logs to `logs/zeroclaw.log`, app-data config under `zeroclaw/`. |
| Binary pin / integrity | `daemon/src/supervisor/pin.rs:6-10,21-27,64-70,103-128`, `daemon/src/sha256.rs:1-2,157-174`, `daemon/src/cli/options.rs:83-99`, `daemon/src/main.rs:51-57,64-65,114-115`, `daemon/src/cli/probe.rs`, `daemon/src/cli/commands.rs` | Hard-coded version/commit/size/SHA-256 constants for ZeroClaw 0.9.0; custom SHA-256 implementation exists only to verify the ZeroClaw binary without a dependency; CLI `install`/`update`/`probe` and `--version` are ZeroClaw-shaped. |
| Config renderer | `daemon/src/provider/zeroclaw.rs` (`render`, `render_seed`, `render_text`, `selected`, `strip_hand_set_context_window`), `daemon/src/supervisor/runtime/config.rs:6-27` | Emits ZeroClaw TOML `schema_version = 4` with `[tools]`, `[providers.models.custom.hutch_proxy]`, `[agents.default]`, risks/runtime profiles; rewrites the file and atomically fsyncs before every child spawn. |
| Provider proxy | `daemon/src/provider/proxy/` (`486` lines), `daemon/src/provider/execute/proxy/` (`1801` lines), `daemon/src/provider/execute/proxy/mod.rs:35-73`, `answer.rs`, `attempt.rs`, `records.rs`, `retry.rs` | ZeroClaw is configured to call `http://127.0.0.1:<port>/v1/chat/completions`; Hutch translates the OpenAI request into its C4 router/`RunRequest`, calls the upstream provider with `HttpTransport`, turns the response back into an OpenAI/SSE response body, and attributes it to the one active run through a global `ProxyAttribution`. |
| ACP event ingest / transcript translation | `daemon/src/channel/ingest.rs` (`301` lines), `daemon/src/channel/ingest/tools.rs` (`346` lines), `daemon/src/scrub.rs:21-39,90-103` | Parses `session/update` notifications (`agent_message_chunk`, `agent_thought_chunk`, `tool_call`, `tool_call_update`, unknown updates), maps ZeroClaw quirks (`turn-cancelled-*` synthetic system event, summary text parsing, `stopReason` strings), and writes most raw ACP lines as `unmapped` C3 records. Scrubber hard-codes ACP method/update names. |
| Permission bridge | `daemon/src/policy/bridge.rs` (`391` lines), `daemon/src/supervisor/runtime/permission.rs`, `daemon/src/policy/evaluate.rs:42` | Converts `session/request_permission` (`toolCall`, `rawInput.tool`, content summary, `optionId`/`kind`) into a C2 `PolicyRequest`, then selects `allow_once` / `reject_once` option ids for the ACP response. Includes heuristic classification of tool summaries. |
| Transcript data model / legacy replay | `daemon/src/store/record.rs:58-76` (`SourceKind::ZeroclawLedger`), `daemon/src/store/validate.rs:133-148`, `daemon/src/store/replay/` (`1019` lines), `daemon/src/cli/store.rs:97-164`, `daemon/tests/fixtures/s0.4/` | Keeps the S0.4 replay parser for ZeroClaw cost-ledger rows (`zeroclaw.costs`/`costs`) and legacy parsed ACP transcript shape; `zeroclaw_ledger` is an accepted source kind. |
| Backend defaults / literals | `daemon/src/supervisor/turn.rs:163`, `daemon/src/private/run.rs:59`, `daemon/src/policy/bridge.rs:225`, `daemon/src/policy/projection/index.rs:168`, `daemon/src/policy/projection/index/observe.rs:252`, `daemon/src/cli/policy.rs:88`, `clients/desktop/src-tauri/src/approvals/compact.rs:237`, many tests/fixtures | `backend: "zeroclaw"` is embedded in run starts, policy context, approval projection default, CLI policy helper and fixtures. |
| Coding lane / practice ACP | `daemon/src/supervisor/coding/` (OpenCode lane; `protocol.rs`, `process.rs`, `session.rs`, `trace/map.rs`, `trace/proposals.rs`, `config/render.rs`), `clients/desktop/src-tauri/src/practice_acp.rs` | Not ZeroClaw itself, but duplicates the same ACP JSON-RPC envelopes, session lifecycle, notification mapping, `agent_message_chunk`/`tool_call_update`/`turn-cancelled` handling, and a fake ACP server for practice mode. |
| TUI client coupling | `clients/tui/src/service.rs:18-30,201-224,307-330`, `clients/tui/src/main.rs:236` | Finds a ZeroClaw binary (`HUTCH_ZEROCLAW_BIN`, `~/.cargo/bin/zeroclaw`, `PATH`), passes `--source`, injects `ZEROCLAW_providers__models__<family>__<alias>__max_tokens=4096`, spawns `hutch-daemon serve`. |
| Desktop client coupling | `clients/desktop/src-tauri/src/platform.rs:208-268`, `daemon_service.rs:29-50,81-114`, `service.rs:17-41,231-250`, `settings.rs:36`, `status.rs:58`, `main.rs:347` | Duplicates binary discovery (`find_zeroclaw`), launch/install logic, engine env cap injection, “Engine data” settings folder, log path `logs/zeroclaw.log`, status wording about the `initialize` handshake. |
| Mobile client | `clients/mobile/src-tauri/src/` | No ZeroClaw source references found in Rust source (only docs/design notes). |
| Tooling / spike evidence | `scripts/check_supervisor.py`, `scripts/spike/*`, `policy/evidence/s0_3_policy.py`, `docs/spike/S0.*`, `scripts/perf/fixture_payloads.py:48`, `scripts/perf/perf_daemon.py` | Historical evidence scripts and fixture generators that assume the pinned ZeroClaw binary, `ZEROCLAW_CONFIG_DIR`, `ZEROCLAW_providers__models__...`, and `backend: "zeroclaw"`. `scripts/check.sh` does not run most of these, but they are in-tree and maintained. |

### 1.2 Inherited abstractions and tax

1. **Process hop + ACP protocol as the run bus.** Every run requires a child process, a
   newline-framed JSON-RPC `session/new`, then a long-lived `session/prompt` thread; stdout/stderr
   are read by two threads (`supervisor/runtime/child.rs:204-232`), and each stdout line is written
   to `zeroclaw.log` before handling (`child.rs:215-220`). A separate pending-map/channel RPC
   shim (`supervisor/runtime/mod.rs:236-267`) exists only to bridge ZeroClaw.
2. **Double serialization and a callback proxy.** Model requests travel ZeroClaw -> loopback HTTP
   proxy -> `Json` parse -> `RunRequest` reconstruction -> upstream HTTP -> response body parse ->
   re-serialized OpenAI/SSE body -> ZeroClaw SSE parse -> ACP `session/update` lines -> daemon JSON
   parse/scrub -> C3 JSON write -> transcript re-parse -> SSE hub file tail -> client JSON parse.
   Relevant code: `provider/execute/proxy/mod.rs:35-73`, `answer.rs:22-176`, `attempt.rs:28-80`,
   `records.rs:37-88`, `channel/ingest.rs:76-143`, `store/index.rs:47-49,153-175`,
   `channel/hub.rs:103-131`. The proxy buffers the entire upstream response (`http.rs:66-90`,
   `http_curl.rs:8-33`) and returns it as one `ProxyResponse.body`, so ZeroClaw is not actually
   receiving streamed provider tokens through this path.
3. **ZeroClaw config schema and env compatibility hacks.** `provider/zeroclaw.rs` owns a custom
   TOML renderer with hard-coded `PROXY_FAMILY = "custom"`, `PROXY_ALIAS = "hutch_proxy"`,
   `SEED_MODEL`, `DEFAULT_MAX_TOKENS = 4096`, and a duplicated model-selection pass (`selected`)
   instead of reusing `provider/routing.rs`. Both desktop and TUI inject
   `ZEROCLAW_providers__models__{family}__{alias}__max_tokens=4096`
   (`clients/desktop/src-tauri/src/platform.rs:237-267`, `clients/tui/src/service.rs:201-224`),
   duplicating the renderer’s default. OpenCode has a second config renderer
   (`supervisor/coding/config/render.rs`).
4. **ACP permission shape leaks into policy.** `policy/bridge.rs` parses `toolCall.rawInput.tool`
   and free-text `summary` content, classifies actions by string fields (`field(summary, "url")`,
   `command:`, `path:`), and maps back to ZeroClaw option ids/kinds. The policy engine itself is
   Hutch-native; the adapter and heuristics are inherited.
5. **ACP notification shape leaks into transcript and UIs.** Because C3 has no streaming chunk
   event/type, every `agent_message_chunk` is stored as an `unmapped` record with the whole raw ACP
   message (`channel/ingest.rs:118-130`); `agent_thought_chunk`, tool progress and synthetic
   `turn-cancelled` are also stored as unmapped (`ingest.rs:131-141`, `ingest/tools.rs:15-22`,
   `tools.rs:79-89`). The TUI reconstructs streaming text from those raw unmapped records
   (`clients/tui/src/transcript/build/builder.rs:124-126,186-195`); desktop and tests read the same
   raw shape. The same mapping logic exists again in the OpenCode coding lane
   (`supervisor/coding/trace/map.rs`, `trace/proposals.rs`) and in `practice_acp.rs`.
6. **Lifecycle hooks are ZeroClaw-shaped.** Readiness and every 10 s health check are an ACP
   `initialize` handshake (`lifecycle.rs:52-82`, `runtime/child.rs:89-120`); stop sends ZeroClaw’s
   `session/stop` (`lifecycle.rs:108-115`); child exit is detected by a 25 ms `try_wait` poll
   (`runtime/child.rs:281-295`); app-data layout is `zeroclaw/config.toml`, `installed.json`,
   `zeroclaw.log` (`supervisor/paths.rs:65-108`); pin verification hashes the whole 49 MB binary on
   every start (`runtime/child.rs:55-62`, `pin.rs:103-128`).
7. **Single-active-run / global attribution.** `ChannelState.active_run` is one slot
   (`channel/mod.rs:63-88`, `channel/run.rs:36-38`) and `ProxyAttribution` holds one global
   `ActiveRun` (`provider/proxy/mod.rs:25-72`), because ZeroClaw’s proxied request has no run id in
   its OpenAI body. This prevents concurrent runs and couples provider routing to process
   lifecycle. The proxy also fails closed for Anthropic because it only forwards OpenAI
   chat-completions (`provider/execute/proxy/mod.rs:137-151`).
8. **Legacy cost-ledger compatibility.** S0.4 established that ZeroClaw’s own ledger reported
   $0.00 with unpriced tokens; Hutch now computes cost at request time in the proxy/execution
   layer (`provider/execute/record.rs`, `proxy/records.rs`). `SourceKind::ZeroclawLedger` and the
   S0.4 replay path are compatibility weight left behind.
9. **Client duplication.** Binary discovery, source passing, max-token env injection, daemon
   spawning, log path, and engine status wording are implemented independently in TUI and desktop
   (`clients/tui/src/service.rs`, `clients/desktop/src-tauri/src/platform.rs`,
   `daemon_service.rs`, `service.rs`, `status.rs`). Both clients know ZeroClaw exists.

### 1.3 Dead weight, compatibility shims, and legacy paths

- **`strip_hand_set_context_window`** (`daemon/src/provider/zeroclaw.rs:142-154`, re-exported at
  `provider/mod.rs:72`) has no production callers; only its unit test uses it.
- **S0.4 replay / ledger path**: `daemon/src/store/replay/` (1019 lines), `cli/store.rs replay`,
  `SourceKind::ZeroclawLedger` (`store/record.rs:61,71`), `zeroclaw.costs` heuristics
  (`store/replay/helpers.rs:46-52`), `daemon/tests/fixtures/s0.4/`, and desktop tools that call
  `hutch-daemon replay` (`clients/desktop/tools/channel_harness.py:71-108`, many `check_*` and
  `measure_*` tools). This is legacy evidence/test plumbing, not the current run path.
- **Spike-only scripts and docs**: `scripts/spike/*`, `policy/evidence/s0_3_policy.py`,
  `docs/spike/S0.*`, `scripts/check_supervisor.py`. They document the ZeroClaw decision and are
  referenced by historical evidence, not by `scripts/check.sh` or the daemon runtime.
- **Duplicated ACP implementation**: `supervisor/acp.rs` (ZeroClaw) and
  `supervisor/coding/protocol.rs` (OpenCode) separately implement JSON-RPC envelopes/params, and
  `clients/desktop/src-tauri/src/practice_acp.rs` implements a third ACP server. The notification
  mapping (`agent_message_chunk`, `tool_call_update`, `turn-cancelled`) is duplicated in
  `channel/ingest/tools.rs`, `supervisor/coding/trace/map.rs`, and `trace/proposals.rs`.
- **Unused/duplicated parameters**: `provider/zeroclaw.rs::rendered_config(_config, ...)` ignores
  its `LoadedConfig`; selection logic duplicates router selection. `provider/mod.rs` doc comment
  still names “ZeroClaw config renderer”.
- **Keep (not dead) but dual-path**: `provider/execute/direct.rs` + `provider/request.rs` already
  implement native provider execution/recording; that path is used by CLI/direct router tasks
  while product ACP runs still go through the proxy. This is the natural seam for replacing the
  proxy path.
- **Tests/fixtures**: dozens of tests encode `backend: "zeroclaw"` and the old ACP raw update
  shapes; these are migration cost, not runtime weight, but they will need coordinated updates if
  the backend field or unmapped records change.

### 1.4 Decoupling strategy

| Coupling point | Classification | Target design |
|---|---|---|
| Supervisor child process + ACP transport (`supervisor/runtime/*`, `acp.rs`, `turn.rs`, `lifecycle.rs`) | **Replace with Hutch-native** | Run the agent turn inside Hutch (native runtime/worker) using typed `RunRequest`, native streaming, native cancel/timeout. If ZeroClaw must remain temporarily, isolate it behind one adapter module; do not let ACP types cross into policy/store/clients. |
| Pin, install, SHA-256, CLI probe/help/version (`pin.rs`, `install.rs`, `sha256.rs`, `cli/*`, `main.rs`) | **Remove** (runtime) | No external engine pin once native. If an external engine remains interim, **Inline & Simplify**: verify digest at install only, cache (size+mtime+digest) and stat-check on spawn instead of hashing 49 MB each start; drop custom `sha256.rs`. |
| ZeroClaw config renderer + env max-token hack (`provider/zeroclaw.rs`, `runtime/config.rs`, client `engine_env`/`engine_cap_env`) | **Remove** | Provider configuration is already C4 JSON + `provider/request.rs`; delete TOML renderer, env override, `strip_hand_set_context_window`, and duplicated `selected()` logic. |
| Loopback OpenAI proxy + request/response translation (`provider/proxy/*`, `provider/execute/proxy/*`) | **Replace with Hutch-native** (interim **Inline & Simplify**) | Execute runs through `Router::run_task`/native streaming; eliminate the OpenAI round-trip, `ProxyAttribution`, per-request `SecretScrubber::collect`, and whole-body buffering. Interim: stream provider SSE chunks through to the caller, cache resolved secret values per run/config generation, and serialize only once. |
| ACP event ingest + unmapped chunk records (`channel/ingest.rs`, `ingest/tools.rs`, `scrub.rs` ACP matchers, `store/record.rs` event types) | **Replace with Hutch-native** | Add typed C3 (or next contract) streaming/tool events: message delta, reasoning delta (or explicit drop), tool call/args/result; stop persisting raw ACP JSON as unmapped for every token. Update TUI/desktop to consume typed events. Interim: coalesce chunk writes/batch fsync instead of per-chunk `sync_data`. |
| Permission bridge (`policy/bridge.rs`, `runtime/permission.rs`) | **Replace with Hutch-native** | Native runtime passes structured `Action` (tool/target/arguments) into the existing `hutch-policy` engine; remove summary-text heuristics and ACP option-id mapping. |
| Coding lane / practice ACP protocol duplication (`supervisor/coding/*`, `practice_acp.rs`) | **Inline & Simplify** | Share one JSON-RPC/ACP helper if OpenCode remains; better, route coding runs through the same native run pipeline. Reuse one notification/event mapper instead of three. |
| Store replay / `zeroclaw_ledger` (`store/replay/*`, `SourceKind::ZeroclawLedger`, `cli replay`, old fixtures) | **Remove** | Archive evidence docs/fixtures outside the runtime; delete replay parser and ledger source kind after existing desktop checks no longer call `hutch-daemon replay` from product paths. Keep a small dedicated compatibility test only if migration needs it. |
| Backend literals and defaults (`turn.rs`, `private/run.rs`, `bridge.rs`, policy projection, CLI, fixtures) | **Replace with Hutch-native** | Make `backend` optional/neutral (`hutch`, `opencode`, `provider` or absent); remove default `"zeroclaw"` fallback; migrate validation/schema and fixtures in one contract amendment. |
| Client engine discovery / env / paths (`tui/src/service.rs`, desktop `platform.rs`, `daemon_service.rs`, `service.rs`, `settings.rs`, `status.rs`) | **Replace with Hutch-native** | Clients only talk HTTP to the daemon; daemon owns engine/provider/model setup and reports capability in `/v1/setup` and `/v1/daemon/status`. Remove `HUTCH_ZEROCLAW_BIN`, `ZEROCLAW_*` env, and client-side source passing. |
| Spike evidence/tooling (`scripts/spike/*`, `scripts/check_supervisor.py`, `policy/evidence/s0_3_policy.py`, `docs/spike/*`) | **Remove** from active tree (or archive) | Keep only as frozen historical documents if needed; ensure no gate or product script depends on ZeroClaw-specific paths/names. |

---

## Part 2 — Performance & Speed Baseline

All measurements were run on this tree at commit `8647ef6` with the existing release binaries
(`target/release/hutch-daemon`, `hutch-desktop`, `hutch-tui`, `hutch-practice-acp`). Unless noted,
TUI/desktop are warm launches attaching to an already-listening daemon.

### 2.1 Cold start

**Commands**

```sh
# endpoint/startup/desktop census baseline (fixtures seeded by the harness)
python3 scripts/perf/measure_baseline.py \
  --out /tmp/opencode/audit/baseline-current.json \
  --report /tmp/opencode/audit/baseline-current.md

# engine start, API latency, dispatch and streaming scenarios
python3 .agent/audit/measure_extra.py

# TUI/desktop attach start + idle footprint (exact same session/method as TUI evidence)
python3 clients/tui/tools/measure_footprint.py \
  --app-data .agent/audit/fixture-footprint \
  --tui target/release/hutch-tui \
  --desktop target/release/hutch-desktop \
  --daemon target/release/hutch-daemon \
  --evidence .agent/audit/footprint --runs 3 --settle 5 --window 10
```

**Daemon boot (channel listening line; store open included)**

| Fixture records | Median ms | p95 ms | Min / Max |
|---:|---:|---:|---:|
| 1000 | 34.253 | 34.640 | 24.351 / 34.640 |
| 2000 | 44.908 | 58.078 | 40.938 / 58.078 |
| 4000 | 95.461 | 190.214 | 79.202 / 190.214 |
| empty fixture | 21.992 | — | single sample |

**Engine start-to-ready**

| Engine | Start-to-ready | Notes |
|---|---|---|
| Scripted ACP (zero chunks) | 52–101 ms across runs (12 samples, ~73 ms median; 52–62 ms when quiet) | Isolates supervisor spawn/config/initialize overhead; `POST /v1/daemon/start` wall time. |
| Pinned ZeroClaw 0.9.0 (warm installed) | **median 280.174 ms**; samples 273.607 / 280.174 / 294.025 ms; p95 294.025 ms | Status detail reports the initialize handshake itself took **33 ms**; ~247 ms is binary SHA-256 verify (49,444,960 bytes via pure-Rust `sha256_file`), config render/atomic fsync, spawn. |
| Pinned ZeroClaw first `serve --source` install+boot | **539.852 ms** | Copies + verifies 49 MB twice, writes installed record, then expires channel. |
| Stop (`POST /v1/daemon/stop`) | median 27.632 ms; samples 17.447 / 27.632 / 30.850 ms | |

**TUI launch**

| Mode | Starts ms | First-frame breakdown (timing log) |
|---|---|---|
| Attach (`HUTCH_DAEMON_URL`) | 604 / 560 / 589 (median 589 ms) | `start 0.103 ms`, `channel_connect 43.870 ms`, `worker_started 587.902 ms`, `first_frame 588.237 ms` → **~544 ms in synchronous prefetch before first frame** |
| Spawn daemon (`HUTCH_DAEMON_BIN`) | 624 / 610 warm (+1266 cold/first) | `channel_connect 58.093 / 47.800 ms`, `worker_started 616.440 / 605.641 ms`, `first_frame 616.844 / 606.009 ms` |

TUI idle: attach **13.25 MiB RSS**, 0.4% CPU, 1 process; spawn tree **26.71 MiB RSS**
(TUI + daemon), 1.7% CPU, 2 processes. Headless live stream (`--screen chat`, scripted 30 chunks
at 100 ms): first frame mark 349.6 ms with PTY drained.

**GUI startup-to-interactive (Tauri)**

Baseline warm `spawn_to_first_frame_ms` medians/p95 (tasks / approvals routes):

| Records | tasks median / p95 | approvals median / p95 |
|---:|---:|---:|
| 1000 | 1370 / 2533 ms | 1587 / 1692 ms |
| 2000 | 1659 / 1748 ms | 1613 / 1716 ms |
| 4000 | 1695 / 1946 ms | 1506 / 1795 ms |

Footprint attach (`#/chat/main`): starts 1409 / 1395 / 1306 ms. Warm desktop log stage deltas:
setup → navigation → skeleton → boot → first_frame spans ~1.07 s after setup. All warm routes are
above the 1,000 ms tracking budget on this host; the 1000-record tasks p95 includes one 2.5 s
outlier. Desktop idle tree: **541.43 MiB RSS**, 0.3% CPU, 3 processes (Tauri/WebKit tree).

### 2.2 IPC / API latency

**Endpoint baseline** (fresh loopback connection per request, 2 warmups + 9 samples, p95
nearest-rank; output files `/tmp/opencode/audit/baseline-current.{json,md}`):

| Endpoint | 1000 median ms | 2000 median ms | 4000 median ms | Log-log slope |
|---|---:|---:|---:|---:|
| `GET /v1/runs?limit=50` | 24.489 | 24.802 | 24.746 | 0.008 |
| `GET /v1/runs/{id}` | 25.233 | 25.097 | 25.138 | -0.003 |
| `GET /v1/runs/{id}/detail` | 24.798 | 24.984 | 24.836 | 0.001 |
| `GET /v1/runs/{id}/transcript` | 24.857 | 24.924 | 24.836 | -0.001 |
| `GET /v1/approvals` | 25.150 | 24.963 | 24.879 | -0.008 |
| `GET /v1/approvals/{id}` | 25.099 | 25.068 | 25.085 | -0.000 |
| `GET /v1/spend` | 24.679 | 24.410 | 24.142 | -0.016 |
| `GET /v1/runs/{id}/events` (first SSE event) | 25.199 | 25.195 | 25.191 | -0.000 |

**Extra probes on 1000-record fixture** (`measure_extra.py`): `/healthz` median 25.151 ms /
p95 25.372 (no auth, no store work), `/v1/daemon/status` median 25.073 / p95 25.429,
`/v1/runs?limit=200` median 24.896 / p95 25.479, `/v1/approvals?state=pending` median
25.084 / p95 25.437. A ~24–25 ms floor on every fresh connection comes from the 25 ms accept poll
loop (`daemon/src/channel/server.rs:13,24-30`), not store cost — all endpoints, including
`/healthz`, show it.

**Task dispatch** (`POST /v1/runs`, scripted ACP, btrfs fixture, 5 trials; `wait_terminal_tail`
via appended transcript records):

| Scenario | POST response median (p95) | POST → terminal median (p95) |
|---|---:|---:|
| 0 chunks | 40.835 ms (50.848) | 41.232 ms (62.878) |
| 200 chunks, burst | 34.353 ms (45.040) | 1984.567 ms (2219.453) |

Single-run detail (measurement order varies with disk state; use medians above for burst):
- 200 chunks: `post_to_first_chunk_record_ms` 61.6–98.9 ms, terminal 1935–1937 ms in two
  fresh runs.
- 1000 chunks burst: POST 49.919 ms, first SSE event 87.164 ms, first record 97.551 ms, first
  chunk 98.890 ms, terminal 9674.460 ms, 1002 stored records, 474,775 bytes.
- 50 chunks with 20 ms provider delay (1000 ms injected): POST 34.071 ms, first chunk 62.235 ms,
  terminal 1069.805 ms.
- 30 chunks with 100 ms provider delay (3000 ms injected): POST 29.456 ms, first chunk 131.508 ms,
  terminal 3056.719 ms.

### 2.3 Streaming / execution throughput and UI render lag

- **Time-to-first-event / first chunk:** SSE headers ~1.9–27.8 ms depending on accept-poll phase;
  first stored record ~32–98 ms; first streamed chunk record ~49–132 ms depending on injected ACP
  delay. For the 200-chunk burst first chunk record was 92.3 ms; for 1000 burst 98.9 ms; for
  30×100 ms 131.5 ms (100 ms provider delay + ~31 ms overhead).
- **Throughput is dominated by per-record persistence.** Each `agent_message_chunk` becomes an
  `unmapped` record and `Store::append` performs `write_all` + `flush` + `sync_data`, then
  re-parses the line to observe indexes (`daemon/src/store/index.rs:153-175`). On btrfs:
  200 chunks (95,571 stored bytes) → ~1.93–1.98 s terminal; 1000 chunks (474,775 bytes) →
  9.67 s terminal; **~9.5–10 ms per record**. The same 200-chunk burst on `/tmp` tmpfs completed in
  139 ms, confirming the cost is the per-record disk sync. `PERF-STORE-RESULTS.md` independently
  reports append median ~9.2–9.8 ms on btrfs. The SSE hub also tails the transcript file with a
  25 ms poll (`channel/hub.rs:13,103-131`), adding up to ~25 ms broadcast latency after an append.
- **TUI UI render lag (live stream):** with 30 chunks at 100 ms, daemon-side first chunk record
  arrived at 131.5 ms; first `tok0` became visible in the TUI PTY at **189.5 ms** (~58 ms
  render/coalescing lag, including the default 120 ms chunk window worst case; see
  `clients/tui/PERF-TUI-FRAMES-STATE-BACK.md` and `clients/tui/tests/t7_default_chunking.rs`).
  Last chunk visible at 3088.9 ms vs daemon terminal 3056.7 ms (~32 ms). TUI frame-cost tests
  (`clients/tui/tests/t7_perf_frames.rs`) assert flat frame cost as history grows from hundreds to
  thousands of records, but the stream is still fed one unmapped record per token.
- **Proxy path buffers the entire provider response:** `SystemHttp::send` reads to end and
  `curl_send` waits for `curl` output before returning (`daemon/src/provider/http.rs:66-90`,
  `http_curl.rs:8-33`), so a ZeroClaw proxied stream is not forwarded chunk-by-chunk; time-to-first
  token at ZeroClaw is effectively provider full completion time plus proxy/ACP/store overhead.

### 2.4 Resource footprint

**Idle / active process trees** (sampled from `/proc`, 5 s window after settle unless noted):

| Process tree | RSS | CPU | Threads / processes | Notes |
|---|---:|---:|---:|---|
| `hutch-daemon` (no engine) | 13.25 MiB (13,572 kB) | 0.6% | 7 threads / 1 proc | 1000-record fixture; 41 ms class boot; includes 50 ms health loop, 25 ms hub/server polls, scheduler loop. |
| `hutch-daemon` + scripted ACP | 25.24 MiB (25,844 kB) | 0.4% | 12 threads / 2 procs | Scripted Python ACP process included. |
| `hutch-daemon` + pinned ZeroClaw | **37.01 MiB (37,900 kB)** | 0.6% | 23 threads / 2 procs | Zig/Claw `zeroclaw-6c78ba` child; under 150 MB budget. |
| `hutch-tui` (attach) | 13.25 MiB (13,564 kB) | 0.4% | 1 proc | 10 s window; idle traffic below. |
| `hutch-tui` + spawned daemon | 26.71 MiB (27,352 kB) | 1.7% | 2 procs | Includes daemon process. |
| `hutch-desktop` (attach) | **541.43 MiB (554,428 kB)** | 0.3% | 3 procs (Tauri/WebKit) | Huge vs TUI; 10 s window. |
| Active run: daemon + scripted ACP, 200-chunk burst (1.73 s) | peak 27.64 MiB (28,300 kB) | avg ~7.5% CPU | 2 procs | 50 ms sampler; 1000-chunk burst earlier peaked ~30.05 MiB / ~8% CPU over ~10 s (harness included disk polling, approximate). |
| Parked-approval soak (baseline, 4000 records, 10.06 s) | — | 0.7% (0.07 s CPU) | — | Pending poll median 3.684 / p95 23.905 ms; long-poll 10,024 ms; 2 pending remaining. |

**TUI idle polling load** (adapter/proxy census over 10 s attached to daemon, daemon CPU sampled):
**88 requests in 10 s = 8.8 req/s**, daemon CPU 1.1%:
`GET /v1/runs/{id}/detail` 52, `/v1/approvals` 8, `/v1/daemon/status` 8, `/v1/setup` 8,
`/v1/standing-rules` 8, `/v1/runs?limit=200` 4; request median 24.207 ms (accept-poll floor).
The TUI `poll_tick` runs every 1 s and refreshes details for up to 9 run ids every 2 s
(`clients/tui/src/worker/poll.rs:17-19,76-89,205-252`), while `main.rs` prefetches sequentially.

**Binary / asset sizes**

| Artifact | Bytes | MiB |
|---|---:|---:|
| `target/release/hutch-daemon` | 6,769,168 | 6.46 |
| `target/release/hutch-desktop` | 15,001,672 | 14.31 |
| `target/release/hutch-tui` | 4,060,584 | 3.87 |
| `target/release/hutch-practice-acp` | 673,576 | 0.64 |
| pinned `zeroclaw` binary | 49,444,960 | 47.15 |
| `clients/desktop/web` (source/assets) | 1,330,213 | 1.27 |
| `clients/mobile/web` | 294,019 | 0.28 |

Fresh clean build output sizes were slightly different (`hutch-daemon` 6,781,104;
`hutch-tui` 4,040,688; `hutch-desktop` 14,991,592; `hutch-practice-acp` 673,536) — same shape.
No Tauri installer/bundle directory was produced by these checks; binary + web assets above are
the relevant bundle inputs. Historical S0.6 ZeroClaw footprint (unchanged binary): 49.44 MB on
disk, 18.29 MB gzipped, ~9–31 MB RSS depending on idle pass, 41.9–151.1 ms process-cold start.

**Build times (release, this host, fresh target dirs under `.agent/audit/`)**

| Build | Wall time |
|---|---:|
| Clean `cargo build --release -p hutch-daemon -p hutch-tui --bins` | 105.919 s |
| Clean `cargo build --release -p hutch-desktop --bins` | 500.636 s (8 m 20.6 s) |
| Incremental `cargo build --release -p hutch-daemon -p hutch-desktop -p hutch-tui --bins` (no source change) | 1.773 s (incl. cargo package-cache lock wait) |
| Historical S0.1 ZeroClaw from source (recorded in `docs/spike/S0.1-install.md`) | 39 m 56 s |

Commands:

```sh
# clean daemon + TUI (new empty CARGO_TARGET_DIR)
CARGO_TARGET_DIR=.agent/audit/target-clean-audit \
  cargo build --release -p hutch-daemon -p hutch-tui --bins

# clean desktop
CARGO_TARGET_DIR=.agent/audit/target-desktop-clean \
  cargo build --release -p hutch-desktop --bins

# incremental
cargo build --release -p hutch-daemon -p hutch-desktop -p hutch-tui --bins
```

### 2.5 Top bottlenecks (ranked)

1. **25 ms accept-poll quantization on every loopback request.**
   `daemon/src/channel/server.rs:13` (`ACCEPT_POLL = 25 ms`), `server.rs:24-30` nonblocking accept
   + sleep; same pattern at `provider/proxy/server.rs:13,38-46` (20 ms). Every client request opens
   a new TCP connection (`clients/tui/src/channel.rs:142-163`,
   `clients/desktop/src-tauri/src/channel.rs:146-173`), so each pays up to 25 ms. Measured: all API
   endpoints 24.1–25.2 ms median, `/healthz` 25.15 ms, TUI request median 24.21 ms; TUI prefetch
   of ~17 sequential requests costs ~544 ms before first frame; desktop makes 8–9 requests per
   launch. Replace polling accept with blocking accept + connection reuse / HTTP keep-alive (or a
   single persistent IPC stream), and avoid per-request threads.

2. **Per-token synchronous transcript persistence.**
   `channel/ingest.rs:118-141` stores every `agent_message_chunk` / `agent_thought_chunk` /
   tool progress as an `unmapped` record; `ingest/tools.rs:38-91` adds more unmapped progress
   records; `store/index.rs:153-175` does `write_all` + `flush` + `sync_data` + re-parse for each
   one under the store mutex. Measured on btrfs: ~9.5–10 ms per record; 200 chunks ~1.94–1.98 s,
   1000 chunks 9.67 s, 202/1002 records for a single response. This caps streaming throughput at
   ~100 chunks/s and makes latency/CPU scale with token count. Batch/coalesce stream records, move
   fsync off the hot path (or group commit), and add a typed streaming chunk event instead of
   persisting raw ACP JSON per chunk.

3. **ZeroClaw child start overhead (hash + config rewrite + spawn).**
   `runtime/child.rs:55-62` calls `Pin::verify` (`pin.rs:103-128`) on every start; `sha256_file`
   (`sha256.rs:157-174`) hashes 49,444,960 bytes in an 8 KB loop in pure Rust; `prepare_config`
   (`runtime/config.rs:6-27`) re-renders and fsyncs `config.toml` every spawn. Measured real
   ZeroClaw start-to-ready median 280.2 ms while the ACP initialize itself is 33 ms (~247 ms
   overhead); first install+boot 540 ms; scripted ACP takes 52–101 ms without 49 MB hashing.
   Verify only at install / cache digest, or remove the external engine.

4. **Provider proxy buffers, translates twice, spawns `curl`, and re-resolves secrets per request.**
   `provider/execute/proxy/mod.rs:35-73` parses an OpenAI request, rebuilds a `RunRequest`,
   `provider/execute/proxy/attempt.rs:28-80` calls `HttpTransport::send`, which for HTTPS spawns a
   new `curl` process per request (`provider/http.rs:52-58`, `http_curl.rs:8-33`) and buffers the
   whole response (`read_to_end` / `wait_with_output`); `answer.rs:159-176` parses the buffered
   body; `records.rs:37-88` returns the full `body` string; `proxy/server.rs:55-74` writes it once.
   `provider/execute/proxy/mod.rs:53-55` creates `SecretScrubber` and calls `scrub_json`, whose
   `collect()` (`scrub/saved.rs:51-58`) reloads provider/channel/subscription config files and
   resolves every secret reference (on Linux `secret-tool` subprocesses through
   `credentials/keychain_tool.rs`) on every proxied request. Result: no true token streaming to
   ZeroClaw, extra process spawn + full-response buffering + secret/catalog I/O per LLM call. Use
   a native HTTP client with streaming, cache secret scrub values per config/run, and eliminate
   the ZeroClaw callback proxy.

5. **TUI synchronous prefetch + chatty 1–2 s polling.**
   `clients/tui/src/main.rs:146-204` performs status/bots/providers/caps/approvals/rules/runs/
   detail + up-to-9 details + spend **sequentially before the first frame**; measured ~544 ms of
   the 589 ms launch is prefetch. `clients/tui/src/worker/poll.rs:17-19,76-89,205-252` polls
   status/setup/approvals/rules every 1 s, runs every 2 s, and up to 9 details every 2 s (52
   detail fetches/10 s; 8.8 req/s idle; daemon 1.1% CPU idle). Make prefetch concurrent/parallel
   or move data behind one snapshot endpoint; subscribe to server events (SSE) instead of
   polling details; only fetch details for the visible run/approval.

6. **Desktop WebKit footprint and startup vs budget.**
   Tauri shell idle tree 541.43 MiB RSS across 3 processes, warm first-frame medians 1.3–1.7 s
   (baseline tasks/approvals; p95 up to 2.53 s) against a 1,000 ms budget; clean desktop build
   500.6 s. Desktop census is now lean (8–9 requests/launch, 11 requests/300 s idle per
   `PERF-DESKTOP-STATE-BACK.md`), so the remaining cost is shell/webview startup and memory rather
   than daemon chatter. Consider lighter webview/runtime or lazy route boot for interactive
   budget; measure cold vs warm on reference hardware.

7. **Background polling loops / spin-waits and scheduler tick frequency.**
   `supervisor/lifecycle.rs:18-34` wakes every 50 ms (health handshake every 10 s);
   `runtime/child.rs:281-295` polls child exit every 25 ms; `channel/hub.rs:13,103-131` tails the
   transcript every 25 ms; `channel/server.rs` 25 ms; `provider/proxy/server.rs` 20 ms;
   `channel/routes/stream.rs:251` private SSE polls every 25 ms; `scheduler/runner.rs:29-79`
   sleeps in 50 ms steps and runs a full tick every 250 ms (`scheduler_records`,
   `bots::config::list`, triggers/watch/digest/brief), reading config and cloning records.
   Daemon idle 0.6% CPU (7 threads without engine, 23 with ZeroClaw); TUI attach idle adds 1.1%
   daemon CPU. Replace poll loops with event-driven notifications/blocking waits and lengthen the
   scheduler cadence with schedule-aware wakeups.

8. **Full-file store open/parse at boot and duplicated in-memory structures.**
   `store/mod.rs:168-208` reads the whole transcript via `read_to_string` and indexes every line
   with validation (`store/index.rs:185-203`), cloning records into `RecordLog`, `RunIndex`,
   `SpendIndex`, `ApprovalIndex`, scheduler records. Daemon boot scales with transcript size:
   34 ms (1000 records) → 45 ms (2000) → 95 ms (4000, 2.69 MB); p95 190 ms at 4000. Active
   daemon RSS ~25–30 MiB with scripted engine at 1000 records and grows with history. Use a
   persisted snapshot/index or on-demand tail/offset loading; avoid retaining duplicate full
   copies when only summaries are needed.

9. **State/log fsync and per-record re-serialization on control paths.**
   `supervisor/logs.rs:37-47` flushes on every log line; ACP child stdout/stderr lines are each
   written/flushed (`runtime/child.rs:204-232`); `persist_locked` calls
   `paths::write_atomic` (`paths.rs:110-126`, `sync_all` + rename) on each supervisor/run state
   transition (21 call sites across supervisor modules); `RecordDraft::to_json` clones payload
   (`store/record.rs:203`), `write_record` parses the just-written line back to `Json`
   (`store/index.rs:171`), `scrub_message` clones every non-scrub ACP line (`scrub/saved.rs:81-86`),
   `hub.broadcast` clones the record per subscriber (`hub.rs:160-175`), and read APIs clone events
   (`store/read.rs:104-120`). Batch state persistence/debounce log flushes, keep the record object
   instead of re-parsing, and use borrowed/shared values on hot read/broadcast paths.

---

### Reproduction artifacts (gitignored, local only)

- `.agent/audit/extra-results.json` — API probes, idle/active daemon, engine starts, dispatch/stream scenarios.
- `.agent/audit/extra-btrfs.json`, `.agent/audit/dispatch-trials.json`, `.agent/audit/stream-final.json`, `.agent/audit/ui-ref.json` — btrfs disk/append and dispatch/stream trials.
- `.agent/audit/baseline-current.json` / `.md` — full baseline rerun (`measure_baseline.py` output under `/tmp`).
- `.agent/audit/footprint/footprint.json`, `.agent/audit/footprint-spawn/results.json` — TUI/desktop attach + spawn starts and idle trees.
- `.agent/audit/tui-idle-traffic.json` — TUI 10 s request census and daemon CPU.
- `.agent/audit/tui-stream-lag.json` — live TUI stream visibility latency.

These files are not committed; `ARCH_PERF_AUDIT.md` itself is intentionally left uncommitted for
removal before merging to `main`.

---

## Part 3 — Phase 1 Daemon Speed Remediation (2026-12-22)

Scope: daemon channel IPC, transcript persistence, and boot/polling paths. Baseline rows were
re-measured on this tree with the Phase 0 release binary at `8647ef6` before edits
(`.agent/phase1-baseline.json`); after rows use the rebuilt release daemon after the changes
(`.agent/phase1-final.json`). Both runs used the same harness functions as
`.agent/audit/measure_extra.py`, on the same 8-CPU host with shared load (baseline load 3.94;
after load 14.38 — the after run was noisier, not quieter).

Commands:

```sh
cargo build --release -p hutch-daemon --bin hutch-daemon
python3 .agent/phase1_bench.py
```

| Measurement | Baseline (`8647ef6`) | After Phase 1 | Change |
|---|---:|---:|---:|
| Boot 1000 records (listening line, ms) | 29.021 | 21.384 | -26% |
| Boot 2000 records (ms) | 49.840 | 32.646 | -35% |
| Boot 4000 records (ms) | 85.176 | 57.170 | -33% |
| `GET /healthz` median (ms) | 25.160 | 0.617 | -98% |
| `GET /healthz` p95 (ms) | 25.400 | 0.679 | -97% |
| 200-chunk burst POST → terminal (ms) | 618.078 | 46.701 | -92% |
| 1000-chunk burst POST → terminal (ms) | 3633.773 | 177.378 | -95% |
| 1000-chunk SSE headers (ms) | 18.160 | 1.561 | -91% |

Notes on what changed:

- **IPC:** `channel/server.rs` and `provider/proxy/server.rs` now block in `accept` instead of
  polling a non-blocking listener every 25/20 ms. Shutdown is an explicit cancellation signal:
  `ChannelState::request_stop` notifies a condvar, wakes the accept thread with a loopback
  connection, stops the hub and private waiters, and `Channel::wait` joins and syncs the store.
  Accepted sockets set `TCP_NODELAY`; SSE frames are formatted into one buffer before one
  write (previously `Display` for `Json` drove many per-character socket writes).
- **Persistence:** transcript appends write immediately without `sync_data` per chunk. Syncs
  are coalesced to at most one per 250 ms, forced on `run.ended` / `run.interrupted` (turn
  completion), on `Store::sync()`, and on `Store` drop; `Channel::wait` calls `Store::sync` on
  clean shutdown. The parsed record returned to listeners is the persisted form, keeping hub
  events consistent with reopened reads.
- **Polling and boot:** the hub now broadcasts from `Store::on_append` instead of tailing the
  transcript every 25 ms; private SSE waits on the private-run condvar; the scheduler waits on
  the channel stop condvar at a 1 s cadence instead of 50 ms steps; supervisor health waits on
  the supervisor condvar until the next interval. Store open uses a no-escape fast path in the
  JSON string parser, shares records with the standing-rules replay instead of cloning them,
  moves parsed records into `RecordLog` once, and mutates the active log chunk in place.

Durability evidence: `daemon/tests/transcript_store.rs` appends 200 streamed chunks, ends the
run, forces clean sync, reopens the store, and verifies all 203 records including `run.ended`;
`daemon/tests/channel_health.rs` asserts `/healthz` median latency stays below an accept-poll
interval.

---

## Part 4 — Phase 2 Selective ZeroClaw Streamlining (2026-12-22)

Scope: dead legacy replay/ledger removal, ZeroClaw start overhead, loopback proxy streaming and
scrub caching, and ACP→C3 ingest/permission cleanup. ZeroClaw itself remains the external ACP
engine; no capability was rewritten. Commands:

```sh
cargo build --release -p hutch-daemon --bin hutch-daemon
python3 .agent/phase2_bench.py
```

The before run used the Phase 1 release daemon (host load 2.9); the after run used the rebuilt
release daemon (host load 15.7, noisier). Start/stream/proxy scenarios and fixtures are identical.

| Measurement | Before Phase 2 | After Phase 2 | Change |
|---|---:|---:|---:|
| ZeroClaw install+boot (`serve --source`) | 575.189 ms | 784.924 ms | load/noise; install verifies digests once |
| ZeroClaw start-to-ready median | 318.379 ms (handshake 35 ms) | **64.402 ms** (handshake 65 ms) | **~254 ms removed** (49 MB re-hash + config rewrite gone) |
| ZeroClaw start-to-ready min / max | 270.298 / 333.134 ms | 63.235 / 116.247 ms | |
| Scripted 1000-chunk burst POST→terminal | 111.352 ms | **67.862 ms** | 1002 → **4** stored records; 474,064 → 15,784 bytes |
| Scripted 200-chunk burst stored records | 202 records / 95,356 B | **4 records / 4,583 B** | 98% fewer records |
| Scripted 50×20 ms stream records | 52 records / 24,506 B | 20 records / 9,882 B | coalesced |
| Scripted 30×100 ms first chunk / terminal | 106.1 / 3014.9 ms | 124.2 / 3050.6 ms | same one-record-per-token path (100 ms > 50 ms window); latency within load noise |
| Proxy upstream streaming first body byte | 608.892 ms (full 600 ms buffered) | **109.633 ms** (first 100 ms chunk) | **true streaming; -499 ms time-to-first-token** |
| Proxy direct response total | 608.913 ms | 620.799 ms | same 8 SSE data chunks; remaining delta is host load |
| Proxy end-to-end ACP run POST→terminal | 631.573 ms | 660.023 ms | load noise; auth/provider path still passes |

What changed:

- **Legacy removal:** deleted `daemon/src/store/replay/` (S0.4 parser, 1019 lines),
  `SourceKind::ZeroclawLedger`, the CLI `replay` command and help entry, `daemon/tests/replay_s0_4.rs`,
  and `daemon/tests/fixtures/s0.4/`; `strip_hand_set_context_window` and the unused
  `rendered_config` parameter are gone; `provider/zeroclaw.rs` reuses the shared
  `selection::provider_order`/`select_candidate` routing seam instead of a duplicated selector.
  `policy_caps` now seeds its own store fixture; the desktop evidence harness copies an archived
  `clients/desktop/tools/fixtures/s04_store.jsonl` (the old replay output with the retired source
  kind mapped to `hutch`). Phase 0 spike scripts/docs remain as frozen historical evidence.
- **Startup tax:** `Pin::verify_cached` hashes an installed binary once, stores size+mtime+sha256
  in `<app-data>/bin/<binary>.verified.json`, and stat-checks on later starts; install/update still
  verify source and destination digests. `ensure_config_dir` renders in memory and writes/fsyncs
  `zeroclaw/config.toml` only when the content changed. Tests: pin cache invalidation and config
  no-rewrite.
- **Proxy path:** `HttpTransport::send_stream` adds streaming callbacks (plain HTTP streams headers
  then body chunks, chunked decoded incrementally; HTTPS curl runs `--no-buffer --include` and
  parses headers before streaming). `StreamForwarder` holds role/tool-only chunks until the first
  text/reasoning delta, so silent/invalid-tool failures still retry or return 502 before a 200 is
  committed, then forwards raw SSE chunks as they arrive. `ProxyServer` commits a 200 header lazily
  on the first chunk. `SecretScrubber` caches resolved values keyed by provider config generation
  and source-file size/mtime, shared by the router instead of re-collecting per request; the ACP
  ingest scrub only parses/scrubs messages that actually need it. Tests: `proxy_streaming` proves
  first-token forwarding before upstream completion; existing `deepseek_hardening::streaming` still
  proves invalid streamed tool arguments fail before execution with one retry.
- **ACP ingest / permission bridge:** streaming `agent_message_chunk` and `agent_thought_chunk`
  deltas coalesce within a 50 ms / 8 KiB window into bounded synthetic ACP update records (the
  shape clients already read), flushed before tool/terminal records; non-terminal
  `tool_call_update` progress no longer writes an unmapped record per update. The permission
  bridge is split into `bridge/permission.rs` + `bridge/summary.rs`: structured `rawInput` fields
  (`command`, `url`, `path`, `method`, recipients) are authoritative, the ACP summary is parsed
  once into known fields only as a fallback, and unknown comma segments stay in the command value.
  Tests: `ingest_coalesce` (500 message + 200 thought burst with a tool call preserves all text
  and tool args in ≤4 unmapped records), `policy_bridge` structured-field precedence and recipient
  parsing.

Verification commands run after the change (all exit 0):
`cargo test --workspace`, `cargo test -p hutch-daemon`,
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check`,
`python3 scripts/check_limits.py` (now skips the gitignored `.agent/` harness workspace), and
`guard-lines` over every changed source/test file (new files and functions pass; only pre-existing
>250-line files and pre-existing Python docstring/marker warnings remain). Raw benchmark outputs:
`.agent/phase2-baseline.json`, `.agent/phase2-after.json` (local, gitignored).

---

## Part 5 — Phase 3 TUI & Desktop Responsiveness (2026-12-22)

Scope: client startup, idle traffic and build hygiene. Daemon request floor and persistence were
already fixed in Phase 1/2. Measurements used fresh deterministic 1,000-record fixtures per run and
the existing harness methods:
`python3 clients/tui/tools/measure_footprint.py ... --runs 3 --settle 5 --window 10` (start times
from each client's first-frame mark relative to spawn; idle tree RSS over 10 s), and a counting
loopback proxy in `.agent/phase3_tui_idle.py` (10 s window after 1.5 s startup settle). The host
was shared and loaded during Phase 3 (load average 4.8–8.1 on 8 CPUs), so desktop first-frame
samples carry ±200 ms noise; both columns used the same fixture and harness. `.agent/` artifacts are
local and gitignored.

| Measurement | Before Phase 3 | After Phase 3 | Change |
|---|---:|---:|---:|
| TUI first frame, attach, median (3 runs) | 57 ms (50/57/76) | **30 ms** (24/30/58) | **-47%** (synchronous prefetch removed; baseline audit 589 ms was pre-Phase-1 IPC floor) |
| TUI idle requests (10 s window) | 110 requests, **11.0 req/s** | **0 requests, 0.0 req/s** | **-100%** |
| TUI idle daemon CPU | 0.7% | 0.0% | polling loop removed |
| TUI idle RSS | 13.14 MiB | 11.64 MiB | smaller idle process tree |
| Desktop warm first frame (`#/chat/main`), median (3 runs) | 1428 ms (1324/1428/1524) | **1302 ms** (1144/1302/1704) | **-9%** (~-126 ms) in noisy shared-host samples; navigation→boot stage reduced by ~100–130 ms |
| Desktop idle RSS (WebKitGTK tree) | 534.3 MiB | 553.0 MiB | unchanged within host/WebKit noise (532–555 MiB range); baseline-bound, no app retained buffers found |
| Desktop idle request polling | 60 s status heartbeat only | 60 s status heartbeat only | deferred boot presence/shortcuts reads; no new idle polling |

What changed:

- **TUI instant first frame:** `clients/tui/src/main.rs` no longer calls the synchronous
  `prefetch` routine (17 sequential HTTP reads) before rendering. It queues one asynchronous
  `WorkerCommand::RefreshAll` to the worker thread after spawning it; the initial shell paints as
  soon as channel connect finishes and state arrives as `AppEvent`s. First-run screen selection is
  applied on the first async `Setup` hydration when setup is incomplete.
- **TUI idle polling eliminated:** `clients/tui/src/worker.rs` now blocks on the worker command
  channel instead of waking every 1–2 s; `clients/tui/src/worker/poll.rs` removed `poll_tick` and
  its timers. Refresh happens on startup, user/screen actions, run completion and terminal
  `FocusGained` events (focus-change reporting enabled in `main.rs`, dispatched as
  `AppEvent::FocusGained` in `app/update.rs`). Idle request rate is 0 req/s.
- **Desktop warm startup:** `clients/desktop/web/src/shell/screens.js` lazily imports secondary
  route views (feed, activity, approvals, settings, spend, onboarding, files, receipts, gallery,
  private chat, etc.), and `bindings.js` lazily imports secondary screen binders. `main.js` keeps
  only critical boot data on the first-frame path (`appInfo`, `listChats`, `listAssistants`,
  `daemonStatus`, preferences) and defers presence snapshot, shortcuts, chat brief, caps and
  main-chat approvals into `shell/hydration.js` after `shell_first_frame`. The main chat route no
  longer renders its approval cards before first paint (main chat has no task dock; pending
  approvals come from `chat.needs_you`).
- **Desktop duplicate reads removed:** `real_chats::list_chats` now caches its computed list for
  up to the existing 2 s read-cache TTL keyed by app-data path, client base URL and
  `DaemonClient::cache_generation()` (bumped by cache invalidation); local chat writes clear the
  cache in `real_chats_cache.rs`. Boot `listChats` and the main-chat `getChat` / activity reads now
  share one computation instead of rebuilding every task/run summary twice.
- **Build hygiene:** audited workspace Cargo manifests and `cargo tree -d`. Duplicate transitive
  versions (`base64` 0.22/0.23 via Tauri/plist, `syn` 2/3, `digest` 0.10/0.11, `block-buffer`
  0.10/0.12, `cpufeatures` 0.2/0.3) come from Tauri/crypto transitive trees and cannot be aligned
  without changing release dependencies. Tauri `compression` (brotli) is the only removable
  feature found; removing it saved ~0.64 MiB of build-time brotli compilation but grew the desktop
  binary by ~638 KiB and showed no measurable startup gain, so it was left enabled for release
  quality. Removed the redundant `ed25519-dalek` duplicate dev-dependency from `daemon/Cargo.toml`
  (already a normal dependency). No new dependencies.

Live smoke (`.agent/phase3_smoke.py`): daemon auth returns 401 without/wrong bearer token and
200 with the token; `GET /healthz` stays open; authorized run SSE delivered 14 `record` events plus
`state` and terminal `run.ended`; wrong-token SSE returned 401; TUI attached with the token,
logged `first_frame` and rendered with no auth error; Desktop attached with the token, logged
`first_frame` and followed a slow scripted run's presence update over the live SSE path.

Verification commands run after the change (all exit 0): `cargo test -p hutch-tui`,
`cargo test -p hutch-desktop`, `cargo clippy -p hutch-tui --all-targets -- -D warnings`,
`cargo clippy -p hutch-desktop --all-targets -- -D warnings`,
`node --test clients/desktop/web/tests/`, `cargo fmt --all -- --check`,
`cargo build --release -p hutch-daemon -p hutch-tui --bins`,
`cargo build --release -p hutch-desktop --bin hutch-desktop`, `./scripts/check.sh` (workspace
format, clippy, typecheck, tests, size limits, dependency manifest, performance harness), and
`guard-lines` over changed files (new files/functions pass; only pre-existing >250-line files
remain, all under the repository's 400-line gate). Raw outputs: `.agent/phase3-before/`,
`.agent/phase3-after/`, `.agent/phase3_final/` (local, gitignored).
