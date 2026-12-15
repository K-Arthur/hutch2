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
