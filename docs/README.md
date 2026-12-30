# docs

Product documentation: architecture notes, decisions, runbooks, and the notes
for the check suite. Slice and plan material stays at the repo root.

The Phase 0 spike record stays under [`spike/`](spike/) and is not rewritten; it
is the evidence the S0.8 verdict rests on. `BUILD-PLAN.md` and
`HUTCH-REBOOT-PLAN.md` at the root are synced by Muse, so build sessions do not
edit them here. Dated performance baselines live in
[`performance/`](performance/), produced by the harness in
[`scripts/perf/`](../scripts/perf/README.md).

## Runbooks and setup

- [audit-agents-bots-conversations.md](audit-agents-bots-conversations.md) —
  adversarial audit of agents, bots, bot packages and conversations: fixes,
  live checks, performance notes and open findings.
- [running-hutch.md](running-hutch.md) — **start here to run Hutch**: terminal app,
  desktop app, or both on one daemon, step by step, with stopping, data
  locations and a troubleshooting table.
- [README.md](../README.md) — prerequisites, pinned engine install, daemon/TUI/GUI
  run commands, credential setup, ports, environment variables and troubleshooting.
- [daemon/README.md](../daemon/README.md) — daemon build/run/config and the C1
  plus extension route inventory.
- [clients/desktop/README.md](../clients/desktop/README.md) — desktop build/run,
  live daemon connection, settings and checks.
- [clients/tui/README.md](../clients/tui/README.md) — TUI build/run, screens,
  shipped stubs and checks.
- [providers/README.md](providers/README.md) and
  [subscriptions/README.md](subscriptions/README.md) — API keys, plan keys,
  ChatGPT sign-in and credential storage.
- [media-providers.md](media-providers.md) — media, speech, music and search provider registry, async generation jobs/artifacts, ComfyUI security/endpoint management, provider-selectable web search, Desktop/TUI provider experience, real verification status and troubleshooting.
- [provider-integration-audit.md](provider-integration-audit.md) — provider
  audit, upstream reuse research, full capability matrix, Figma provider
  experience and slice plan (research deliverable, no product code).
- [provider-integration-matrix.md](provider-integration-matrix.md) — implemented
  provider integration matrix: canonical ids, protocols, auth routes and
  statuses, billing, endpoints, capabilities, local/SSRF rules and research-only
  entries.
- [vault-and-secure-sign-in.md](vault-and-secure-sign-in.md) — Vault key
  hierarchy and encryption, SecretRef resolution, audit chain, web account
  sign-in/session model, threat model and operator verification contract.
- [authentication.md](authentication.md) — implemented identity lifecycle,
  Argon2id passwords, sessions/refresh rotation, CSRF/headers, TOTP MFA and
  recovery, reauthentication, throttling, audit, deployment runbook,
  edge-case matrix, adversarial review and verification matrix.
- [tui/TUI-KEYBOARD-AND-INTERACTION.md](tui/TUI-KEYBOARD-AND-INTERACTION.md) —
  shipped keyboard map.
- [coding-workspace.md](coding-workspace.md) — OpenCode and Command Code coding workspace: architecture, authentication, setup, policy/approvals, routes, troubleshooting and verification.
- [approvals.md](approvals.md) — approval lifecycle and ACP adapter, Telegram
  one-time inline approvals and authorization, desktop approval screens,
  security semantics, troubleshooting and verification commands.
- [computer-use/README.md](computer-use/README.md) — browser use at level 0,
  take-over/hand-back and the loopback live panel, routines and webhook triggers,
  their real-environment QA record and limits.
- [extensions/README.md](extensions/README.md) — connectors, integrations,
  skills and plugins: how each is added, checked and removed, the security
  boundaries, and each phase's verification report.

The push-only relay forwarder (S4.1) lives in [`../relay/`](../relay/) with its
protocol and runbook in [relay/README.md](../relay/README.md) and the build
record in [relay/S4.1-STATE-BACK.md](../relay/S4.1-STATE-BACK.md).

Accounts and Relay + Sync (S4.2) live in [`../accounts/`](../accounts/) with
routes in [accounts/README.md](../accounts/README.md) and the build record and
differences in [accounts/S4.2-STATE-BACK.md](../accounts/S4.2-STATE-BACK.md).
