# Plugins

A ZeroClaw plugin is a WebAssembly component with a `manifest.toml`: a tool,
a channel, memory, an observer or skills. ZeroClaw is the plugin host. It
checks the package digest, the manifest's Ed25519 signature, the signed
`wasm_sha256`, and the component against its WIT interface, sandboxes it with
wasmtime, limits fuel, memory and time per call, and grants network reach per
plugin. Hutch does not load a component itself and does not build its own
wasmtime host; it drives ZeroClaw's.

## The engine

Checked against the source at commit
`6c78ba59bce6a3d5079cf0c0310488770e264ad4` (tag `v0.9.0`) and against the
official release:

- The host and the `zeroclaw plugin` command are compiled only with a
  `plugins-wasm*` feature, which the default features leave out. The S0.1
  source build ([S0.1](../spike/S0.1-install.md)) used the defaults, so it has
  **no plugin host**.
- Upstream's release of the same commit adds `plugins-wasm-cranelift`, runs
  a plugin from every archive that carries the host before it publishes, and
  attests `SHA256SUMS`. Its x86_64 Linux binary answers `plugin --help` with
  `list`, `search`, `install`, `update`, `remove`, `info`, `bind` and
  `migrate`.
- ADR decision 3 adopts that release. `daemon/src/supervisor/release.rs`
  pins the archive and binary SHA-256 for x86_64 and aarch64 Linux (GNU),
  both macOS targets and x86_64 Windows. `hutch-daemon install --release`
  downloads the archive for the host target over https, checks it against
  the compiled-in hash before opening it, takes out only the engine binary,
  and installs it with the usual binary check.

## What Hutch does

- **Host check:** `GET /v1/plugins/host` checks the engine binary against
  its pin, then runs `<engine> plugin --help` from a cleared environment with
  a 15 second limit. Only help that lists `install` and `list` counts.
- **Closed settings:** the ZeroClaw config Hutch writes sets
  `[plugins] enabled = false`, `auto_discover = false` and
  `[plugins.security] signature_mode = "strict"` with the trusted keys from
  `<app-data>/plugins/trust.json`. With no trusted key ZeroClaw refuses every
  plugin. ZeroClaw's own default would be `disabled`.
- **Trust:** `/v1/plugins/trust` keeps Ed25519 public keys only. A trust
  file that does not parse trusts nobody. Changing the list rewrites the
  section in ZeroClaw's config at once. Who holds the private key, and how
  to sign, is in [signing.md](signing.md).
- **Registry:** `POST /v1/plugins/catalog {registry}` lists a registry at an
  https URL the person names; `GET /v1/extensions/sources` offers ZeroClaw's
  registry, off by default. Each package shows what it needs: `install`
  always; a channel also `network` and `send`, a tool `execute` and
  `network`, memory `write`, an observer `read`. A capability Hutch does not
  know is unsupported and never installable.
- **Install, check, list, remove:** install takes a registry entry only if
  it still matches the `digest` the catalog showed, then runs
  `zeroclaw plugin install <name>@<version> --registry <url>`, only against
  a config that holds the closed section with the current keys. ZeroClaw's
  refusal comes back as `422 plugin_refused` with its reason. Installed
  plugins stay off for the agent.

## Not built yet

- Enabling an installed plugin for the agent (`[plugins] enabled`, channel
  bindings and per-plugin egress grants).
- `update`, which in ZeroClaw asks for each new authority to be accepted.
- Installing from a local directory; the Hutch catalog is a registry.

## Supervision

Plugins run inside the ZeroClaw process Hutch already supervises (start,
health, restart limits, logs), under ZeroClaw's per-call limits. Plugin
commands run as separate short-lived processes of the same pinned binary.
