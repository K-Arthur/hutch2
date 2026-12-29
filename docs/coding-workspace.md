# Coding workspace

Hutch Coding Workspace runs two real coding engines — **OpenCode** and
**Command Code** — behind one Hutch-owned session manager, policy gate,
approval queue and transcript store. The engine is never a C4 provider or model
entry. The architecture decision is
[ADR-0003](adr/0003-coding-workspace.md); the design is in
[design/coding-workspace.md](design/coding-workspace.md) and the Figma section
`AO · Coding workspace` in the Hutch design file.

## What is implemented

- **Native ACP control plane.** Both engines are launched as operator-installed
  binaries (`opencode acp`, `command-code acp` / `cmd acp`) over newline JSON-RPC
  2.0 stdio. The daemon's hand-written wire client lives in
  `daemon/src/coding/{protocol,process,process_io,caps,caps_options,caps_parse}.rs`.
  No ACP SDK or new dependency was added.
- **Capability negotiation.** `initialize` capabilities and `session/new`
  options are parsed and stored per process/session. Model, effort and mode
  changes are validated against what the engine advertised; unsupported
  requests return `422 unsupported_capability`. OpenCode's mode is a config
  option while Command Code's is a modes list; the client handles both rather
  than assuming identical features.
- **Narrow engine adapters.** `daemon/src/coding/opencode.rs` renders an
  isolated XDG config with every consequential permission set to `ask` and
  verifies it fails closed. `daemon/src/coding/commandcode.rs` supports isolated
  `HOME` + `COMMAND_CODE_API_KEY` from the allowlisted OS-keychain plan slot or
  explicit external `~/.commandcode` login. Neither adapter ever passes
  `--yolo`, `--trust`, or a permission bypass.
- **Process/session pool.** One process per `(engine, workspace, auth,
  model-source, trust)` variant, multiple sessions per process, pool cap and
  per-process session cap, idle session/process eviction, cancel escalation
  (`session/cancel` → bounded `session/close`/process teardown), orphan cleanup
  on shutdown. Sessions are durable in `coding/sessions.json` and mirrored to
  the transcript store; `session/load` restores context and drops replay
  updates.
- **Real coding loop.** Start a session from a registered repository, send
  natural-language prompts, plan mode (`plan`/`build`), native engine tools,
  file edits, shell command execution, terminal output and errors in the
  transcript, real Git status/diff review with conflict guard, `.hutch/checks.json`
  argv checks gated through PolicyGate, and policy-gated commit runs. Nothing is
  pushed automatically; no branch switch or reset is performed by Hutch.
- **Security.** Every `session/request_permission` is normalized by the engine
  adapter, fails closed for unknown/malformed shapes, enforces workspace
  boundary (including symlink and `..`/`file://`/`~` escapes), blocks secrets/
  destructive/network commands, then evaluates the existing `PolicyGate`.
  Approvals park in `/v1/approvals` and are decided once; `allow_always` and
  `reject_always` options are never selected. `git push`, force push,
  `reset --hard`, `clean`, credential paths, and system/network tools are hard
  denied; shell indirection is denied by policy confinement. Project
  `.opencode`/`.commandcode` config/hooks/MCP stay off until explicit
  per-workspace trust. Engine stdout/stderr/traces/tool output pass through the
  existing secret scrubber; keys only reach child environments, never files,
  logs or ARGVs.
- **Frontend.** Desktop routes `#/code`, `#/code/new`, `#/code/sessions`,
  `#/code/sessions/:id`, `#/code/engines` implement the AO screens using the
  existing design tokens/components, sidebar `Code` item, and real daemon data:
  workspaces/Git/trust, engine picker/auth/model/mode/effort, conversation with
  streaming deltas/tool calls/approval cards, changes with diff lines and
  conflict guard, checks, commands with real output, review and commit. No
  mock progress, fake output or simulated diffs. A Tauri generic bridge allows
  only `/v1/coding` routes with safe characters; existing run streaming events
  drive live updates.
- **C1 API.** `1.18.0` adds `/v1/coding/engines`, `/probe`, `/workspaces`,
  `/trust`, `/worktrees`, `/changes`, `/commit`, `/sessions`, `/sessions/{id}`,
  `/resume`, `/messages`, `/events`, `/cancel`, `/mode`, `/changes`,
  `/checks`. Legacy `/v1/coding/runs` remains compatible.

## Engines and authentication

| Engine | Binary | Native auth | Notes |
|---|---|---|---|
| OpenCode 2.6.7 | `opencode` or `$HUTCH_OPENCODE_BIN` | `hutch_router` proxy token (primary) or external OpenCode login | ACP protocol 1; `session/load`, `resume`, `list`, `fork`, `delete`, `close`; modes build/plan; image + embedded context; project config disabled when untrusted |
| Command Code 1.100.3 | `command-code` / `cmd` or `$HUTCH_COMMAND_CODE_BIN` | isolated HOME + `COMMAND_CODE_API_KEY` from plan-key keychain slot, or explicit external `~/.commandcode` login | ACP protocol 1; `default`/`plan` mapped to Build/Plan; never `auto-accept`/`dont-ask`/`bypass`; no `--trust` |

Authentication is detected without printing or copying credentials. OpenCode
engine-native auth needs an existing OpenCode login. Command Code external login
is opt-in and warns that it shares `~/.commandcode` sessions and trusted folders.
`GET /v1/coding/engines` reports `not_installed`, `needs_auth` or `ready`; the
engines screen has Re-probe/Test connection calling the real handshake.

## Setup

1. Keep the existing Hutch daemon/provider setup. Install OpenCode and/or
   Command Code yourself on `PATH` (or set the env overrides above). Hutch never
   bundles or redistributes them.
