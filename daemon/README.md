# daemon

Hutch's local daemon core: the long-running service that supervises the
ZeroClaw daemon, owns run lifecycle and the transcript store, and serves the
versioned C1 client API. Product code lands here from S1.3 onward.

Not here: policy decisions (`policy/`), contract definitions (`contracts/`), or
any client UI (`clients/`).

## Supervisor (S1.3)

- `src/supervisor/` — install, start, stop, health check, update, log capture,
  and the intended-state machine. Readiness is always the ACP `initialize`
  result, never process existence. An exit is a failure only when the intended
  state was running; a requested stop is always clean.
- `src/main.rs` — the `hutch-daemon` probe CLI: `install`, `probe`, `update`,
  `status`, `logs`, `version`.
- Pin: `src/supervisor/pin.rs` (ZeroClaw 0.9.0, commit `6c78ba5…`, 49,444,960
  bytes, SHA-256 `665ea13…`). The active and previous pins are recorded in
  `<app-data>/installed.json`; binaries live in `<app-data>/bin/`.
- Logs: `<app-data>/logs/zeroclaw.log`, exposed through the supervisor and the
  `logs` command. App-data defaults to `~/.local/share/hutch` on Linux and can
  be overridden with `HUTCH_APP_DATA`.
- Scripted evidence against the real pinned binary:
  `scripts/check_supervisor.py crash` and
  `scripts/check_supervisor.py metrics`.

## Transcript store (S1.4)

- `src/store/` — the append-only C3 store. One JSON record per line at
  `<app-data>/transcript/events.jsonl`; `store_seq` is assigned by the store and
  fsynced with each append, and the file is never rewritten. Every C3 event type
  is validated against the frozen schema; a record that cannot be mapped is
  stored as an explicit `unmapped` record with its full source entry, never
  dropped.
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
- Read surface: `hutch-daemon runs`, `run --run-id`, `rollups` and `replay
  --fixture daemon/tests/fixtures/s0.4`. The replay copies the S0.4 parsed
  transcript verbatim (35 records: 16 events, 19 unmapped) and checks the
  rollup at the serving endpoint: `$0.00015904`.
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
