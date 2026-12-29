# PLAN

- [x] EMAIL_ACCOUNTS — Email connections and email-management capabilities (Gmail, Microsoft 365, IMAP/SMTP, OAuth, drafts, approval-gated send, actions, agent tools, Desktop/TUI approvals)
- [x] EMAIL_AUDIT — Production verification and hardening audit of the email integration (live provider checks BLOCKED: no configured accounts or credentials; no emails sent or real mailboxes changed)
- [x] IDENTITY_AUTH — Hardened identity/authentication/sessions follow-up: TOTP MFA + single-use recovery codes, verified email change, account deletion, reauthentication matrix, session/device management, refresh grace + replay, cross-instance shared store, hardened UI/headers, 62 tests + 34-check real-binary smoke; WebAuthn/OIDC deferred, external SMTP blocked
- [x] CODING_WORKSPACE — Hutch Coding Workspace: OpenCode + Command Code native ACP integration, policy/approvals, workspaces/Git/checks, durable sessions, Desktop Code screens and real engine proofs
- [x] CU_QA_AUDIT — Independent adversarial QA of computer use and automation: real browser/engine/scheduler validation, egress proxy and threat-model fixes, real-environment measurements and limits
- [x] CU_M3_BREADTH — Browser use: history, scroll, select, wait, tabs, upload, download and approval revalidation
- [x] AUTO_PHASE2 — Autonomous Agent Pivot Phase 2: First-Class Skills Runtime & Curated GitHub MCP Integration
- [x] AUDIT_ABC — Adversarial audit of agents, bots, bot packages and conversations (fixes, regression tests and `docs/audit-agents-bots-conversations.md`)
- [x] AUTO_PHASE1 — Autonomous Agent Pivot Phase 1: Multi-Model Engine, DeepSeek-V4.1-Flash & Multimodal Tool Passthrough
- [x] FEAT_PHASE1 — Persistent mode on Responses API models
- [x] VOICE_PHASE1 — Voice Phase 1: Core Real-Time Voice Engine & Daemon Service
- [x] VOICE_PHASE2 — Voice Phase 2: Desktop & TUI real-time Voice Mode UX
- [x] FEAT_PHASE5 — End-to-end QA, code review and merge-readiness handoff
- [x] CREATOR_PHASE2 — Track B Phase 2: Content planning, multi-platform creation & social scheduling
- [x] CREATOR_PHASE4 — Benchmarks, hardening, licensing & merge readiness
- [x] VAULT_SECURE_SIGNIN — Encrypted Vault (XChaCha20-Poly1305 key hierarchy, rotation, audit chain, capabilities, SecretRef resolver, allowlist/fallback integration, channel routes, CLI, Desktop Settings > Vault) and secure accounts sign-in (Argon2id, rotating cookie sessions, CSRF/Origin, throttling, reauth, email verification/reset, audit, hardened config) with real-binary verification
- [x] HITL_APPROVALS — Production human-in-the-loop approvals: ACP permission adapter fix, approval lifecycle hardening, Telegram inline one-time approvals, desktop Figma inbox/detail/dialog/states and integration tests
- [x] CU_M6 — Computer approvals with a redacted page picture + typed target, run-scoped `allow_run` grants, desktop AH02/AH03 in the HITL approvals screens, terminal 64, phone AJ04/AJ05; uploads/downloads on the same path across all 14 browser tools
