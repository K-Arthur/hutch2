# Phase 2 verification: connectors and integrations

Branch `agent/ext-p2-connectors`, built on `agent/ext-p0-adr` (PR #114), which
sits on the agents, bots and conversations stack (#108 to #113). Checked on
December 27, 2026, on Linux x86_64 in a cloud container.

## What changed, by commit

| Commit | Change |
|---|---|
| `431d3c9` | `net_guard` admission and address pinning; SSE endpoint must stay on its origin; MCP HTTPS through curl stdin (`http_tls`) |
| `1991aa2` | Cleared stdio environment (`stdio_env`); `inspect` preview and consent digest; credential-shape checks (`secret_shape`) |
| `adfc3eb` | Lifecycle record and states; consent-checked install; verify; tool parking and review; per-server cancel; broken config isolation; `channel/mcp_manage` routes |
| `0bd89ea` | OAuth sign-in (`mcp/oauth/`), shared `crate::oauth` (listener moved from Studio, PKCE, metadata rules) |
| `a3d964f` | Import, grants, saved-server preview, protocol version negotiation |
| docs commit | C1 `1.12.0`, `docs/extensions/`, this report |

## Bugs this phase fixes, with the test that showed each on the base branch

Each test below was run against the old code first and failed there.

| Bug on the base branch | Test | Result before | Result after |
|---|---|---|---|
| An SSE server could move the message endpoint to any host, and Hutch sent it the server's credentials | `mcp_http::sse_endpoint_on_another_origin_is_refused_and_gets_no_credentials` | failed: the call succeeded and the other origin received the token | passes |
| A local server inherited the daemon's whole environment | `mcp_stdio_env::a_local_server_starts_with_a_cleared_environment` | failed: `AWS_ACCESS_KEY_ID`, `ANTHROPIC_BASE_URL` and others reached the server | passes |
| HTTPS MCP requests put `Authorization` on curl's command line | `http_tls::tests::config_pins_the_address_and_keeps_secrets_off_the_command_line` | new transport; the old path built `-H` arguments | passes |
| Cancel on one server closed every server | `mcp_manage_routes::install_check_review_cancel_and_isolation_over_the_api` | new route test | passes |
| One unreadable config file made `GET /v1/mcp/servers` fail | same test | new route test | passes |

## Regression tests (run by `scripts/check.sh`)

New unit tests, in the daemon library:

- `mcp::net_guard` (6): address classes including metadata, NAT64, 6to4 and
  mapped IPv4; URL parsing that refuses user info, fragments and bad ports;
  https off loopback; `localhost` must be loopback; SSE same-origin rules.
- `mcp::http_tls` (2): pinned `resolve`, `=https`, no redirects, escaped
  headers in the stdin config; interim `100` heads skipped.
- `mcp::secret_shape` (2), `mcp::inspect` (5): credential shapes in arguments,
  env and URLs; exact program and hash; digest changes with any shown field;
  launcher pinning; remote refusals.
- `mcp::lifecycle` (3), `mcp::install` (3): states, parking and acceptance,
  record round trip, single-flight; digest-checked install, refusals, removal
  that forgets only the config's own references.
- `mcp::import` (3): credentials move to the store, `PATH` is not taken for a
  token, one bad entry writes nothing, imports need review.
- `mcp::version` (1), `mcp::oauth` (1), `mcp::oauth::tokens` (3),
  `oauth::metadata` (5), `oauth::pkce` (2, including the RFC 7636 vector),
  `oauth::listener` (one new test for `iss`).

New integration tests: `mcp_http` (2 new), `mcp_stdio_env` (1),
`mcp_manage_routes` (2, over the real daemon API with the Python fixture
server). Existing `mcp`, `mcp_lazy`, `mcp_idle_boot`, `mcp_permission`,
`mcp_presets` and `studio_*` tests still pass.

## The check receipt

`scripts/check.sh` was run with the four Tauri crates and `hutch-voice`
excluded from the cargo steps, because this container has no GTK, WebKit or
ALSA development libraries; those crates do not depend on anything this phase
changed. Tests ran with `--no-fail-fast` so every failure is listed.

```
commit: a3d964f
rust: rustc 1.96.0 (ac68faa20 2026-05-25)
cargo: cargo 1.96.0 (30a34c682 2026-05-25)
python: Python 3.13.18
== format ==        ok
== lint ==          ok (clippy -D warnings)
== typecheck ==     ok
== unit tests ==    1565 passed, 17 failed
== size limits ==   OK 2163 files checked
== dependency manifest == OK 19 third-party dependencies declared
== contract versions ==   OK contract and config versions are aligned
== performance harness == OK performance fixture harness
```

The 17 failures are the same set with and without this branch, and none is in
code this phase touched:

- 4 need the OS keychain (`secret-tool` is not installed here):
  `provider_keys::checking_and_removing_a_provider_key_uses_the_file_store_and_clear_errors`,
  `oauth_routes_save_the_app_start_report_and_cancel_a_sign_in`,
  `staging_routes_save_mask_and_clear_without_echoing_the_secret`,
  `token_expiry_and_reauth_states_are_detected`. The first three were rerun on
  the base commit `1b0c61c` and fail there the same way.
- 13 in `media` need the pinned FFmpeg n9.1; this container has 6.1.1.

`scripts/check_contracts.py` (the C1 OpenAPI validation) was not run: it needs
`openapi-spec-validator`, which is not installed and which the repo leaves to a
temporary venv. The twelve new C1 schemas were checked against the JSON Schema
2020-12 metaschema and every `$ref` resolves.

## Acceptance tests against real services

| Acceptance test | Status | Why |
|---|---|---|
| Install, verify and call a real third-party stdio server (for example an `npx` package) | NOT VERIFIED | Running a downloaded package needs Kevin's yes; the Python fixture server stands in |
| Connect to a real remote Streamable HTTP or SSE server over HTTPS | NOT VERIFIED | No remote MCP server or account was available to this session |
| Address pinning through curl `resolve` against real DNS | NOT VERIFIED | The config is unit-tested; this container sends HTTPS through a proxy, which resolves names itself |
| OAuth sign-in end to end (discovery, registration, browser, exchange) with a real provider | NOT VERIFIED | Needs a real authorization server and a person at a browser |
| Token refresh and `invalid_grant` handling against a real provider | NOT VERIFIED | Same; the logic is unit-tested with stored tokens |
| Revocation against a real provider | NOT VERIFIED | Same |
| Import from a real Claude Desktop or Cursor config file | NOT VERIFIED | No such file here; the test documents follow the published shapes |
| Program resolution with `PATHEXT` on Windows | NOT VERIFIED | Linux only |
| Desktop and TUI showing the new states | NOT VERIFIED | No frontend work in this phase, by the spec |

What a person needs to run them: a remote MCP server URL that uses OAuth (and
one that does not), a browser to finish sign-in, and a yes to run one
third-party stdio package with a pinned version.

## Not built in this phase

- The curated catalog route, because no catalog contents were chosen
  (ADR open question 2).
- The agent bridge `Mcp` origin and the C3 connector events.
- OAuth Client ID Metadata Documents and the stateless MCP revision.
