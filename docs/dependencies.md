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
- `getrandom` 0.3 is reused from the Pairing declaration above for desktop
  preview tokens; no additional dependency name or count is introduced.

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

## Vault and secure sign-in

- `argon2` 0.5.3 (MIT OR Apache-2.0) hashes accounts passwords with Argon2id and
  parses/verifies PHC strings; it replaces a hand-rolled password KDF, which the
  security requirement and `unsafe_code = "forbid"` do not allow us to invent.
  Its transitive dependencies (`password-hash` 0.5.0, `blake2` 0.10.6) are
  pulled only by `hutch-accounts`. The daemon Vault reuses `chacha20poly1305`, `hkdf`, `hmac`,
  `sha2` and `getrandom` already declared above; no new daemon dependency name
  is added.
- `sha1` 0.10.7 (MIT OR Apache-2.0) supplies HMAC-SHA1 for RFC 6238 TOTP codes
  through the already declared `hmac` crate; it replaces a hand-rolled SHA-1
  implementation for `hutch-accounts` two-step verification. `sha2`, `hmac`,
  `base64`, `getrandom`, `serde` and `serde_json` are reused.

## Voice host (Voice Phase 1)

All voice engine/audio dependencies belong to the separate `hutch-voice`
crate (`voice/`); the daemon binary keeps its existing zero-extra-dependency
set and talks to the host over private stdio JSONL. Pinned versions, upstream
repositories, licenses and notices are recorded in
`voice/THIRD_PARTY_NOTICES.md`; license texts are preserved under
`voice/licenses/`.

- `earshot` =2.0.0 (MIT OR Apache-2.0) — pure-Rust streaming VAD at 16 kHz /
  256-sample frames for speech boundaries and barge-in qualification. It
  replaces a model-based Silero ONNX VAD in the default build and needs no
  model file.
- `cpal` =0.18.2 (Apache-2.0) — cross-platform device enumeration, capture and
  playback (Linux ALSA via `libasound2-dev`, CoreAudio, WASAPI). It replaces
  hand-rolled OS audio FFI, which the workspace `unsafe_code = "forbid"` bars.
  Linux build machines need ALSA headers and `pkg-config`.
- `rubato` =5.1.1 (MIT OR Apache-2.0) — streaming resampling between device
  rates (48 kHz), the 16 kHz VAD/STT rate and TTS output (24 kHz). It replaces
  a hand-rolled resampler.
- `decibri-aec` =0.2.0 (Apache-2.0) — pure-Rust 16 kHz acoustic echo
  canceller using the exact playback PCM as the render reference. It replaces
  the native `webrtc-audio-processing` default in Phase 1 because the bundled
  C++ APM build requires `meson` and a system `libwebrtc-audio-processing`
  that are not present in CI; the `EchoCanceller` trait keeps WebRTC APM
  swappable, and half-duplex gating is the fallback when AEC is unavailable
  or disabled (`HUTCH_VOICE_AEC=off`).
- `sherpa-onnx` =2.0.4 (Apache-2.0, default `sherpa` feature) — streaming
  `OnlineRecognizer` ASR and `OfflineTts` Kokoro synthesis with the streaming
  `generate_with_config` callback for early cancellation. It replaces a
  Python/PyTorch voice stack. The Linux x64 static prebuilt archive used for
  builds is pinned to `sherpa-onnx-v2.0.4-linux-x64-static-lib.tar.bz2`
  (`sha256 26b2dcc7d07885bf3d0662c656bd6f8bdd24f83dad024fead68b1571aba052ed`);
  set `SHERPA_ONNX_ARCHIVE_DIR` to a pre-fetched copy for offline/reproducible
  CI builds and `SHERPA_ONNX_LIB_DIR` for a pre-extracted library. Linking
  needs a C++ toolchain.
- `serde` and `serde_json` are reused from the declarations above for the
  voice host protocol; the daemon parses the same JSONL with its hand-written
  JSON module. Model installs use the existing `curl`/`tar` subprocess pattern
  and verify pinned sizes and SHA-256 digests in `hutch-voice`.

Declared total is 22 third-party dependency names in the tracked workspace (5
new names for the voice host).

## Media host (Creator Studio Phase 1)

`hutch-media` (`media/`) is a first-party workspace crate and `hutch-media`
RPC binary. It reuses the already-declared `serde`, `serde_json` and `sha2`
crates and adds no third-party crate dependency. Engine binaries are pinned in
`media/upstream.lock.json`; upstream licence texts live under
`media/licenses/` and are summarized in `media/THIRD_PARTY_NOTICES.md`.

- FFmpeg `n9.1` (`74e4393595cf2b5857f0da925c4e0dd74ea306e5`) — LGPL-2.1+ core;
  GPL-2.0+ only for `--enable-gpl` builds. Invoked as a child process with argv
  arrays only (`-protocol_whitelist file`, `-progress pipe:1`). A strict pin
  checks the `n9.1` version plus FFmpeg/FFprobe SHA-256 against
  `verified_builds` in the lock file. The development host's verified build is
  an operator-supplied GPL-enabled system binary; it is neither bundled nor
  redistributed. A distributed build must ship an LGPL build. H.264/HEVC/AAC
  patent licensing remains a separate review item.
- OpenTimelineIO `v0.18.0` (`209d72343bec4487a3b518fea7d7955da5765af3`,
  Apache-2.0) — the OTIO-compatible subset and `.otio` mapping are implemented
  in Rust; no Python/C++ runtime is embedded.
- whisper.cpp `v1.9.6` (`96ec4d9823e9d0211944172da35f9f29134af990`, MIT) —
  optional external `whisper-cli` for word timestamps; not bundled, model files
  are operator-supplied.