2. Start the daemon/desktop as usual. Open **Code**. Use **Add folder** to pick
   an existing local repository (absolute, readable and writable). Workspace
   registration adds a policy path allowlist (writes still park for approval)
   and a conservative development-command allowlist (all consequential commands
   park; destructive/network tools stay unlisted).
3. Open **Coding engines** and Test connection / Re-probe. For Command Code add
   a plan key under Settings → Connections/Subscriptions, or opt into external
   login when creating the session. OpenCode uses the Hutch router when a
   provider model is connected; engine-native mode uses your OpenCode login.
4. Start a session: choose workspace, optional new worktree branch, engine,
   auth, model source/model, Build or Plan, effort. Trust the folder explicitly
   if you want repository config/hooks/MCP/checks. Send a prompt.

## API and data layout

- Session metadata: `<app-data>/coding/sessions.json`; workspace registry:
  `<app-data>/coding/workspaces.json`; engine runtime/cache/config/traces:
  `<app-data>/coding/runtime/<engine>/<hash>/`; probes:
  `<app-data>/coding/probe/<engine>/`.
- Run status, counts, titles and cost are computed from the transcript store.
  Engine-reported usage is recorded as unverified; Hutch-router proxy cost
  remains Hutch-computed.
- Approvals use existing `/v1/approvals*`; engine permissions are evaluated with
  `PolicyGate::evaluate_coding_action` (explicit workspace boundary, allowlists,
  caps, standing rules, queue).

## Troubleshooting

| Problem | Cause / action |
|---|---|
| `engine_unavailable` | Binary missing on PATH; set `HUTCH_OPENCODE_BIN` / `HUTCH_COMMAND_CODE_BIN` and re-probe |
| `engine_auth_required` | Command Code plan key missing or external login unavailable; add plan key or choose external auth; OpenCode native needs `opencode auth login` |
| `config_missing` for `hutch_router` | Connect a provider/model in Hutch or choose `engine_native` |
| `workspace_untrusted` | Trust the workspace explicitly before running `.hutch/checks.json` or project config |
| `policy_denied` / approval waiting | Check `/v1/approvals`; destructive/credential commands are blocked by design, not approvable |
| `session_busy` | One prompt turn per session; wait/cancel or queue a follow-up in the UI |
| `session_pool_full` | Process/session pool cap reached; finish/cancel an idle session or raise limits |
| Stale engine after upgrade | Re-probe; capability negotiation fails unsupported model/mode requests closed |

## Verification

- Pure unit tests in `daemon/src/coding/{tests,permission_tests,git_tests}.rs`
  cover permission normalization fail-closed behavior (outside/symlink/secret/
  destructive/unknown/missing shapes), rememberable-option rejection, mode
  limits, stored option round-trip, policy allowlist preservation, workspace
  validation, Git status/prefix/patch parsing and branch validation.
- Desktop helper tests in `clients/desktop/web/tests/coding-workspace.test.js`
  cover route parsing/navigation, real transcript/tool/approval/usage
  conversation mapping, plan/check shaping, diff line numbering and conflict
  guard, and the coding client's encoded paths + Idempotency-Key writes.
- Real integration proofs (manual, ignored) were run with both operator-installed
  binaries and real local authentication:
  - **OpenCode 2.6.7** and **Command Code 1.100.3** (`external` login) through
    `daemon/tests/coding_workspace_real.rs` against the real hutch2 worktree at
    `b7425f5`: real `initialize` + probe, real prompt -> engine file tool ->
    policy-parked write approval in `/v1/approvals` -> `approve_once` -> file
    present -> `/changes` shows the file -> Plan/Build switch -> daemon restart
    and `session/load` resume -> real prompt cancellation
    (`REAL_CODING_PROOF ... mode_switch=true restart_resume=true cancel=true`).
    Run with
    `HUTCH_CODING_REAL_REPO=/path/to/repo HUTCH_CODING_REAL_ENGINE=opencode
    HUTCH_CODING_REAL_AUTH=external cargo test -p hutch-daemon --test
    coding_workspace_real -- --ignored --nocapture` (and `command_code`).
  - **OpenCode 2.6.7** and **Command Code 1.100.3** through
    `daemon/tests/coding_workspace_git_real.rs` with a real temporary Git
    repository: real engine ACP session, `.hutch/checks.json` command parked
    through PolicyGate -> approved -> executed, policy-gated real `git commit`
    approved -> verified in `git log`/clean tree, and real `git worktree add` on
    a new branch with the parent checkout unchanged
    (`REAL_CODING_GIT_PROOF ... checks=passed:... commit=... worktree=...`).
    Run with
    `HUTCH_CODING_REAL_ENGINE=opencode HUTCH_CODING_REAL_AUTH=external cargo
    test -p hutch-daemon --test coding_workspace_git_real -- --ignored
    --nocapture`.
- Automated gates: `./scripts/check.sh` (format, clippy, typecheck, workspace
  tests, limits, dependency manifest, contract versions, perf harness),
  `./clients/desktop/check.sh` (tokens, contrast, icons) and
  `node --test clients/desktop/web/tests/*.test.js` pass.
- **NOT VERIFIED in this environment:** an actual rendered desktop window
  walkthrough (visual/keyboard/screen-reader inspection against a live daemon);
  an OpenCode `hutch_router` proxy-mode model turn (isolated test app-data has
  no configured provider; engine-native auth was proven); a Command Code
  `plan_key` model turn (external login was proven; plan-key auth uses the
  existing keychain slot); and an end-to-end real-engine denial interaction
  (denial logic is covered by unit tests and PolicyGate tests, while the real
  engine flows above exercise approval + approve_once).
