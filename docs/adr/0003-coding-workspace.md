# ADR-0003: Coding Workspace / Coding Agent Mode

- Date: 2026-12-28 (upstream checked 2026-12-29 UTC)
- Status: Accepted architecture decision for the next implementation phase
- Scope: first-class coding workspaces backed by managed OpenCode and Command
  Code engines, reusing Hutch's ZeroClaw runtime, policy, approvals, store,
  proxy, conversations, and clients
- This ADR is research and design only. No application or frontend code changed.
- Implementation note (2026-12-28/29): P1–P6 coding workspace implemented in
  `daemon/src/coding/`, `daemon/src/channel/coding_workspace/`,
  `daemon/tests/coding_workspace_real.rs`, and Desktop
  `clients/desktop/web/src/shell/coding-*.js`; see `docs/coding-workspace.md` for
  the as-built architecture, routes, security model and verification.

## 1. Explicit decision

**Use native ACP (JSON-RPC 2.0, newline-delimited over stdio) as the common
control plane for both OpenCode and Command Code, behind a Hutch-owned,
engine-agnostic coding session manager. Keep engine-specific adapters narrow:
binary/version discovery, environment isolation, authentication, config
rendering, capability discovery, and permission payload normalisation.**

Decisions that follow from the evidence:

1. **Engines are not LLM providers.** `coding_engine` (`opencode`,
   `command_code`) is a separate dimension from `provider` / `model`. A run
   records `engine`, `engine_session_id`, `workspace_id`, `worktree`,
   `model_source`, and (when Hutch routes it) `provider` + `model`. Engine ids
   never enter the C4 provider directory or model catalog. Command Code remains
   a C4 provider for its Provider API independently of being a coding engine.
2. **Do not adopt an ACP SDK or adapter runtime now.** Keep the daemon's
   hand-written JSONL ACP wire code (schema-compatible with ACP v1 / schema
   1.26) and do not add `agent-client-protocol`, Tokio, Serde, or a Go/Node
   sidecar. The daemon has 19 declared crates and deliberately no extra daemon
   dependency; the existing client code is small and already exercised against
   real OpenCode. Revisit only if the wire surface grows enough to justify the
   dependency audit.
3. **Do not adopt `savid/acp-go-opencode` or `josephschmitt/opencode-acp`.**
   Both duplicate capabilities OpenCode now ships natively; one is unlicensed
   and stale, the other adds another runtime.
4. **Do not add another agent loop, scheduler, MCP host, or permission
   system.** ZeroClaw remains the assistant agent runtime. Coding engines own
   their native agent loop, subagents, skills, and plan mode; Hutch owns
   workspace/session lifecycle, policy, approvals, transcripts, proxy routing,
   cost accounting, and UI surfaces.
5. **Do not upgrade the pinned ZeroClaw 0.9.0 binary in this work.** Upstream
   v0.9.1 has fixes (`GHSA-c465-588p-7gpc`, ACP steering); re-pinning is a
   separate, verified slice, not a side effect of Coding Workspace.
6. **Backwards compatibility is mandatory.** Existing `/v1/coding/runs`,
   `coding_diff` artifacts, TUI diff screen, and Desktop diff card remain
   valid; new fields/routes are additive with C1/C3 version bumps and
   conformance records.

## 2. Local baseline and freshness warning

The checked-out tree was stale relative to origin when this research ran:

| Item | Observed |
|---|---|
| Working branch / HEAD | `agent/vault-secure-signin` at `4bdbaab2a451a9de52af173eb28919359615ed16` |
| `origin/main` HEAD | `b7425f5db9e65e778e31bf6c75e5d8c78ef00043` |
| Local working tree | 132 porcelain entries (modified/untracked), including unrelated Vault/Workflow work |
| Divergence | `HEAD` vs `origin/main`: 568 files, ~+54,035 / -2,036 lines |
| Local tools | OpenCode `v2.6.7`, Command Code `v1.100.3`, ZeroClaw `0.9.0 (6c78ba5)` |
| ZeroClaw pin | `daemon/src/supervisor/pin.rs`: version `0.9.0`, commit `6c78ba59bce6a3d5079cf0c0310488770e264ad4` |

**Decision:** the next phase must branch from a clean worktree of
`origin/main` (`b7425f5`), not from the stale dirty checkout. Findings below
use `origin/main` where the two differ. In particular `origin/main` already
contains the agents/conversations/session-pool work (C1 `1.17.0`, C3 `1.8.0`,
`supervisor/sessions.rs`, `supervisor/agents.rs`,
`policy/delegation_guard.rs`, `provider/proxy/principal` attribution,
`conversations/`), which is the correct foundation to reuse.

### 2.1 What already works (and is reusable)

- **ZeroClaw runtime and ACP supervision**: pinned `zeroclaw acp` over stdio;
  per-agent config, risk profile `supervised`, one provider entry and token per
  agent; proxy attribution is now principal-token based (`Principal::Agent`,
  `Principal::Run`) in `origin/main:daemon/src/provider/proxy/attribution.rs`.
