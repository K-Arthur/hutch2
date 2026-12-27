# Phase 4 verification: plugins on ZeroClaw

Branch `agent/ext-p4-plugins`, built on `agent/ext-p3-skills` (PR #116),
which sits on #115, #114 and the agents, bots and conversations stack.
Checked on December 27, 2026, on Linux x86_64 in a cloud container.

## The capability report

The pinned ZeroClaw 0.9.0 (`6c78ba59bce6a3d5079cf0c0310488770e264ad4`) was
built with its default features, which leave out `plugins-wasm`. It has no
plugin host and no `zeroclaw plugin` command. The smallest
upstream-compatible change is to build the same commit with
`--features plugins-wasm-cranelift`, the feature upstream's own releases
carry; that is a rebuild and a new pin, so it waits for Kevin's yes. The
details and sources are in [plugins.md](plugins.md).

This was read from the source at the pinned commit (fetched with git over
https). The pinned binary itself is not on this machine, so the probe was
not run against it: see the acceptance table.

## What changed, by commit

| Commit | Change |
|---|---|
| `06d0856` | HTTPS through a proxy: the response head of the server, not the proxy's tunnel, is read |
| `ce7d5d3` | `daemon/src/plugins/` (`host`, `catalog`, `policy`), `channel/plugins.rs`, the closed `[plugins]` section in ZeroClaw's config, `Supervisor::engine` |
| docs commit | C1 `1.14.0`, `docs/extensions/plugins.md`, this report |

## Bugs this phase fixes, with the test that showed each

| Bug on the base branch | Test | Result before | Result after |
|---|---|---|---|
| Through an HTTPS proxy, every remote HTTPS call (MCP servers, OAuth discovery and tokens, now registries) read the proxy's `200 Connection established` as the answer, with no headers and no body | `mcp::http_tls::tests::split_head_skips_a_proxy_tunnel_head`; found by the live registry test, which read an empty body | failed | passes |
| ZeroClaw's plugin signature mode defaulted to `disabled`, so an engine with the host would load unsigned plugins once enabled | `plugins::policy::tests::the_zeroclaw_section_keeps_plugins_off_and_strict` | new section; the old config had none | passes |

## Regression tests (run by `scripts/check.sh`)

- Unit: `plugins::host` (4: the clap error for a missing `plugin` command,
  only help listing `install` and `list` counts, a missing binary is not
  run, a binary that does not match its pin is not run),
  `plugins::catalog` (3: bad entries left out with reasons, nothing
  installable without the host, https only), `plugins::policy` (2),
  `mcp::http_tls` (1 new).
- Integration: `plugins_routes` over the daemon API: the host check answers
  `available: false`, list, install, verify, update and remove answer `409
  plugin_host_unavailable`, the catalog needs a registry and refuses http.

## The check receipt

Run the same way as phases 2 and 3: the Tauri crates and `hutch-voice`
excluded from the cargo steps (no GTK, WebKit or ALSA here), tests with
`--no-fail-fast`.

```
commit: the docs commit's code (only this report changed after)
rust: rustc 1.96.0 (ac68faa20 2026-05-25)
== format ==        ok
== lint ==          ok (clippy -D warnings)
== typecheck ==     ok
== unit tests ==    1591 passed, 17 failed
== size limits ==   OK 2185 files checked
== dependency manifest == OK 19 third-party dependencies declared
== contract versions ==   OK contract and config versions are aligned
== performance harness == OK performance fixture harness
```

The 17 failures are the same environmental set as before: 4 need the OS
keychain and 13 in `media` need the pinned FFmpeg n9.1.
`scripts/check_contracts.py` was not run (`openapi-spec-validator` is not
installed); the two new schemas were checked against the JSON Schema 2020-12
metaschema, every `$ref` resolves, and each `{name}` path declares its
parameter.

## Acceptance tests against real services

| Acceptance test | Status | Notes |
|---|---|---|
| List ZeroClaw's real plugin registry over https | PASSED | `tests/plugins_live_registry.rs`, run with `--ignored`: 25 package versions, no issues, each `unverified`, needing `install`, not installable |
| `GET /v1/plugins/host` against the pinned 0.9.0 binary | NOT VERIFIED | The binary is not on this machine; expected `built_without_plugins`, from the source |
| Install, verify, update and remove through ZeroClaw's host | NOT VERIFIED | Not possible: the pinned binary has no host. Not built: these answer 501 even with a host until tested against one |
| Signature checks (Ed25519, strict mode, trusted keys) | NOT VERIFIED | Done by ZeroClaw's host, which the pinned binary lacks; Hutch writes `strict` with no trusted keys |
| The pinned binary accepting the new `[plugins]` config section | NOT VERIFIED | The section is in the 0.9.0 config schema for every build and has no extra validation, read from the source; not run here |
| Address pinning behind a proxy | NOT VERIFIED | Behind a proxy the proxy resolves the name itself, so Hutch's address check applies to its own lookup only (as in phase 2) |
| Desktop and TUI | NOT VERIFIED | No frontend work, by the spec |

## Not built in this phase

- Driving `zeroclaw plugin` commands, per-plugin egress grants and enabling
  approved plugins in ZeroClaw's config: they wait for an engine with the
  host to test against.
- A Hutch plugin signing key and trust list (ADR open question 4).
