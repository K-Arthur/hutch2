# Dependencies

Every third-party dependency must be named here with what it replaces before a
pull request can land. `scripts/check_deps.py` fails when a Cargo dependency is
missing from this file.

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

## Mobile push proof (S3.1)

- `tauri-plugin-notifications` 0.5.0-rc.18 (`default-features = false`,
  feature `push-notifications`) — FCM registration, device-token events and
  local notification action APIs for the Android proof app. It replaces a
  hand-written native push bridge, which is the S3.1b fallback if this plugin
  cannot meet the on-device action proof. Its transitive tree is its own
  (notify-rust and zbus/tokio/uuid on Linux, firebase-messaging on Android,
  plus serde/time/url); `tauri`, `tauri-build`, `serde` and `serde_json` are
  reused from the desktop declaration with no additional count. Declared
  total is 6.