- **ZeroClaw conversation session pool** (`origin/main:daemon/src/supervisor/sessions.rs`):
  per `(conversation, agent)` reuse, `session/load` reopen, replay-update
  filtering, 10-session cap with idle eviction, one-turn session close. P0
  spike (`docs/spike/P0-agents-sessions.md`) proved: per-agent workspaces,
  `session/load` replay with no marker, concurrent sessions, notification
  `session/cancel` completes in ~1.9 ms, 10-session cap, ~0.7 MiB per idle
  session.
- **Policy and approvals**: `PolicyGate` (`daemon/src/policy/mod.rs:43`),
  C2 decision engine, append-only approval queue, standing rules, spend caps,
  expiry/withdrawal, intent checker, and ACP permission translation
  (`policy/bridge/{mod,permission}.rs`). General runs already block on
  `PolicyGate` before tool execution.
- **Agent bridge and delegation**: per-run MCP bridge grants
  (`agent_bridge/registry.rs`), full-argument tool gating, and
  `policy/delegation_guard.rs` for bounded subagent delegation.
- **Conversations**: C1 `/v1/conversations`, C3 conversation/agent/session
  records, queued turns, turns run as ordinary runs through
  `channel/conversation_runner.rs`, session reuse via `TurnRunner`, handoff
  and group conversations. Coding conversations should reuse this substrate
  rather than invent a second thread store.
- **Existing coding lane** (`daemon/src/supervisor/coding/`, routes in
  `daemon/src/channel/coding.rs`):
  - OpenCode `opencode acp` spawn, `initialize` -> `session/new` ->
    `session/prompt` -> `session/close`; `session/cancel`; lossless ACP trace +
    C3 event mapping; policy-evaluated diff artifact; apply/discard;
    `.hutch/checks.json` lint/test gate with bounded fix attempts and
    self-review; workspace snapshot/confinement; per-run proxy token on
    `origin/main`.
  - Real evidence: `daemon/tests/coding_lane_real.rs` (ignored, manual) replays
    the S0.5 planted-bug fix on real OpenCode; existing tests cover edit,
    outside-workspace denial, gate, cancel, checks.
- **Provider/proxy/plan-key infrastructure**: C4 directory has `commandcode`
  (`https://api.commandcode.ai/provider/v1`, `CommandCode-Session-Id` header)
  and `opencode-go` (`x-opencode-session`), proxy attribution and
  session/conversation headers, allowlisted `plan_key` credential slots,
  `COMMAND_CODE_API_KEY`-compatible plan keys, and `openai`/chat-completions
  proxy route.
- **Clients**: Tauri desktop shell with hash router/state/component
  conventions and thin daemon forwarding (`commands_work.rs`,
  `state.js`); TUI coding diff screen (`clients/tui/src/ui/coding.rs`);
  C1/C3/C4 contracts and conformance/version gates; `scripts/check.sh`.

### 2.2 Incomplete, duplicated, or risky

| Area | Evidence | Gap |
|---|---|---|
| Coding engine abstraction | `supervisor/coding/settings.rs:114`, `config/render.rs:21` | Hard-coded OpenCode only; model config writes `openrouter/<id>` with a fixed `openrouter` provider block; no Command Code engine, no engine capability descriptor |
| Concurrency | `supervisor/coding/mod.rs:93-123` (`Mutex<Option<ActiveSession>>`) | One active coding run globally; no session/workspace parallelism or queueing |
| Session lifecycle | `supervisor/coding/protocol.rs:87`, `session.rs` | Only `session/new`, `session/prompt`, `session/cancel`, `session/close`; no `session/load`, `resume`, `list`, `fork`, `delete`, `additionalDirectories`; process exits each run; engine session id not durable/reusable; no replay filtering for coding |
| ACP richness | `config/render.rs`, `trace/map.rs` | No `session/set_config_option`/`mode` selection, no prompt images/resources, no elicitation/questions, no compaction, no usage capture; `mcpServers` always empty; `OPENCODE_CONFIG_PROJECT_DISABLE=1` blocks project config |
| Permission enforcement | `supervisor/coding/permission/mod.rs:93` vs `supervisor/runtime/permission.rs:10` | Coding lane answers OpenCode permissions by **workspace confinement only**; in-workspace shell/network/etc. can auto-allow. Only final diff file changes go through `PolicyGate` (`finalize.rs:38,202`). Not full C2/policy/approval parity |
| OpenCode v2 schema drift | `config/render.rs:71`, `config/verify.rs:40` | Emits V1 `permission` object (`edit`, `bash`, `webfetch`, ...). OpenCode 2.6.7 accepts V1 and normalises `bash`→`shell`, `write`/`patch`→`edit`, `task`→`subagent`, but native V2 is `permissions` rule array; can't express per-resource/command deny like `git push` |
| Workspace model | `bots/config.rs:33` (`workspace: String`), `setup/workspace.rs:115-175`, `policy/config.rs:107` | One workspace path per bot and one policy workspace; no workspace registry, multi-root access, Git status/diff/branch, worktrees, repo detection, or working-tree conflict handling |
| Snapshot semantics | `coding/diff/snapshot.rs` | Copies whole workspace excluding `.git`, reverts workspace to baseline after a turn, then reapplies approved changes; not Git-aware and dangerous for long-lived/multi-turn workspaces |
| Persistence | `coding/record.rs` (`coding_run_binding` unmapped) | Session bindings are unmapped per-run records only; no durable coding session index/projection; no session reopen/list/resume |
| UI | Desktop `views/chat.js`, `code-diff.js`; TUI `ui/coding.rs` | Only a diff card and a run diff screen; no workspace/engine/session picker, plan mode, terminal, task/agent list, or review/commit flow |
| Tests | `daemon/tests/coding_lane/*` and one ignored real test | Most tests use scripted fake OpenCode binaries; no real Command Code test; no session resume, permission-to-policy, multi-session, multi-workspace, Git/worktree, or engine-auth tests |
| Duplication | `supervisor/sessions.rs` vs `supervisor/coding/{process,session}`; `agent_bridge` vs `coding/permission` | Two ACP clients/process managers, two permission paths, two workspace notions; consolidate coding engines behind one manager and reuse policy/store/proxy |

