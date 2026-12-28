# Extensions

How Hutch adds outside capabilities, decided in
[EXTENSIONS_ADR.md](../../EXTENSIONS_ADR.md) and designed in Figma sections Y
to AE (Desktop app page).

| Kind | What it is | Where | Doc | Verification |
|---|---|---|---|---|
| Connector | An MCP server: local command or remote endpoint | `daemon/src/mcp/` | [connectors.md](connectors.md) | [phase 2 report](phase2-verification.md) |
| Integration | A remote connector that signs in with OAuth | `daemon/src/mcp/oauth/`, `daemon/src/oauth/` | [connectors.md](connectors.md#sign-in-oauth) | [phase 2 report](phase2-verification.md) |
| Skill | An Agent Skills folder installed from a pinned git commit | `daemon/src/skills/` | [skills.md](skills.md) | [phase 3 report](phase3-verification.md) |
| Plugin | A WebAssembly component that ZeroClaw's plugin host runs | `daemon/src/plugins/` | [plugins.md](plugins.md) | [phase 4 report](phase4-verification.md) |

Signing keys and who holds them: [signing.md](signing.md).

Each report separates regression tests (run by `scripts/check.sh`) from
acceptance tests against real services, and marks what was not run as
NOT VERIFIED with the reason.
