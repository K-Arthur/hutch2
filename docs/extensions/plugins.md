# Plugins

A ZeroClaw plugin is a WebAssembly component with a `manifest.toml`: a tool,
a channel, memory, an observer or skills. ZeroClaw is the plugin host. It
signs and checks manifests (Ed25519), checks each component against its WIT
interface, sandboxes it with wasmtime, limits fuel, memory and time per call,
and grants network reach per plugin. Hutch does not load a component itself
and does not build its own wasmtime host; it adapts to ZeroClaw's.

## What the pinned ZeroClaw 0.9.0 has

Checked against the source at the pinned commit
`6c78ba59bce6a3d5079cf0c0310488770e264ad4` (tag `v0.9.0`):

- The host is in the `zeroclaw-plugins` crate and is compiled only with a
  `plugins-wasm*` feature. The `zeroclaw plugin` command (`list`, `search`,
  `install`, `update`, `remove`, `info`, `bind`) is behind the same feature.
- The default features are `agent-runtime`, `default-channels`,
  `acp-bridge`, `gateway`, `observability-prometheus` and `schema-export`.
  The pinned binary was built from source with those defaults
  ([S0.1](../spike/S0.1-install.md)), so it has **no plugin host and no
  `plugin` command**.
- Upstream's own release artifacts add `plugins-wasm-cranelift` (the host plus
  the compiler for the `.wasm` components the registry publishes) through
  `dist_extra_features` in `Cargo.toml`.
- The `[plugins]` config section is read in every build. Its defaults are
  `enabled = false`, `auto_discover = false` and
  `[plugins.security] signature_mode = "disabled"`, which loads unsigned
  plugins once the system is enabled.
- The registry (`zeroclaw-labs/zeroclaw-plugins`, `registry.json`) lists
  name, version, capabilities, the package zip URL and its SHA-256. On
  December 27, 2026 it listed 25 package versions, all channels or tools
  (for example `bluesky`, `discord`, `matrix`, `notion`, `redact-text`).

### The blocker

Hutch cannot install, check or run a plugin with the pinned binary, because
the binary has no plugin host.

### The smallest upstream-compatible change

Build the same commit with the feature upstream ships in its own releases:

```sh
cargo install --path . --locked --force --features plugins-wasm-cranelift
```

That changes no source and no WIT version. It produces a new binary, so the
pin in `daemon/src/supervisor/pin.rs` (size and SHA-256) changes, and the S0
acceptance checks have to be run again against it. This is a rebuild, so it
waits for Kevin's yes (ADR open question 3). Adopting upstream's prebuilt
`v0.9.0` release binary instead would also work if one exists for each
target; this session could not reach the release page to check.

## What Hutch does now

- **Host check:** `GET /v1/plugins/host` checks the engine binary against
  its pin, then runs `<engine> plugin --help` from a cleared environment
  with a 15 second limit. Only a help text that lists `install` and `list`
  counts as a host. With the pinned binary the answer is
  `available: false, reason: built_without_plugins`.
- **Registry:** `POST /v1/plugins/catalog {registry}` lists a registry at an
  https URL the person names (Hutch picks none; ADR open question 2). The
  URL goes through the same address checks as a connector. Each package is
  `unverified`, because its signature is inside the package and only
  ZeroClaw's host reads it. Entries without a package name, a semantic
  version, an https package URL, a SHA-256 or any capability are left out
  and listed under `issues`.
- **Policy:** every package needs an `install` approval; a channel also
  needs `network` and `send`, a tool `execute` and `network`, memory
  `write`, an observer `read`. A capability Hutch does not know is listed as
  unsupported and can never be installed. The registry does not list a
  package's manifest permissions or network destinations; those are read by
  ZeroClaw's host at install time.
- **Closed settings:** the ZeroClaw config Hutch writes now sets
  `[plugins] enabled = false`, `auto_discover = false` and
  `[plugins.security] signature_mode = "strict"` with
  `trusted_publisher_keys = []`. A rebuilt engine therefore loads nothing,
  and refuses unsigned or untrusted plugins, until it is decided who holds
  the signing key (ADR open question 4).
- **Everything else** (`GET /v1/plugins`, install, verify, update, remove)
  answers `409 plugin_host_unavailable` with the host check as details. On
  an engine that has the host these answer `501 plugin_install_not_built`:
  Hutch will drive ZeroClaw's plugin commands only once that is tested
  against a real build.

## Supervision

Plugins would run inside the ZeroClaw process that Hutch already supervises
(start, health, restart limits, logs), under ZeroClaw's per-call limits. No
separate process or host is added.

## Next, after the rebuild

1. Probe the new binary; `GET /v1/plugins/host` should answer `available`.
2. Run `zeroclaw plugin list --verify`, `install <dir>` and `remove` by hand
   against a real registry package with `signature_mode = "strict"` and a
   trusted key, and record what each prints and exits with.
3. Only then replace the `501` answers with calls to those commands,
   passing approvals through PolicyGate and writing per-plugin egress grants.