### 2.3 Specific inventory findings (no assumptions of production readiness)

- **ToolHost:** no `ToolHost` struct exists in the tree. Tool execution is
  split between the agent MCP bridge (`agent_bridge/{rpc,call,registry}.rs`,
  full-argument policy calls) and the supervisor ACP permission loop
  (`supervisor/runtime/permission.rs` -> `PolicyGate`); `daemon/src/tools/`
  currently holds only cost/catalog helpers. Coding workspace must reuse these
  two boundaries, not invent a third.
- **Practice ACP:** `clients/desktop/src-tauri/src/practice_acp.rs` is a
  scripted tutorial stub (`write_file` permission demonstration), not a
  coding engine; `practice.rs` starts it through the real daemon/approval path.
  Do not mistake it for existing engine infrastructure.
- **Terminal/Git/tasks:** no terminal-execution service, Git library/pipeline,
  or worktree manager exists in the daemon. Terminal execution currently comes
  from the agent/engine shell tools and `.hutch/checks.json` argv commands;
  task management is routines/handoff/conversations, not coding tasks.
- **ACP code:** `supervisor/acp.rs` + `supervisor/coding/{protocol,process}` +
  `docs/spike/S0.5` are the only ACP client paths; `practice_acp` is a test
  server, and the pinned ZeroClaw is an ACP server, not a coding engine.
- **Secrets/auth:** `CredentialStore` allowlists provider/plan/channel/etc.
  slots (`provider/credentials.rs`); keys live in OS keychain or the enabled
  file fallback; plan keys have dedicated slots. Never add a new plaintext
  config path for engine keys.
- **UI:** Desktop shell is hash-routed (`clients/desktop/web/src/shell/router.js`)
  with `loadScreen` data loaders and component views; `origin/main` adds
  `abc-screens.js` for agents/conversations/bots. TUI has a Coding screen for
  run/diff display only. There is no coding workspace screen/route yet.

## 3. Upstream research (checked 2026-12-29 UTC)

