# Extensions — Architecture Decision Record (connectors, integrations, plugins, skills)

- **Status:** Proposed, 2026-12-27. Extends [AUTONOMOUS_CREATOR_ADR.md](AUTONOMOUS_CREATOR_ADR.md) sections 3 and 4.
- **Baseline read:** `main` at `87d4d14` plus the agents, bots and conversations stack (PRs #108 to #113, top `agent/abc-p5-desktop` at `1b0c61c`).
- **Engine pin:** ZeroClaw 0.9.0, commit `6c78ba59bce6a3d5079cf0c0310488770e264ad4`, 49,444,960 bytes, built from source with default features (`daemon/src/supervisor/pin.rs`, `docs/spike/S0.1-install.md`).
- **Design:** Hutch Design Foundation Figma file, page 02 Desktop app, sections Y to AE. AE03 maps each screen to the routes below.

## 1. Context

Hutch has a lazy MCP client (`daemon/src/mcp/`, stdio, Streamable HTTP and SSE, per-server allowlists, tool tiers, `PolicyGate` per call, credential references and log redaction) and a layered skill loader (`daemon/src/skills/`, workspace, user, app-data and built-in layers, progressive disclosure, digest first-use gate). It has no plugin system.

Defects and gaps found while reading the tree, each with its file:

| Gap | Evidence |
| --- | --- |
| Agents cannot reach configured MCP servers; only the CLI and `POST /v1/mcp/servers/{name}/call` can | `daemon/src/channel/agent_bridge.rs` origins are Media, Studio and Skills |
| A skill's `skill.json` chooses its own script policy class, so code execution can be declared a read | `daemon/src/skills/runner.rs` |
| Skill scripts have no timeout, no output cap and inherit the daemon environment | `daemon/src/skills/runner.rs` |
| An SSE `endpoint` event may point at any origin, and the next POST carries the configured auth headers there | `daemon/src/mcp/sse.rs` `resolve_endpoint` |
| Remote URLs need only `allow_remote`; no HTTPS rule, no private or metadata address check, no DNS pinning | `daemon/src/mcp/config_fields.rs` |
| stdio servers inherit the whole daemon environment; `sha256` in config is never checked | `daemon/src/mcp/protocol.rs` |
| Readiness is "initialize returned"; there is no state, and a changed tool schema is never noticed while the config file is unchanged | `daemon/src/mcp/registry.rs` |
| `oauth_ref` is a static bearer token; no OAuth | `daemon/src/mcp/config_fields.rs` |
| One bad config file fails `load_servers` for every server | `daemon/src/mcp/config.rs` |
| `POST /v1/mcp/servers/{name}/cancel` closes every server | `daemon/src/channel/mcp.rs` |
| `required_mcps` is parsed and shown, never checked | `daemon/src/skills/catalog.rs` |
| Same-id skills in two layers shadow silently; files are re-read at use without checking the approved hash | `daemon/src/skills/discovery.rs`, `loader.rs` |
| The pinned engine has no plugin host: `plugins-wasm` is not a default ZeroClaw feature, so `zeroclaw plugin` and Wasmtime are absent | ZeroClaw `Cargo.toml` and `src/main.rs` at the pin |

## 2. Decision

1. **One extension model, four kinds.** A *connector* is an MCP server. An *integration* is a connector created from a curated profile: signed metadata plus a pinned launch command or endpoint, never code. A *skill* is an Agent Skills folder. A *plugin* is a ZeroClaw WASM component. Each kind keeps its own module; they share only the catalog record shape, the trust marks and the audit records.
2. **Connectors stay in `daemon/src/mcp/` and reach agents through the existing agent bridge** with a new `Mcp` origin, so `PolicyGate` sees the full arguments of every call. ZeroClaw's own MCP client is used only for the bridge. User MCP servers are never written into ZeroClaw's config.
3. **New MCP modules**, each under the 400-line limit and each with one job:

   | Module | Job |
   | --- | --- |
   | `net_guard.rs` | HTTPS off loopback; resolve once; refuse private, loopback (for remote), link-local, CGNAT, multicast, unspecified and metadata addresses unless the server allows private addresses; connect to the checked address; no redirects; no credentials in URLs |
   | `inspect.rs` | The pre-consent report: resolved executable and its SHA-256, exact argv, working folder, environment names, pinned-package checks, secret-in-argument checks, name collisions, and the address checks for remote endpoints. Its digest is the consent digest |
   | `import.rs` | `mcp.json` import (Claude Desktop, Cursor, VS Code shapes), all or nothing |
   | `install.rs` | Atomic config writes (temp file, rename), removal of config, state and tokens |
   | `lifecycle.rs` | Readiness states `configured`, `needs_consent`, `needs_sign_in`, `verifying`, `ready`, `degraded`, `failed`, `disabled`; verification is a real initialize plus `tools/list`; per-tool schema digests park changed tools |
   | `access.rs` | Grants per agent and per server, read by the bridge |
   | `oauth/` | Protected-resource and authorization-server discovery, PKCE S256, `state`, RFC 8707 `resource`, RFC 9207 `iss`, loopback redirect, token refresh and RFC 7009 revocation |

4. **OAuth helpers are shared, not copied.** PKCE, `state` and URL encoding move to `daemon/src/oauth/` for MCP to use first. `daemon/src/subscription/` and `daemon/src/studio/oauth/` switch to it in a later change with their tests unchanged; until then they keep working as they are.
5. **Protocol versions.** The client offers `2025-11-25` and accepts `2025-11-25`, `2025-06-18`, `2025-03-26` and `2024-11-05`, failing closed on anything else, and sends `MCP-Protocol-Version` after initialize on HTTP. The stateless `2026-07-28` revision (`server/discover`) is not implemented in this phase; it needs a real server to test against.
6. **Skills stay in `daemon/src/skills/`.** New modules: `source.rs` (fetch files from a pinned commit), `package.rs` (validation without execution), `install.rs` (stage, journal, rename), `lockfile.rs` (`<app-data>/skills/managed.json`), `update.rs` (digest and file diff), `audit.rs` (a reason for every rejection, and flags for text that tries to change rules), `lifecycle.rs` (enable, disable, remove, roll back, recover). Managed installs live only in app data; workspace and user folders are never written or deleted. Every script runs as `Execute` at least, with an allowed interpreter, a timeout, an output cap and a cleared environment.
7. **Plugins reuse ZeroClaw's host; Hutch writes no Wasmtime code.** A narrow `daemon/src/plugins/` adapter reports whether the running engine has a plugin host, reads the plugin catalog at a pinned commit, verifies package hashes, manifests and Ed25519 signatures before ZeroClaw sees them, and keeps a lockfile. Install, enable and run answer `plugin_host_unavailable` until the pin moves to a build with `plugins-wasm-cranelift`. Moving the pin is a separate decision for Kevin.
8. **Hutch is the curator.** Profiles Hutch ships are signed with a Hutch Ed25519 key using the approved `ed25519-dalek`. Upstream registries, ClawHub and the MCP Registry are inputs to curation, never trust on their own.

## 3. Rejected alternatives

- **Pass user MCP servers to ZeroClaw's MCP client.** Policy would see only ZeroClaw's permission prompt, not Hutch's tool class and arguments, and credentials would move into ZeroClaw's config.
- **A Hutch Wasmtime host.** Duplicates ZeroClaw's fuel, memory, time and egress limits and adds Wasmtime to the daemon's dependency list.
- **OpenClaw or ClawHub plugins.** In-process Node code with no sandbox.
- **ZeroClaw's skill registry sync.** It runs `git clone` and offers `skills test`, which executes package scripts; that breaks "no execution on ingest".
- **A third OAuth copy inside `mcp/`.** Three flows would drift.
- **Archives for skills now.** No zip or tar reader is approved; skills are fetched as plain files from a pinned commit. ClawHub zips wait for a named dependency decision.

## 4. Pinned ZeroClaw compatibility

Connectors and skills need nothing new from ZeroClaw. The bridge already offers Hutch tools to ZeroClaw sessions. Rendered config must keep ZeroClaw from loading skills of its own; which keys achieve that at the pin is checked in the skills phase.

Plugins need a new pin: rebuild `6c78ba59` with `--features plugins-wasm-cranelift`, or adopt the official v0.9.0 `dist` binary (77,969,256 bytes for x86_64 Linux GNU, SHA256SUMS and SLSA L2 provenance), then update `pin.rs` and repeat the S0.2 ritual. The WIT contract stays `zeroclaw:plugin@0.1.0`, which is not frozen, so every plugin is checked with `plugin list --verify` after any pin change.

## 5. Security boundaries

- Fail closed on any config, signature, auth or permission error. A failed server or skill is marked failed with its reason; it is never silently skipped, and one bad config file no longer hides the others.
- Credentials live only in the keychain or the file store through the credential layer. They are never in URLs, logs, errors, transcripts, config files or the UI.
- No token passthrough: each OAuth token is bound to one server's canonical `resource` and issuer and is sent only there. An SSE `endpoint` on another origin is refused.
- Remote connections need HTTPS except on loopback, connect to the address that was checked, and follow no redirects.
- stdio servers and skill scripts are untrusted local code: they start with a cleared environment plus declared variables, and the exact command is shown before consent.
- Nothing an extension says about itself grants authority. Skill frontmatter, script classes, plugin capabilities and MCP tool annotations can only narrow policy. Approval actions are never model-callable.
- Plugins run, once a host exists, under `signature_mode = "strict"` with only trusted publisher keys, egress off until the user grants hosts, and ZeroClaw's limits lowered, never raised.

## 6. Contract and doc impacts

C1 gains these extension routes (the Figma AE03 board lists which screen uses each):

| Area | Routes |
| --- | --- |
| Connectors | `POST /v1/mcp/servers/inspect`, `POST /v1/mcp/servers`, `POST /v1/mcp/import`, `POST /v1/mcp/servers/{name}/verify`, `POST /v1/mcp/servers/{name}/oauth/start`, `GET /v1/mcp/oauth/{flow}`, `POST /v1/mcp/oauth/{flow}/cancel`, `POST /v1/mcp/servers/{name}/disconnect`, `DELETE /v1/mcp/servers/{name}`, `GET` and `PUT /v1/mcp/servers/{name}/grants`, `POST /v1/mcp/servers/{name}/tools/{tool}/review`; `POST …/cancel` closes only that server |
| Skills | `GET /v1/skills/catalog`, `POST /v1/skills/install/stage`, `POST /v1/skills/install/{stage}/commit`, `DELETE /v1/skills/install/{stage}`, `GET` and `POST /v1/skills/{id}/update`, `POST /v1/skills/{id}/rollback`, `DELETE /v1/skills/{id}`, `GET /v1/skills/recovery`, `POST /v1/skills/recovery/{op}` |
| Plugins | `GET /v1/plugins/host`, `GET /v1/plugins`, `GET /v1/plugins/catalog`, `POST /v1/plugins/verify`; install, enable and update answer `409 plugin_host_unavailable` while the host is absent |

Every existing route keeps its shape; new status fields are additive. Docs gain `docs/extensions/` pages for the connector lifecycle, OAuth, security boundaries, config schema, skills lifecycle and plugins, plus one verification report per phase that keeps regression tests apart from live acceptance tests.

## 7. Phased plan

| Phase | Builds | Gate |
| --- | --- | --- |
| 2, connectors and integrations | Decisions 2 to 5, the bridge `Mcp` origin, the SSE origin fix, cleared environments, per-server cancel, per-file config failure | Regression suite green; live acceptance list in its report, each item run or marked NOT VERIFIED |
| 3, skills | Decision 6, the script class floor, the hash check at use, shadowing and dependency reports | A real install, update, roll back and interrupted-install recovery from a pinned commit of `zeroclaw-skills` |
| 4, plugins | Decision 7: capability report of the pinned binary, the adapter, verification, honest unavailable routes | A signed package verifies and an unsigned or tampered one is refused; runtime acceptance waits for a new pin |
| 5, clients | Desktop and TUI screens from Figma sections Y to AE | Kevin's design approval |

## 8. Open questions

1. Should Extensions be a top-level navigation item (as designed) or live under Settings?
2. Which upstream catalogs are on by default: only Hutch's, or also `zeroclaw-skills` and ClawHub marked "not verified"?
3. Plugins: rebuild the pinned 0.9.0 with `plugins-wasm-cranelift`, adopt the official `dist` binary, or wait for a later pin?
4. Who holds the Hutch catalog signing key, and where is it kept?
