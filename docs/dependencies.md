# Dependencies

Every third-party dependency must be named here with what it replaces before a
pull request can land. `scripts/check_deps.py` fails when a Cargo dependency is
missing from this file. It scans the tracked workspace and ignores `.git/`,
`target/`, `node_modules/`, `vendor/` and `.worktrees/`.

## Workspace

None. The S1.1 scaffold has no third-party dependencies.

## Desktop shell (S2.2)

- `tauri`, `tauri-build` — the desktop window and webview shell. They replace
  the scratch S0.6 Tauri probe, which was never committed.
- `serde`, `serde_json` — typed IPC payloads and fixture/status parsing at the
  shell boundary. The daemon keeps its own hand-written JSON; this declaration
  covers the desktop shell only.

## Terminal client (T1)

- `crossterm` — terminal raw mode, alternate screen, key/resize and
  bracketed-paste events for the TUI. It replaces hand-rolled terminal control
  that would need OS FFI, which the workspace's `unsafe_code = "forbid"` bars;
  the TUI uses its own cell-buffer renderer, not a widget framework. Declared
  total is 5. `serde` and `serde_json` are reused from the declaration above
  for C1 JSON, with no additional dependency count.

## Mobile push proof (S3.1 / S3.1b)

- `tauri`, `tauri-build`, `serde` and `serde_json` are reused from the desktop
  declaration with no additional count.
- `tauri-plugin-notifications` 0.5.0-rc.18 was removed by S3.1b: its Android
  FCM service cannot coexist deterministically with the bridge's service (two
  handlers for the same messaging intent), and its action intents launch the
  app activity, which a secure lock screen turns into an unlock. The native
  bridge (`clients/mobile/src-tauri/plugins/hutch-push`) is first-party code in
  this repository, not a dependency. Declared total is 5.

## Pairing and signed approvals (S3.2)

- `ed25519-dalek` 2.1.1 verifies phone-signed approval decisions in the daemon;
  it replaces a hand-rolled signature scheme, which the workspace's
  `unsafe_code = "forbid"` and the signing scheme require us not to invent.
- `getrandom` 0.3 supplies the OS random source for daemon pairing session ids,
  pairing codes and decision nonces. It was already in `Cargo.lock` through
  the Tauri stack and is declared directly here for the daemon. On the phone
  the platform Ed25519 provider generates and signs with the interim key.
  Declared total is 7.

## Push-only relay forwarder (S4.1)

- `chacha20poly1305` 0.10 implements XChaCha20-Poly1305 for the stateless
  endpoint seal; it replaces a hand-rolled AEAD, which `unsafe_code = "forbid"`
  and the seal requirement do not allow us to invent.
- `aes-gcm` 0.10 implements the RFC 8291 aes128gcm payload record on the
  daemon and device; it replaces a hand-rolled AES-GCM implementation.
- `p256` 0.13 supplies P-256 ECDH for RFC 8291 and ES256 signing for the APNs
  provider token; it replaces a hand-rolled curve and ECDSA implementation.
- `hkdf` 0.12 derives the RFC 8291 keys and nonce from the shared secret and
  auth secret.
- `hmac` 0.12 and `sha2` 0.10 produce the HMAC-SHA-256 keyed ids, collapse
  topics and HKDF hash; they replace hand-rolled MAC and SHA-256 code.
- `base64` 0.22 encodes base64url endpoint tokens and push fields without
  hand-rolled codec edge cases.
- `serde`, `serde_json` and `getrandom` are reused from the declarations above
  for relay config, strict payload shapes and endpoint nonces, with no
  additional dependency count. The relay HTTP server and client use std and
  the existing curl/openssl subprocess pattern, adding no HTTP library.
  Declared total is 14 in the tracked workspace.

## Accounts, entitlement and encrypted sync (S4.2)

No new third-party dependency name was added. `hutch-accounts` reuses the
already declared `serde`, `serde_json`, `hmac`, `sha2`, `base64` and
`getrandom` for its store, webhook signature verification and opaque sync
storage; the daemon reuses the already declared `chacha20poly1305` for the
end-to-end sync bundle. `hutch-accounts` is first-party workspace code and
replaces no dependency.

## Sharing one daemon (`hutch-attach`)

No new third-party dependency name was added. `hutch-attach` reuses the
`serde_json` declared for the desktop shell and the terminal client, to read the
daemon's own record (`state/daemon.json`); everything else (the lease files, the
process spawn, the wait for the record) is the standard library. It is first-party
workspace code, used by the terminal client and the desktop shell, and the daemon
depends on it only in its tests. The desktop shell declares it as a path
dependency too, replacing its own copy of the spawn, handshake and token code
(`daemon_service/stderr.rs` and the random-token code are gone). Declared total is
unchanged.