| Upstream | License | Version / activity | Relevant findings | Decision |
|---|---|---|---|---|
| `agentclientprotocol/rust-sdk` | Apache-2.0 | v5.10.0 (2026-12-22), schema `1.26.1`, Rust 2024 MSRV 1.88 | Official client/agent/proxy/conductor crates, HTTP/WS transports, opt-in MCP-over-ACP and unstable protocol v2. Pulls Tokio, Serde, Schemars, rmcp, etc. | **Reference for wire schema/conformance tests; do not add as a dependency now** |
| `anomalyco/opencode` | MIT | v2.6.7 (2026-12-22); local binary is v2.6.7 | Native `opencode acp`; private server per process, no ACP port, one process many sessions. Local probe: protocol 1, `loadSession`, session caps `additionalDirectories/close/delete/fork/list/resume`, prompt `embeddedContext/image`, MCP `http:true`, `sse:false`; `session/new` returns `model` (368 options), `effort` (4), `mode` (2: build/plan); `session/list`, `resume`, `close`, `delete` all succeed; V1 config kept compatible in memory (`v1/config/migrate.ts`) | **Primary engine; native ACP; keep V1/V2 config emit+verify; add engine adapter for version/config/proxy** |
| Command Code CLI (`commandcode.ai/docs/{acp,agents,headless,settings,permissions,worktrees,sessions,byok,provider,mcp}`) | Proprietary, `UNLICENSED`; Node >=22 | Installed v1.100.3 (2026-12-24), no OS source repo | `cmd acp` / `command-code acp`; ACP keeps native tools, skills, permission engine, sessions. Local probe: protocol 1, `loadSession`, prompt image+embeddedContext, MCP `http:true/sse:false`, `sessionCapabilities` `list/resume/close` (no fork/delete/additionalDirectories), auth `command-code-cli`; isolated HOME `session/new` fails `-32000 Not authenticated`. Docs: one ACP process per project directory, many threads; threads replay/resume and share with `cmd --resume`; permission asks allow once/always, reject once/always; modes default/auto-accept/plan/dont-ask/bypass; model catalog + BYOK + effort + context meter; own file/shell tools (unsaved editor buffers invisible); project MCP/hooks only in trusted folder (ACP never approves trust); `COMMAND_CODE_API_KEY`, `CMD_ZDR=1`; sessions are append-only JSONL under `~/.commandcode/projects/<slug>/<id>.jsonl`; agents in `.commandcode/agents/` and `~/.commandcode/agents/` (General/Explore/Plan built-ins); worktrees `--worktree/-w`, managed under `~/.commandcode/worktrees` on branch `worktree-<name>`; headless `-p --output-format json` NDJSON events+result, `--continue/--resume`, `--permission-mode dont-ask`, `--yolo`, `--trust`, exit codes 0/1/3..10/130 | **Second engine via native `cmd acp`; adapter handles auth/isolation/trust/model/mode/permissions; never bundle or copy code; headless only as explicit later non-interactive option** |
| `savid/acp-go-opencode` | MIT | 0 stars; last commit 2026-10-22; Go | Adapter around shared `opencode serve` HTTP/SSE; supports load/resume, `_meta.opencode.options` (model, mode, effort, permission, env, extraPathDirs, outputSchema), stable ACP id + native session id; adds Go runtime + HTTP/SSE management | **Reference only (session option/native-id and permission mapping patterns); do not adopt** |
| `josephschmitt/opencode-acp` | No repo license (`None`) | 26 stars; last commit 2025-09-04; TypeScript | Old adapter spawns OpenCode server + per-session MCP bridge, disables OpenCode's built-in tools, maps cancel via abort; needs Node | **Reject: unlicensed, stale, superseded by native ACP, breaks native tools** |
| `zeroclaw-labs/zeroclaw` | Apache-2.0 metadata; repo has MIT OR Apache-2.0 | Pinned v0.9.0 `6c78ba5`; upstream v0.9.1 (2026-12-13, 533 commits/77 contributors) | v0.9.1 adds ACP turn steering `_zeroclaw/session/steer`, Telegram trust, providers; fixes shell path check `GHSA-c465-588p-7gpc`; breaking changes: Gemini CLI removal, IRC/Twitch plugins, cert ledger v2→4. Pinned 0.9.0 already proven for per-agent sessions, `session/load`, concurrency and cancel (P0) | **Keep pin; do not silently upgrade; separate re-pin slice with hash/ACP checks** |
| `nanocoai/nanoclaw` | MIT | v2026.11.0 stable (2026-11-20), beta 2026.12.0-beta.1; TypeScript | Always-on assistant, per-agent Linux containers, channel adapter catalog on `channels` branch, credential gateways; not an ACP coding engine | **Reference for isolation/channel boundaries only; reject integration (second runtime + Docker + Node)** |
| `openclaw/openclaw` | MIT | Very active, large TS repo | Gateway + 30+ chat channels; not a coding engine; Hutch deliberately chose ZeroClaw over OpenClaw | **Reject integration; reference only** |
| OpenWork (`openworklabs.com/docs/integrations/overview`) | Commercial docs (no code license offered) | Docs checked | AI Gateway + MCP Gateway + Skills Gateway; `opencode-openwork` plugin adds models/skills/tools to OpenCode; host-managed central admin | **Reject integration; conflicts with local-first BYOK and adds no ACP engine capability** |

Notes: `docs/spike/S0.5-acp-coding-session.md` (OpenCode 2.4.1) remains useful
for the split-`tool_call` argument shape, stream-only final content, and
`session/close` teardown. Local OpenCode 2.6.7 confirms the later capability
set; any version-dependent branch must probe `initialize` capabilities rather
than assume.

## 4. Capability matrix

Legend: **Y** verified by local probe or existing repo test; **D** documented
upstream, not live-verified here; **—** absent/not supported; **G** Hutch gap.

