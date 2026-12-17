# clients

The desktop and mobile client shells. Clients speak only the versioned C1 client
API and never call a provider, a tool, or daemon internals directly.

## Desktop design system (S2.1)

`clients/desktop/` now holds the design system: generated C5 tokens, the
reusable Web Components, and the gallery. It is the frontend the S2.2 shell will
mount; S2.2 owns the Tauri window, routing, navigation and live daemon state.
S2.7 adds the first-run onboarding route, the keychain-backed provider connect,
the workspace policy, the practice approval and the honest skip state.
See [desktop/README.md](./desktop/README.md) for the gallery, token
regeneration, checks and evidence.

Not here: daemon, policy, or contract code. `contracts/` remains the frozen C5
contract; the generated values live under `clients/desktop/src/tokens/` and are
regenerated from the finished Figma file.

## Mobile push proof (S3.1)

`clients/mobile/` holds the minimum Tauri v2 Android proof app for the push
question: FCM registration through `tauri-plugin-notifications`, the
lock-screen Approve/Deny action path, phone-originated decisions to the daemon
over the adb reverse loopback transport, and a repeatable test-approval
trigger. It is a test screen, not a designed UI; the mobile shell, pairing and
approval inbox stay in S3.2, S3.4 and S3.5. See
[mobile/README.md](./mobile/README.md) for the prerequisites, runbook and the
iOS/APNs deferral.
