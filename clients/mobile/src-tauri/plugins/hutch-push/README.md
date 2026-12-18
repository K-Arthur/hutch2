# hutch-push

The first-party native push bridge for the Hutch Android proof app. Android
owns FCM receipt, notification display and the lock-screen action receiver; the
Rust layer in `src/` exposes those to the app's commands.

This is not a third-party dependency: it is code in this repository, built into
the proof app through Tauri's mobile plugin mechanism.

## Layout

- `src/` — the Rust plugin: `init()` registers the Android plugin class and
  manages the handle; `configure`, `bridge_state`, `set_device_id`,
  `public_key`, `decide_signed`, `confirm_it_is_you`, `flush_decision_outbox`,
  `clear_decision_outbox`, `register_push`, `show_approval` and
  `last_action_result` call into it. `decide_signed` carries the outbox's
  stable `idempotencyKey`; `bridge_state` returns only the non-secret loopback
  URL and device id (and triggers the legacy token migration) so the S3.4 shell
  can carry over an existing S3.2 pairing. On non-Android hosts every call
  returns an error so the workspace still builds on the desktop.
- `android/` — the Gradle library module: the plugin class, the FCM service,
  the action receiver, the notification builder, the loopback decision client
  and the transport storage.
- `ios/` — empty of code; `ios/README.md` records the APNs counterpart
  contract for when a Mac is available.

## How the generated project keeps it

`build.rs` emits `cargo:android_library_path=<repo>/android` for Android
targets. `tauri-build` in the app crate turns that (through the
`tauri-plugin-hutch-push` Cargo `links` key) into `tauri.settings.gradle` and
`tauri.build.gradle.kts` inside `src-tauri/gen/android/`, so `cargo tauri android
init` regenerates the project with this module included. Nothing is hand-edited
in the generated tree.

## The action path

1. `HutchFirebaseMessagingService` receives FCM messages in any app state.
2. `ApprovalNotifications` posts the approval with Approve and Deny actions.
   Each action is an explicit broadcast `PendingIntent` to
   `ApprovalActionReceiver`; no action launches an activity, so a secure lock
   screen does not force an unlock first.
3. The receiver first commits the decision to `DecisionOutbox` (app-private
   storage, write-before-send, FIFO, stable idempotency key, answered set),
   then runs the flush on a background executor under `goAsync()`: `POST
   /v1/approvals/<id>/decision` over the adb-reverse loopback, with
   `X-Hutch-Client: android`, the channel token and the outbox's persisted
   idempotency key. Offline decisions stay queued; `DecisionOutboxJobService`
   retries when a network is available, and `flushOutbox` drains from the app.
4. The redacted outcome is kept for the proof screen; the notification is
   cancelled once the daemon answers (or the decision was already answered).

Transport configuration (base URL, device id and the channel bearer token) is
written by the proof screen's "Arm bridge" and pairing flow. The base URL,
device id and redacted last result stay in app-private SharedPreferences; the
channel token and the Ed25519 device key are handled by S3.3's
`hutch-secure-storage` plugin behind `DeviceKey`, with legacy S3.1b/S3.2
plaintext prefs migrated and removed on first use.

## Payload requirement

The daemon sends data-only FCM messages (`data` plus
`android.priority=high`). A message that also has a `notification` block is
displayed by the FCM SDK when the app is backgrounded or killed, and
`onMessageReceived` is not called, so no actions can be attached. The daemon
change landed under the widened S3.1b scope; see
`clients/mobile/S3.1b-STATE-BACK.md`.

## Verification

Host-side: `cargo check -p hutch-push`, `cargo test -p hutch-push` and
`./scripts/check.sh`. The Kotlin compiles only in the generated Android project:

```sh
cd clients/mobile/src-tauri
cargo tauri android init
cd gen/android
./gradlew :tauri-plugin-hutch-push:compileDebugKotlin
```

The live lock-screen proof needs the Samsung A36, Kevin's taps, the running
daemon with an engine, FCM credentials and the data-only payload above.

## S3.5 additions

- The notification body has a content intent that opens the shell with the
  approval id; the plugin stores it app-privately and `takePendingApproval`
  hands it to the webview once. Tapping the notification actions still goes to
  the broadcast receiver, never an activity.
- `confirmItIsYou` runs the framework BiometricPrompt (API 28+) with strong
  biometrics and the device credential, requiring `USE_BIOMETRIC` in the
  plugin manifest. It resolves `confirmed: false` with a code for cancel,
  failure, no screen lock, busy or unavailable; nothing is signed in those
  cases. It is called only from the in-app decision path, not from the cold
  lock-screen receiver.
- `decideSigned` accepts `approve_class` in addition to `approve_once` and
  `deny` and carries the explicit action-class standing rule for that option.
  The HTTP call now runs on a background executor so Android does not reject
  it with NetworkOnMainThreadException, and the full daemon response is
  returned to Rust for the receipt. The lock-screen receiver still offers only
  Approve (once) and Deny.

## S3.6 additions

- `SurfaceNotifications`, `SurfaceSnapshot`, `SurfaceText`, `SurfaceController`,
  `SurfaceRefs`, `SurfaceRoutes`, `SurfaceRefresh` and `SurfaceWidget` add the
  promoted ongoing notification and home-screen widget. The snapshot carries
  only counts, generic state words, cost numbers, times and HMAC references;
  the 256-bit key lives in `hutch-secure-storage` slot `surface_hmac_key`.
- `SurfaceWatchService` is a dataSync foreground service started from the
  FCM wake, decision receiver or app tracker while an active run exists. It
  refreshes the fast run list every second until terminal (ten minute cap,
  then marks stale) so the promoted notification and widget clear honestly.
  The manifest adds `FOREGROUND_SERVICE` and `FOREGROUND_SERVICE_DATA_SYNC`.
- `SurfaceWidgetProvider` is the exported widget receiver guarded by
  `BIND_APPWIDGET`, with `res/xml/hutch_widget_info.xml` and the content-free
  layout `res/layout/hutch_widget.xml`.
- `takePendingSurface` / `resolveSurfaceRef` hand opaque widget or
  notification refs to the Rust `take_surface_route` command; the shell
  resolves them against the run list and opens the existing S3.5 sheet or S3.4
  job chat. The shipped approval notification and lock-screen actions remain
  unchanged.
- iOS Live Activity sources are code-complete under `ios/LiveActivity/` and
  unverified until a Mac; see `ios/README.md` and `ios/LiveActivity/README.md`.
