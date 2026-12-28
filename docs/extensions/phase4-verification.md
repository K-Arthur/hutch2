# Phase 4 verification: plugins on ZeroClaw

Branch `agent/ext-p4-plugins`, built on `agent/ext-p3-skills` (PR #116),
which sits on #115, #114 and the agents, bots and conversations stack.
First checked on December 27, 2026, and again on December 28 after the ADR
decisions (section 8 of `EXTENSIONS_ADR.md`), on Linux x86_64 in a cloud
container.

## The capability report

The S0.1 source build of ZeroClaw 0.9.0 has no plugin host: its default
features leave out `plugins-wasm`. Upstream's official release of the same
commit carries `plugins-wasm-cranelift`. ADR decision 3 adopts it, pinned per
target; [plugins.md](plugins.md) has the details.

## What changed, by commit

| Commit | Change |
|---|---|
| `06d0856` | HTTPS through a proxy reads the server's response head, not the proxy tunnel's |
| `ce7d5d3` | `daemon/src/plugins/` (`host`, `catalog`, `policy`), `channel/plugins.rs`, the closed `[plugins]` section in ZeroClaw's config |
| `3c30ecf` | C1 `1.14.0` first draft, plugin docs, the first report |
| `6dd98c2` | The release binary pinned for five targets (`supervisor/release.rs`), `hutch-daemon install --release`, binary names carry the hash |
| `16efae7` | Install, check, list and remove through ZeroClaw's host; the plugin trust list written into ZeroClaw's strict settings |
| `0a39807` | Signed skill sources: a commit with a trusted SSH signature shows `signed` |
| docs commit | ADR decisions, `/v1/extensions/sources`, `--source` picks the pin by size, C1 `1.14.0`, `signing.md`, this report |

## Bugs this phase fixes, with the test that showed each

| Bug on the base branch | Test | Result before | Result after |
|---|---|---|---|
| Through an HTTPS proxy, every remote HTTPS call read the proxy's `200 Connection established` as the answer, with no body | `mcp::http_tls::tests::split_head_skips_a_proxy_tunnel_head`; found by the live registry test | failed | passes |
| ZeroClaw's plugin signature mode defaulted to `disabled` in the config Hutch wrote | `plugins::policy::tests::the_zeroclaw_section_keeps_plugins_off_and_strict` | the old config had no section | passes |
| The release binary and the source build would install to the same file name, since they share a commit | `supervisor::pin::tests::spike_pin_is_well_formed` | names collided | names carry the hash |

## Regression tests (run by `scripts/check.sh`)

- `plugins::host` (4), `plugins::catalog` (3), `plugins::policy` (2),
  `plugins::trust` (2: keys added once and removed; a damaged list trusts
  nobody), `plugins::ops` (3: the `list --verify` lines, the approval digest
  covers what was shown, trusted keys are written only into the closed
  section), `supervisor::release` (2: every asset well formed, a wrong
  archive hash refused), `skills::signers` (2: only public keys kept; a
  commit signed by a trusted key is `signed`, an untrusted or unsigned one is
  not, using git and ssh-keygen when present), `extension_sources` (1),
  `mcp::http_tls` (1 new).
- Integration: `plugins_routes` over the daemon API without a host: the host
  check, 409 for every host step, the source list with only `hutch` on, the
  trust list, the registry checks.

## The check receipt

Same setup as before: the Tauri crates and `hutch-voice` excluded from the
cargo steps (no GTK, WebKit or ALSA here), tests with `--no-fail-fast`.

```
commit: the docs commit's code (only this report changed after)
rust: rustc 1.96.0 (ac68faa20 2026-05-25)
== format ==        ok
== lint ==          ok (clippy -D warnings)
== typecheck ==     ok
== unit tests ==    1601 passed, 17 failed
== size limits ==   OK 2193 files checked
== dependency manifest == OK 19 third-party dependencies declared
== contract versions ==   OK contract and config versions are aligned
== performance harness == OK performance fixture harness
```

The 17 failures are the same environmental set as before: 4 need the OS
keychain and 13 in `media` need the pinned FFmpeg n9.1.
`scripts/check_contracts.py` was not run (`openapi-spec-validator` is not
installed); the new schemas pass the JSON Schema 2020-12 metaschema, every
`$ref` resolves, and every new templated path declares its parameter.
`ssh-keygen` was installed in this container (openssh-client) so the signed
commit test runs its signed path.

## Acceptance tests against real services

| Acceptance test | Status | Notes |
|---|---|---|
| Download the official x86_64 Linux release with `hutch-daemon install --release`, check the archive and the binary, install | PASSED | 12 s; installed `zeroclaw-6c78ba59bce6-6fe61f4c`, `zeroclaw 0.9.0 (6c78ba5)` |
| Start the release binary under Hutch's supervisor with the closed `[plugins]` section | PASSED | `hutch-daemon probe --no-run`: ready in 21 ms, stopped cleanly |
| `GET /v1/plugins/host` logic on the release binary, then list, install and remove through Hutch | PASSED | `tests/plugins_live_host.rs` with `--ignored`: host available; list empty; `bluesky` from the real registry refused as unsigned under strict mode; a wrong digest refused; remove of a missing plugin 404; a config without Hutch's section refused |
| A signed package installs, loads and is removed; a tampered manifest and a swapped component are refused | PASSED, by hand | With the release binary and a throwaway test key: signed `bluesky` installed and `list --verify` said `loads`; adding a host to `[egress]` after signing failed the Ed25519 check; changing the `.wasm` failed the `wasm_sha256` check |
| List ZeroClaw's real plugin registry over https | PASSED | `tests/plugins_live_registry.rs`: 25 package versions, no issues |
| Skills live test after the signing change | PASSED | `tests/skills_live_zeroclaw.rs` again; `zeroclaw-skills` is unsigned, so `unverified` |
| The other four release targets (aarch64 Linux, both macOS, Windows) | NOT VERIFIED | Archive and binary hashes were computed from the real downloads; the binaries were not run, as this machine is x86_64 Linux |
| The GitHub attestation on `SHA256SUMS` | NOT VERIFIED | `gh attestation verify` needs api.github.com, which this container cannot reach; the hashes match the file as downloaded |
| A package signed with Kevin's real key | NOT VERIFIED | The key is his to make on his machine (see `signing.md`) |
| The upgrade on Kevin's machine from his S0.1 build | NOT VERIFIED | `install --release` installs beside it under a new name; `update` with rollback is the existing path |
| Desktop and TUI | NOT VERIFIED | No frontend work, by the spec |

## Not built in this phase

- Enabling an installed plugin for the agent, channel bindings and
  per-plugin egress grants.
- `update` for plugins, which answers 501.
- The Hutch catalog itself, which waits for Kevin's keys.
