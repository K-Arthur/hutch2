# clients

The desktop, terminal and mobile client shells. Clients speak the versioned C1
client API plus named extension routes (`/v1/setup/*`, `/v1/spend`,
`/v1/policy/caps`, `/v1/providers/keys`, `/v1/private/model`, `/v1/coding/*`,
`/v1/pairing/*`, `/v1/push/*`, `/v1/account/*`, `/v1/skills*`, `/v1/brief`,
`/v1/digest`, `/v1/proposals`, `/v1/housekeeping/routes`) and never call a
provider, a tool, or daemon internals directly. Run instructions, prerequisites
and configuration are in each client README; the root
[README](../README.md) carries the shared build, run and credential setup.

## Desktop client

`clients/desktop/` holds the C5 design system (generated tokens, reusable Web
Components and the gallery) and the Tauri desktop shell: window, hash routing,
navigation, onboarding, live daemon connection states, chat/runs/approvals,
Settings (including provider keys and plan sign-in) and the Relay and sharing
surface. See [desktop/README.md](./desktop/README.md) for build/run commands,
configuration, the gallery, token regeneration, checks and evidence.

Not here: daemon, policy, or contract code. `contracts/` remains the frozen C5
contract; the generated values live under `clients/desktop/web/src/tokens/` and
are regenerated from the finished Figma file.

## Terminal client

`clients/tui/` is the crossterm terminal client over the same daemon loopback
channel: start/first-run, chat, approvals, activity/rules, spend, run detail,
coding diff, settings and providers. See [tui/README.md](./tui/README.md) for
build/run commands and the current screen/stub list.

## Mobile client

`clients/mobile/` is the Tauri v2 Android companion. S3.1b replaced the removed
community notifications plugin with a first-party native bridge for lock-screen
Approve/Deny; S3.2 added QR pairing and Ed25519-signed decisions; S3.3 moved
the device key and credential slots to platform secure storage; S3.4 built the
mobile shell (bot list, chat, run watch, offline state); S3.5 added the in-app
approval sheet and receipts; S3.6 added the promoted notification, home-screen
widget and Live Activity code; S4.1 added relay push enrolment/decryption
(code-complete Android, live proof owed). The old S3.1 proof commands stay
registered in Rust for the proof paths. See
[mobile/README.md](./mobile/README.md) for prerequisites, the runbook and the
iOS/APNs deferral.