| Capability | Current Hutch coding lane | ZeroClaw 0.9.0 general runtime | OpenCode 2.6.7 ACP | Command Code 1.100.3 ACP |
|---|---|---|---|---|
| Transport | stdio JSONL (hand-written) | stdio JSONL | stdio JSONL, private server no port | stdio JSONL |
| Initialize / version | Y | Y | Y (`OpenCode 2.6.7`) | Y (`Command Code 1.100.3`) |
| New session | Y (cwd, no MCP) | Y (agentAlias + cwd; P0) | Y (cwd, mcpServers) | Y (cwd; auth required) |
| Load / resume | G | Y (P0, replay filter) | Y (`load`,`resume`; probe) | D; cap probe lists `loadSession` + `resume` |
| List / fork / delete | G | — / — / session/stop | Y list/fork/delete (probe) | D list; — fork/delete |
| Cancel | Y (`session/cancel` + close) | Y notification cancel (P0) | Y (`session/cancel`) | D ACP; CLI interrupt/close |
| Multiple sessions / parallel | G (one active run) | Y pooled, cap 10 | Y one process many sessions | D one process per project, many threads |
| Model / effort / mode selection | G (config model only) | Y proxy/config | Y `configOptions` model/effort/mode (probe) | D model picker/effort/modes |
| Plan mode | G | — (agent mode differs) | Y `mode: plan` option | D `plan` mode |
| Permissions ask → Hutch policy | G confinement only | Y PolicyGate + approvals | Y `request_permission` (V1/V2 config) | D permission engine prompts over ACP |
| Subagents / delegation | G | Y `delegate` guard (origin/main) | D agents/subagents | D General/Explore/Plan + custom agents |
| File edit + diff | Y snapshot/diff artifact | Y native tools | Y native tools + diffs | D native tools + diffs |
| Shell/terminal | Y via engine confinement | Y native shell | Y shell tool | D shell tool |
| Git worktrees | G | — (cwd workspace) | — via ACP (use Hutch Git) | D `--worktree`/`/worktree` |
| MCP | G (`mcpServers: []`) | Y hutch bridge + config | Y stdio/HTTP per session; no SSE | D user/local + editor stdio/HTTP; SSE skipped |
| Images / context blocks | G | partial | Y images + embedded context (probe) | Y image+embeddedContext (probe) |
| Questions / elicitation | G | — | D form elicitation (client opt-in) | D choice prompts via ACP |
| Usage / cost | G (ignored usage) | proxy-computed cost | usage in prompt result (draft RFD) | D context meter + cost |
| Auth / isolation | Y isolated XDG + proxy token | Y per-agent env tokens + config dir | Y XDG isolated, `--login` terminal auth | G isolated HOME fails auth; needs key env or explicit shared login |
| Persistence | G per-run only | Y saved sessions + `session/load` | Y saved sessions under isolated data | D project JSONL sessions |

ACP does **not** standardise permission `rawInput` shape, cost verification,
Git worktrees, or engine config formats. Those are handled in the narrow
adapters below, not by flattening everything to a lowest common denominator.

## 5. Proposed architecture and integration boundaries

### 5.1 Domain boundary and ownership

Add a first-class daemon domain (`daemon/src/coding/`) and keep existing
owners intact:

- **`coding::engine`**: engine descriptors (`id: "opencode" | "command_code"`,
  display name, binary resolution, version/capability probe, supported
  features such as `session_load`, `session_fork`, `images`,
  `questions`, `project_config`, `native_model_catalog`). No engine knowledge
  in C4 provider directory or model picker.
- **`coding::acp`**: generic newline JSON-RPC client for external engines
  (request/response correlation by id, notification dispatch, bounded line and
  payload limits, secret scrubbing before storage, stderr log capture). Reuse
  the proven protocol/process patterns from existing `supervisor/coding`,
  generalised only as far as the two engines need; do not merge it with the
  ZeroClaw supervisor client, whose session/pool semantics differ.
- **Narrow engine adapters**:
  - `coding::opencode`: render isolated XDG config (`OPENCODE_CONFIG_PROJECT_DISABLE=1`
    remains the untrusted-repo default until a trust gate exists), emit native
    V2 `permissions` rules plus V1-compatible fields only when verified, map
    model/effort/mode via config and `session/set_config_option`/`session/set_mode`,
    inject a per-run/session proxy token, probe capabilities; preserve native
    agents/commands/skills when the workspace is explicitly trusted.
  - `coding::commandcode`: resolve `command-code` / `cmd` binary; isolated
    HOME/config mode with `COMMAND_CODE_API_KEY` sourced from the allowlisted
    plan-key store (never written to files) or an explicit opt-in external-login
    mode using the user's real HOME (warn that it shares `~/.commandcode`
    sessions and trusted hooks); never auto-approve project trust; do not copy
    project hooks/MCP unless trusted; map modes/models/effort and permission
    prompts; set `CMD_ZDR=1` when the user's ZDR preference requires it.
- **`coding::session`**: durable session manager and process supervisor.
  Process key is `(engine, canonical workspace root)` because Command Code
  serves one project directory per process and OpenCode requires the session
  cwd to match on load/resume. Multiple threads/sessions share the process;
  pool cap/idle-close/reopen uses `session/load`/`resume`, with replay-update
  filtering (P0 finding: replayed `session/update` has no marker). Sessions
  are persisted in C3/store with an in-memory projection rebuilt on start;
  app-data holds only engine runtime/cache files and the session index needed
  before the store projection loads. One prompt at a time per session; runs
  across sessions/engines are concurrent; cancelling uses `session/cancel` and
  ends on the prompt response, with bounded teardown escalation (`close`/
  stdin EOF/kill).
