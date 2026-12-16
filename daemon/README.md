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