- auto-editor `31.13.0` (`c2a1c6216f7b5863e14334d9d8e21ce7410e501a`, Unlicense)
  — silence-cut heuristic reference only; not bundled or invoked.
- libass `0.17.5` (`4a05d8127f525943ebf45fdc6497c9e665947f0d`, ISC) — ASS/SSA
  caption rendering inside the pinned FFmpeg build's `subtitles` filter.

Declared total is 22 third-party dependency names in the tracked workspace.

## Creator Studio and social publishing (Creator Studio Phase 2)

No new third-party crate dependency was added: `daemon/src/studio/` uses the
workspace JSON/SHA-256/HMAC helpers and the existing curl-backed HTTP transport.
Protocol references (YouTube Data API v3, Instagram Graph Content Publishing,
TikTok Content Posting API v2) and the inspected reference repositories
(`porjo/youtubeuploader` Apache-2.0, `mcpware/instagram-mcp` MIT,
`mikusnuz/meta-mcp` MIT) are attributed in
[`daemon/THIRD_PARTY_NOTICES.md`](../daemon/THIRD_PARTY_NOTICES.md); no upstream
source is vendored or linked.

## Direct dependency license audit (Creator Phase 4)

Verified against `cargo metadata` on 2026-12-29; all 22 declared third-party names
use permissive licenses compatible with Hutch's Apache-2.0 distribution:

| Crate | Version | SPDX license |
|---|---|---|
| `tauri`, `tauri-build` | 2.13.0 / 2.8.0 | Apache-2.0 OR MIT |
| `serde`, `serde_json` | 1.0.230 / 1.0.157 | MIT OR Apache-2.0 |
| `crossterm` | 0.29.0 | MIT |
| `ed25519-dalek` | 2.1.1 | BSD-3-Clause |
| `getrandom` | 0.3.4 | MIT OR Apache-2.0 |
| `chacha20poly1305` | 0.10.1 | Apache-2.0 OR MIT |
| `aes-gcm` | 0.10.3 | Apache-2.0 OR MIT |
| `p256` | 0.13.2 | Apache-2.0 OR MIT |
| `hkdf`, `hmac`, `sha2` | 0.12.4 / 0.12.1 / 0.10.9 | MIT OR Apache-2.0 |
| `base64` | 0.22.1 | MIT OR Apache-2.0 |
| `argon2` | 0.5.3 | MIT OR Apache-2.0 |
| `sha1` | 0.10.7 | MIT OR Apache-2.0 |
| `earshot` | 2.0.0 | MIT OR Apache-2.0 |
| `cpal` | 0.18.2 | Apache-2.0 |
| `rubato` | 5.1.1 | MIT OR Apache-2.0 |
| `decibri-aec` | 0.2.0 | Apache-2.0 |
| `sherpa-onnx` | 2.0.4 | Apache-2.0 |

Media engine binaries (FFmpeg `n9.1`, FFprobe, optional whisper.cpp) and the
OTIO/auto-editor/libass references are pinned and attributed in
`media/upstream.lock.json`, `media/THIRD_PARTY_NOTICES.md` and
`media/licenses/`. Voice crates, models and the pinned static archive are in
`voice/THIRD_PARTY_NOTICES.md` and `voice/licenses/`.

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

## Browser use (CU_M3)

No new Cargo dependency. Browser use runs two external programs that the
person installs with `hutch-daemon computer install`; Hutch ships neither.

- `agent-browser` 0.45.1 (vercel-labs/agent-browser, Apache-2.0), run as a
  child in its MCP mode. It replaces writing a Chrome DevTools client in the
  daemon. Pinned by SHA-256 per platform in `daemon/src/computer/backend.rs`.
- Chrome for Testing (Google, BSD-3-Clause and others), the browser
  agent-browser drives. Its hash is recorded at install and checked again.

## Email accounts and assistant (EMAIL_ACCOUNTS)

No new third-party dependency was added. Gmail REST, Microsoft Graph and OAuth
use the existing daemon `HttpTransport` (`curl`/std); IMAP/SMTP reuse the
existing `curl` subprocess pattern; PKCE, base64url, SHA-256 and randomness use
existing crates/std. The mail provider layer replaces no dependency and adds
none to the declared total.

## Windows Credential Manager (S5.1c)

- `keyring` 3 with only the `windows-native` feature, as a Windows-only
  dependency of the daemon and the desktop shell. It stores provider keys and
  channel tokens in Windows Credential Manager, which Linux reaches through
  `secret-tool`. It replaces calling the Win32 credential functions directly,
  which the workspace's `unsafe_code = "forbid"` bars, and replaces the
  permissioned file store as the Windows default (S2.7 follow-up 5). It pulls in
  `windows-sys` and `byteorder` on Windows only; nothing changes on Linux or
  macOS.

## Coding engines (operator-installed, not bundled)

OpenCode 2.6.7 (MIT) and Command Code 1.100.3 (proprietary, `UNLICENSED`) are
external operator-installed coding engines detected by the daemon
(`HUTCH_OPENCODE_BIN`, `HUTCH_COMMAND_CODE_BIN`). Hutch neither bundles,
vendors, copies nor redistributes either binary, and adds no ACP SDK or other
new Cargo dependency for the coding workspace; the ACP client is hand-written
JSON-RPC over stdio. Authentication credentials stay in the existing
allowlisted keychain plan-key slots (`keychain:<service>/commandcode`,
`keychain:<service>/opencode-go`) or the engine's own user login folder.

## Media/speech/search providers (MEDIA_PROVIDERS)

No new third-party dependency was added. Provider HTTP uses the existing
`HttpTransport` (std TCP for loopback HTTP, curl for HTTPS), multipart/base64
and MIME sniffing are first-party helpers, and media validation reuses the
existing image codec plus the `hutch-media` host. Declared dependency count is
unchanged.