- **`coding::workspace`**: workspace registry (canonical absolute path,
  label, policy allowlist entry, Git detection) and multi-workspace access.
  One workspace root per policy boundary; every engine `cwd` and
  `additionalDirectories` entry is checked against registered roots and
  policy allowlists. Git worktrees are managed by Hut with argv-only `git`
  (`git status`, `git diff`, `git worktree add/remove`, branch inspection);
  commit/push are explicit user actions with policy/approval coverage. Do not
  shell out through an engine to manage Git.
- **`coding::permission`**: engine-specific permission normalisers produce
  Hutch `Action` values (edit/write/delete/execute/network/other), then call
  existing `PolicyGate::evaluate`/`wait_for` and reply to ACP with
  allow-once/reject-once option matching. Unknown tool shapes, truncated or
  ambiguous payloads, and out-of-workspace paths **fail closed**. Keep a
  final diff gate for review, but tool-time policy is authoritative for shell,
  network, deletes, and edits.
- **`coding::trace`**: reuse C3 event store and secret scrubber; emit existing
  tool/approval/receipt/budget events plus additive engine/session/workspace
  fields/records. Engine-reported usage is recorded as unverified/computed,
  never as verified provider cost; proxy-routed calls keep Hutch's computed
  cost records.
- **`coding::conversation` link**: a coding session is attached to an agent
  conversation/thread and reuses C1 conversation/message/turn/events and
  existing run lifecycle (`/v1/runs/{id}/events`, cancel, approvals). Do not
  create a second chat/history store or a second approval UI.

### 5.2 Engine vs provider/model selection

New requests carry separate fields, for example:

- `engine`: `opencode` | `command_code`
- `workspace_id` and optional worktree request
- `model_source`: `hutch_router` | `engine_native` | `byok`
- for `hutch_router`: existing router provider/model choice (OpenCode speaks
  the loopback OpenAI-compatible proxy; proxy attribution uses the coding
  session/run principal and stable conversation id; plan-key routes keep
  `x-opencode-session` / `CommandCode-Session-Id` per conversation)
- for `engine_native`: engine catalog model id + effort/mode (Command Code
  default; OpenCode optional when the user chooses an OpenCode-authenticated
  model); UI labels cost as engine-reported/unverified unless Hutch computes it
- `mode`: engine-native mode (`build`, `plan`, etc.) validated against probed
  capabilities

Provider/model pickers never change the engine; engine pickers never change
which LLM provider is selected. No engine is added to C4 `ProviderKind` or
`provider/directory.rs`.

### 5.3 Security and approvals (non-negotiable invariants)

- **Tool-time policy, not confinement alone.** Replace the coding lane's
  auto-answer with `PolicyGate` evaluation for every engine permission request.
  Park consequential actions in the existing `/v1/approvals` queue; expiry
  fails closed; withdraw on run/session teardown. Keep outside-workspace
  rejection and record blocked proposals.
- **Workspace confinement** covers symlinks, `..`, `file://`, `~`, shell
  redirection/indirection (backticks, `$(...)`, newlines), and all
  `additionalDirectories`; every path must resolve inside the selected
  worktree/workspace allowlist. Policy deny rules must cover `git push`,
  force-push, network exfiltration, and credential access; per-command rules
  are expressible via OpenCode V2 `permissions` and Command Code `permissions`
  `allow/ask/deny` (deny wins).
- **Secrets**: only allowlisted credential references, resolved at spawn time
  into child environment (OpenCode proxy token; Command Code
  `COMMAND_CODE_API_KEY`; OpenCode Go/Command Code plan key when routed via
  proxy). Never write keys into config, logs, trace, transcript, or ARGVs;
  scrub all engine stdout/stderr and tool output through the existing
  `SecretScrubber`. Do not copy `~/.commandcode/auth.json`.
- **Untrusted repository config**: repository `.opencode`, `.commandcode`,
  hooks, MCP servers, and agents can alter execution. Default to no project
  config/hook loading; require an explicit per-workspace trust approval (new
  policy/approval event, audited) before enabling. Command Code's own folder
  trust is never granted automatically by ACP.
- **No host-level secret/process escalation**: no new network listener,
  no New scheduler, no direct provider calls from UI, no disabled policy
  checks. Reuse existing C2 action classes/reason codes; adding new closed
  enum values requires a contract amendment.

### 5.4 Session and workspace lifecycle

- Prompt turn: create a run through existing run lifecycle bound to
  `conversation_id`, `coding_session_id`, `engine_session_id`, `workspace_id`,
  `provider`/`model` (and `model_source`), then stream events on the existing
  run stream. Keep run correlation in Hutch (ACP has no run id).
- Persist session metadata and transitions in C3; compute counts/status from
  the transcript store, never cached separately in clients. Keep existing
  `/v1/coding/runs` as a compatibility endpoint creating a one-turn session
  with current diff-artifact semantics.
