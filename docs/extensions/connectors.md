# Connectors and integrations (MCP servers)

A connector is an MCP server Hutch talks to: a local command (stdio) or a
remote endpoint (Streamable HTTP or SSE). An integration is a remote connector
that signs in to an account with OAuth. Both live in `daemon/src/mcp/`; the
decision record is [EXTENSIONS_ADR.md](../../EXTENSIONS_ADR.md) and the screens
are Figma sections Y to AE on the Desktop app page.

The existing lazy registry, schema cache, allowlists, credential references
and PolicyGate path are unchanged. Nothing starts at daemon boot; a server
starts on first use.

## Lifecycle

Each server has a record at `<app-data>/mcp/state/<name>.json` (no secrets)
beside its config at `<app-data>/mcp/servers/<name>.json`.

| State | Meaning |
|---|---|
| `configured` | Saved, never checked. Saving never makes a server ready. |
| `needs_consent` | Imported; must be reviewed before it may start. |
| `needs_sign_in` | A credential it names is not in the store. |
| `verifying` | A check is running (single-flight). |
| `ready` | The last check passed: a fresh `initialize` and `tools/list`. |
| `degraded` | Ready, but some tools are parked for review. |
| `failed` | The last check failed, or the config file does not load. |
| `disabled` | Switched off; it will not start. |

A tool whose name, description or input schema changed since the person last
saw it, or a tool that appeared later, is parked: it is not offered and a call
is refused until it is accepted, kept parked or switched off. A server checked
before this change (no record) keeps working as it did; its first check records
the tool list it consents to.

## Adding a server

1. `POST /v1/mcp/servers/inspect {config}` answers the preview:
   - local command: the program resolved on the `PATH` the server will get, its
     sha256, the exact arguments, the working folder, and every variable name
     with where it comes from (`passed_from_hutch`, `hutch`, `config`,
     `credential_store`);
   - remote: the origin, the address it resolves to, how it signs in and the
     header names;
   - `warnings` (for example `unpinned_package:` for `npx`/`uvx` without a
     version) and `refusals` (a credential in an argument, an env literal or
     the URL query; a missing program or working folder; an address that is
     not admitted);
   - `consent_digest`, a hash of everything above.
2. `POST /v1/mcp/servers {config, consent_digest}` saves it only if the digest
   still matches. If anything changed in between (another program on `PATH`,
   another address) the answer is `409 consent_mismatch` with the new preview.
3. `POST /v1/mcp/servers/{name}/verify` runs the real check.

`POST /v1/mcp/import {document, dry_run}` imports `mcpServers` (Claude Desktop,
Cursor and similar) or VS Code `servers`, all or nothing. Values that look like
credentials (by name, such as `GITHUB_TOKEN`, or by shape) and every header go to
the credential store; the config keeps a `keychain:hutch/mcp/<server>.<NAME>`
reference. Imported servers start `needs_consent` with an empty allowlist:
`GET …/{name}/preview`, `POST …/{name}/consent` and `PUT …/{name}/grants`
finish the review. `autoApprove`-style fields are reported and not imported.

## Remote connections

`net_guard` admits every HTTP target, including OAuth metadata and token
endpoints:

- the URL must not carry a user name or password;
- every address the host resolves to is classified, and all must pass:
  loopback always; public addresses; private networks (RFC 1918, CGNAT, IPv6
  ULA) only with `allow_private_network: true`; cloud metadata
  (169.254.169.254, fd00:ec2::254, 100.100.100.200), link-local and reserved
  ranges never; IPv4 inside IPv6 (mapped, NAT64, 6to4) is judged by the IPv4;
- a `localhost` name must resolve to loopback;
- plain `http` only to loopback, `https` everywhere else;
- the admitted address is pinned for the client's life (curl `resolve`, or a
  direct connect for loopback), so a second DNS answer cannot move the
  connection;
- redirects are not followed;
- an SSE `endpoint` event must stay on the configured origin. Before this
  change a server could name any host and receive the credentials.

HTTPS goes through curl with the whole request, headers included, written to
its stdin, so tokens are not visible in the process list. When an HTTP proxy is
configured in the environment, curl sends the request through it and the proxy
resolves the name; the address pin then does not apply.

