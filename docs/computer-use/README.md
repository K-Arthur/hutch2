# Computer use and automation

Hutch's computer use and automation work follows the Phase 0 assessment
("Hutch computer use and automation: Phase 0 architecture assessment") and
the Figma designs in Hutch — Design Foundation (desktop sections AF to AK,
TUI section 12). It ships in milestones, one slice per pull request.

| Milestone | What it does | Notes |
| --- | --- | --- |
| M0 Gate hardening | Every ZeroClaw tool call that needs approval reaches Hutch's gate; ZeroClaw's own scheduler, browser and screenshot tools are never offered | [m0-gate.md](m0-gate.md) |
| M1 Routine core | Routines on the existing scheduler records, with retries that never repeat a side effect | [m1-routines.md](m1-routines.md) |
| M2 Trigger hardening | Per-trigger webhook tokens in a header, idempotency, size and rate limits, events marked as outside data | [m2-hooks.md](m2-hooks.md) |
| M3 Browser use | Browser use at isolation level 0 through Hutch's bridge | [m3-browser.md](m3-browser.md) |
| M4 Clients | Desktop and TUI screens from the Figma designs | terminal routine files: [m4-tui-routines.md](m4-tui-routines.md); desktop routines list, editor, history and webhook triggers: [m4-desktop-routines.md](m4-desktop-routines.md); the rest planned |
| M5 Computer use routes | What the computer use screens read and change: diagnostics, browsers open now, each assistant's computer access and profile, a run's browser steps | [m5-computer-routes.md](m5-computer-routes.md); desktop screens: [m5-desktop-computer.md](m5-desktop-computer.md); terminal screen: [m5-tui-computer.md](m5-tui-computer.md) |
| M6 Routine workflow | Routine schema 1.1.0 (Ask, Wait, typed page-change condition, Notify), webhook and watcher triggers, routine hook tokens, delivery to conversation and Feed, failure alerts and working-again notices, C1 1.20.0 routes and desktop/TUI AQ07–AQ09 screens | [m6-routine-workflow.md](m6-routine-workflow.md) |
| M6 Per-assistant allowed sites | Each assistant's capability grant holds its own allowed domains; a site must be on both its list and the global policy allowlist (narrow only, never widen), with Add site on desktop AG05 and terminal screen 63 | [agent-sites.md](agent-sites.md) |
| Browser take-over | Pause an assistant's browser, work in it through the loopback live panel, hand it back; the run waits without stalling and the agent sees the changed page | [browser-takeover.md](browser-takeover.md) |
| QA audit (2026-12-28) | Independent adversarial QA on the real browser, engine, scheduler and local filesystem; security fixes, performance measurements and the remaining limits | [qa-2026-12-28.md](qa-2026-12-28.md) |
| M6 Computer approvals | Kind `computer` approvals with the redacted page picture and typed target, `allow_run` run grants, desktop AH02/AH03 in the HITL approvals screens, terminal 64, phone AJ04/AJ05; uploads/downloads on the same path across all 14 browser tools | [m6-computer-approvals.md](m6-computer-approvals.md) |
| QA audit (2026-12-29) | Second independent adversarial review on `origin/main` (`30f8137`, plus PR #157 approval merge audit at `3f48980`): real browser/engine/scheduler rerun, real-browser secret-field/key/scoping tests and fixes, approval-picture redaction hardening (shadow/iframe/MutationObserver fail-closed verification), link target correction, screenshot SHA-256 read check, grant/TUI hardening, performance measurements, blocked desktop/Wayland limits | [qa-2026-12-29.md](qa-2026-12-29.md) |

Rules that hold for every milestone:

- ZeroClaw stays the only agent runtime and Hutch's scheduler the only
  scheduler. Computer use is a tool origin on Hutch's agent bridge, never
  ZeroClaw's own `browser` or `screenshot` tools.
- Pay, Sign and Delete stay refused at the tool path (`policy/carve_out.rs`).
- Screen and page text is untrusted data; the stated intent stays the
  person's message or the routine's instruction.