- Workspace changes: for Git workspaces, use Git status/diff plus a
  pre-turn backup/snapshot and review/revert flow; do not silently reset the
  repository to baseline each turn. For non-Git workspaces retain content
  snapshots. Detect conflicting user edits outside the session and refuse
  overwrite or require merge; never touch `.git` internals by hand.
- Multi-workspace: one process per canonical workspace root; multiple
  workspaces run concurrently subject to policy and engine limits. Changing
  workspace in a session requires a new session (engine cwd/project rules).

### 5.5 Client/UI boundaries (not implemented in this phase)

- Daemon C1 additive routes (proposal; contract version bump + conformance):
  `GET /v1/coding/engines`, `POST/GET /v1/coding/workspaces`,
  `POST/GET /v1/coding/sessions`, `GET /v1/coding/sessions/{id}`,
  `POST /v1/coding/sessions/{id}/messages` (creates run and returns run id),
  `GET /v1/coding/sessions/{id}/events` (or reuse run stream),
  `POST /v1/coding/sessions/{id}/cancel` (or existing run cancel),
  workspace/worktree endpoints. Approvals remain `/v1/approvals*`.
- Tauri commands remain thin forwarders (no provider/engine internals in UI).
  Desktop screen/routing/state/components follow existing shell conventions
  and the design-system/Figma rules; TUI coding screen expands beyond diff to
  workspaces/sessions/plan/review, keyboard-first. No UI work starts until the
  daemon contract and design are approved.

### 5.6 Reuse / adapt / build summary

| Reuse unchanged | Adapt or generalise | Build new |
|---|---|---|
| `PolicyGate`, C2 engine, approval queue/standing rules, spend caps, intent checker; C3 store/scrubber/conformance; proxy router/attribution/plan-key credentials; agent bridge grants; conversations/turns/handoff; routines/scheduler; ZeroClaw supervisor/pin; existing `/v1/coding/runs` compatibility surface; TUI/Desktop diff components | Existing `supervisor/coding` ACP/process/trace/checks/diff code into an engine-agnostic coding domain; permission path from confinement-only to engine permission normalisers + `PolicyGate`; workspace resolution from single bot/policy path to registered multi-workspace roots; conversation session runner to accept coding engine sessions and bindings; OpenCode config renderer to emit/verify native V2 permissions and model/effort/mode options; C1/C3 additive contracts and client forwarders | Command Code engine adapter (auth/isolation/trust/mode/model/permissions); durable coding session index + process pool with load/replay/cancel; Git-aware workspace service and worktree manager; tool-time policy normalisers for both engines' permission payloads; coding workspace/conversation UI (Figma first) and TUI surface; real-binary integration/probe harnesses |

## 6. Dependency and license decisions

- **New Cargo dependencies: none.** No ACP SDK, no Tokio/Serde in the daemon,
  no `git2`, no new HTTP library. Use the existing hand-written JSON/SHA-256,
  std threads/processes, and argv-only system `git`.
- **External binaries remain operator-installed** (same pattern as FFmpeg and
  ZeroClaw): OpenCode (MIT, pin/detect compatible version, verified binary
  discovery) and Command Code (proprietary `UNLICENSED`, never bundled,
  redistributed, vendored, or copied; document operator install and personal
  plan terms). Add notices/references in `daemon/THIRD_PARTY_NOTICES.md` and
  `docs/dependencies.md` without claiming distribution of these engines.
- **ZeroClaw pin unchanged** (`0.9.0`, `6c78ba5`). If a later slice re-pins to
  `0.9.1`, it must update `supervisor/pin.rs` size/SHA per target, re-run ACP
  initialize/stream/cancel/session/load and MCP/skills checks, and document
  breaking changes. No implicit upgrade.

## 7. Implementation sequence (next phases, each a bounded slice)

1. **P1 — Fresh base + contracts/spike proofs.** Start from `origin/main`
   worktree; define C1/C3 additive coding engine/session/workspace shapes and
   conformance; record real handshake/version probes for OpenCode and Command
   Code (handshake only needs no model call; live Command Code auth proof with
   operator key).
2. **P2 — Generic coding ACP engine layer + policy parity.** Extract shared
   ACP engine client/process manager from existing coding lane without changing
   `/v1/coding/runs`; add tool-time `PolicyGate` permission path with
   engine-specific normalisers and fail-closed tests; add cancel/timeout/
   orphan cleanup.
3. **P3 — Persistent sessions and concurrency.** Session store/projection,
   per-(engine, workspace) process supervision, pool with idle close and
   `session/load`/`resume` replay filtering, multi-session queueing, durable
   engine/workspace/model bindings, usage capture.
4. **P4 — Command Code adapter.** Auth modes (isolated HOME + plan key env,
   explicit external login), binary/version/capability probe, trusted-folder
   gate, mode/model/effort mapping, permission normalisation, real integration
   test with non-fixture proof and documented open issues if live auth is
   absent.
5. **P5 — Workspace and Git manager.** Workspace registry, multi-root policy,
   Git status/diff/branch/commit (approval), worktrees via argv `git`,
   snapshot/backup/conflict handling, `.hutch/checks.json` integration.