## Local commands

A local server is untrusted local code. It starts from a cleared environment:
only the names in `stdio_env::PASSED` (path, home, locale, temp, proxy and CA
settings), its config `env` literals, `HUTCH_WORKSPACE` and its `env_refs`
resolved from the credential store. Provider keys and cloud credentials in the
daemon's own environment no longer reach it.

## Sign-in (OAuth)

For a remote server with `oauth_ref`:

1. `POST /v1/mcp/servers/{name}/oauth/start` probes the server without
   credentials for its `WWW-Authenticate` challenge, falls back to the
   path-aware `/.well-known/oauth-protected-resource` locations (RFC 9728),
   checks that the metadata names this resource, then fetches the
   authorization server's metadata (RFC 8414, then OIDC discovery). The issuer
   must match exactly, PKCE S256 must be offered and every endpoint must be
   `https` (loopback `http` only).
2. Hutch registers a client dynamically (RFC 7591) when the server offers it;
   otherwise the config's `oauth_client_id` is used, and without either the
   answer is `400 sign_in_not_configured`.
3. The answer carries the browser address and a flow id. The browser returns
   to a loopback listener on `127.0.0.1` that needs the single-use `state`; a
   reply's `iss` must match the issuer (RFC 9207), and must be present when the
   server promises it.
4. The code is exchanged with the PKCE verifier and the `resource` indicator
   (RFC 8707). The access token goes to the credential store under
   `oauth_ref`, the refresh token under `<oauth_ref>.refresh`; endpoints, the
   client id and the expiry go to `<app-data>/mcp/oauth/<name>.json`, which
   holds no tokens.
5. `GET /v1/mcp/oauth/{flow}` reads progress (`waiting`, `exchanging`,
   `signed_in`, `failed`, `cancelled`, `expired`); the wait ends after ten
   minutes.

Before a server starts, a token within a minute of expiry is refreshed (with
`resource`); a refresh refused as `invalid_grant` removes the access token so
the server shows `needs_sign_in`. `POST …/{name}/disconnect` revokes both
tokens (RFC 7009) where the server offers revocation, then removes them.

## Protocol versions

Hutch offers MCP `2025-11-25` and accepts `2025-11-25`, `2025-06-18`,
`2025-03-26` and `2024-11-05`; any other answer ends the connection. From
`2025-06-18` on, Streamable HTTP requests carry `MCP-Protocol-Version`. The
stateless `2026-07-28` revision is not implemented.

## Routes

All under `/v1/mcp`, in C1 `1.12.0`:

| Route | Purpose |
|---|---|
| `GET servers` | Every server with its state |
| `POST servers/inspect` | Preview and consent digest |
| `POST servers` | Install with the consent digest |
| `GET servers/{name}/preview` | Preview of a saved server |
| `POST servers/{name}/consent` | Consent to an imported server |
| `POST servers/{name}/verify` | The real check |
| `POST servers/{name}/enable`, `disable` | Switch on or off |
| `PUT servers/{name}/grants` | Allowlist and tool classes |
| `POST servers/{name}/tools/{tool}/review` | `accept`, `park` or `off` |
| `POST servers/{name}/cancel` | Close this server only |
| `DELETE servers/{name}` | Remove (`?forget_credentials=true`) |
| `POST servers/{name}/oauth/start` | Begin sign-in |
| `GET oauth/{flow}`, `POST oauth/{flow}/cancel` | Sign-in progress |
| `POST servers/{name}/disconnect` | Sign out |
| `POST import` | Import, dry run by default |

## Not built yet

- The curated connector catalog (`GET /v1/mcp/catalog`) in the ADR: no catalog
  contents were chosen, and Hutch ships none rather than a sample.
- The agent bridge `Mcp` origin. MCP tools still reach bots through the
  existing MCP host and its bot scope, not through the ACP bridge.
- The C3 connector events (`connector.state`, `oauth.state`, `tool.parked`,
  `tool.reviewed`). State is read from the routes for now.
- OAuth Client ID Metadata Documents and the stateless MCP revision.