6. **P6 — UI/conversations integration.** Design in Figma first (repo AGENTS
   rules), implement Desktop route/panels and TUI coding workspace using
   existing conversations/runs/approvals; accessibility and no-color-only
   status; no new state source.
7. **P7 — Hardening and proof.** Adversarial security tests, concurrency/
   restart/resume/cancel tests, real OpenCode and Command Code E2E proofs
   (no fixture-only claims), docs/CHANGELOG/PLAN/notices sync, `check.sh`,
   benchmark footprint.

## 8. Verification strategy

Acceptance must include both automated gates and real-executable proof:

- **Gate:** `./scripts/check.sh` (fmt, clippy, typecheck, unit tests, size
  limits, dependency manifest, contract/version gates) and `guard-lines` on
  changed files. New Rust modules stay under the repo's 400-line/60-function
  limits (and global worker limits where applicable).
- **Protocol conformance probes (real installed binaries, no model calls):**
  OpenCode `initialize` capability assertion, `session/new` config options,
  `session/list`, `resume`, `close`, `delete`; Command Code `initialize`
  capability assertion and auth/trust preflight. Scripts must use isolated
  XDG/HOME and assert no user `~/.opencode` or `~/.commandcode` state changed.
- **Real end-to-end coding proofs:** reuse the S0.5 planted-bug repo with
  OpenCode through the Hutch proxy (real run, real edit/check/diff/apply/
  approval); add a real Command Code run on a disposable repo using an
  operator-supplied API key or explicit external login, verifying edit, test,
  approval allow/deny, session persistence/resume, and cancellation. A
  fixture/fake-engine test alone is not proof; report missing live credentials
  as a named pending proof, never fake it.
- **Security/adversarial suite:** symlink and `..` escape, shell indirection
  (`$(...)`, backticks, newlines, redirects), outside-workspace read/write,
  network/credential exfil attempts, malformed/unknown ACP permission shapes
  fail closed, approval deny/expire/withdraw, project hook/trust refusal,
  secret leakage scan across config/log/trace/store/UI, process kill/orphan
  cleanup, oversized/unicode/empty prompts and line limits, concurrent sessions
  on same/different workspaces, engine crash/restart/reconnect.
- **Compatibility/regression:** existing `coding_lane` tests, ignored
  `coding_lane_real`, C1/C3/C4 conformance, TUI/Desktop existing coding diff
  tests, `docs-verify`/version checks; no breaking change to existing
  `/v1/coding/runs` shape.
- **Manual QA against Figma/design rules** for any UI phase: scripted review +
  full-size visual review per repository AGENTS.md; report node ids and
  verified states.

## 9. Open questions to close with evidence before/inside P1

- Confirm OpenCode `OPENCODE_CONFIG_PROJECT_DISABLE=1` exact scope (project
  config vs AGENTS.md/instructions/agents/MCP) from source or a controlled
  probe before defining project-trust behavior.
- Confirm Command Code ACP `session/new`/config options/mode/permission shapes
  with a real authenticated account (isolated probe cannot pass auth); verify
  `COMMAND_CODE_API_KEY` accepts the stored plan-key class and how project
  trust/hook loading is controlled under isolated HOME.
- Confirm Command Code ACP cancel semantics (standard `session/cancel` support
  and prompt terminal response) and replay behavior on reopen; if absent,
  adapter must define a bounded close/restart fallback and record it as
  engine-specific.
- Confirm OpenCode V2 native `permissions` array syntax handles all required
  policy examples (`git push` deny, network, external directory) while keeping
  `ask` for tool calls that must reach Hutch's `PolicyGate`.

## 10. References

- Local: `daemon/src/supervisor/coding/*`, `daemon/src/channel/coding.rs`,
  `daemon/src/policy/*`, `daemon/src/agent_bridge/*`,
  `daemon/src/supervisor/{acp.rs,sessions.rs,agents.rs}` on `origin/main`,
  `daemon/src/conversations/*`, `daemon/src/provider/{proxy,directory,zeroclaw,credentials}.rs`,
  `docs/spike/S0.2-drive.md`, `S0.3-interception.md`, `S0.4-budget-transcript.md`,
  `S0.5-acp-coding-session.md`, `P0-agents-sessions.md`.
- Upstream: `agentclientprotocol/rust-sdk` v5.10.0; `anomalyco/opencode`
  v2.6.7; `zeroclaw-labs/zeroclaw` v0.9.0/v0.9.1; `nanocoai/nanoclaw`
  v2026.11.0; `savid/acp-go-opencode`; `josephschmitt/opencode-acp`;
  `docs.openclaw.ai/channels`; `docs.nanoclaw.dev/channels/overview`;
  `openworklabs.com/docs/integrations/overview`;
  `commandcode.ai/docs/{acp,agents,headless,settings,permissions,worktrees,sessions,byok,provider,mcp}`.
