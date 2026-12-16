# Hutch mobile push proof (S3.1)

A minimum Tauri v2 Android test screen, not a designed client. It proves one
question before Phase 3 UI is built on top of it: can the community
`tauri-plugin-notifications` 0.5.0-rc.18 deliver an approval notification to
Kevin's real phone and fire lock-screen Approve and Deny actions?

The proof surface is deliberately small: registration state, the FCM test
notification path, phone-originated decisions and a repeatable test trigger.
It has no chat, bot list or approval inbox; those are S3.4 and S3.5 behind the
design gate.

## What is built

- `src-tauri/` — `hutch-mobile-proof`, identifier `com.hutch.pushproof`.
  Registers for FCM through `tauri-plugin-notifications` (`default-features =
  false`, feature `push-notifications`), registers the `hutch-approval` action
  type (Approve -> `approve_once`, Deny -> `deny`), creates the
  `hutch_approvals` Android channel, and speaks only to the local daemon over
  `http://127.0.0.1:<port>` (the adb reverse dev transport). The loopback
  check, the bearer channel token and the `X-Hutch-Client: android` decision
  header are enforced in Rust.
- `web/` — the test screen: daemon URL and channel token fields (memory only,
  never logged), notification setup, device registration with the daemon,
  "Trigger one test approval", "Trigger 10 test approvals", the event log and
  the last action result.
- The FCM device token stays in Rust state; it is never returned to the
  webview, logged, or persisted.

## Prerequisites Kevin supplies

Missing on the build host as of December 16, 2026 (this is the live-proof
blocker, not a code gap):

1. Android SDK platform + build-tools, `adb` (platform-tools), a JDK, the Rust
   Android targets (`aarch64-linux-android` and the other targets `tauri
   android init` asks for), and the Tauri CLI.
2. An Android phone with USB debugging enabled, connected to this host.
3. A Firebase project with an Android app registered for the identifier
   `com.hutch.pushproof`, its `google-services.json` placed at
   `src-tauri/gen/android/app/google-services.json` after `cargo tauri android
   init` generates the Android project (never committed; `.gitignore` covers
   it), and the Google Services Gradle plugin wired into the generated project
   as the plugin README describes (classpath `com.google.gms:google-services`
   and `apply(plugin = "com.google.gms.google-services")`).
4. A Firebase service-account JSON key with FCM HTTP v1 send permission on the
   host, held outside the repo/app data and supplied to the daemon as a
   keychain or env reference (see `daemon/README.md`), for example:
   `secret-tool store --label "Hutch FCM service account" service hutch
   provider fcm < /path/to/service-account.json` with
   `HUTCH_FCM_CREDENTIAL=keychain:hutch/fcm`, or
   `HUTCH_FCM_SERVICE_ACCOUNT` holding the JSON in the daemon's environment.
   Never put the key in this repo, app data or logs.

## Runbook (after the prerequisites are in place)

1. Start the daemon on the host with `hutch-daemon serve --port 8787` and the
   FCM credential reference set (`HUTCH_FCM_CREDENTIAL`, default
   `env:HUTCH_FCM_SERVICE_ACCOUNT`).
2. Reverse the loopback port for the device: `adb reverse tcp:8787 tcp:8787`.
   The daemon channel stays `127.0.0.1` only; no bind widening and no new auth
   exist in this slice.
3. Generate and build the Android project:
   `cd clients/mobile/src-tauri && cargo tauri android init`, add
   `google-services.json` and the Gradle plugin as above, then
   `cargo tauri android dev` (or `cargo tauri android build --apk`; device
   install with `adb install -r`).
4. On the test screen enter the daemon URL (`http://127.0.0.1:8787`) and the
   channel token, click "Set up channel and actions + register FCM", then
   "Register device with daemon". Keep the app process alive for the lock-screen
   check: the channel token is held in memory only (pairing is S3.2).
5. Step 1 of the build order, before trusting the send path: tap "Trigger one
   test approval", lock the phone, and confirm the Approve and Deny buttons
   fire from the lock screen without opening the app. If they do not, stop and
   report the failure; S3.1b (a small native push bridge) becomes the slice.

## Known plugin risk to settle on the device

The plugin's Android `TauriFirebaseMessagingService.onMessageReceived` auto-
builds a plain notification from a remote payload with no action buttons, and
its local notification builder only adds actions when `actionTypeId` is set on
a local `show` call. The proof app re-posts a local action notification when it
receives the `push-message` event, but that depends on the process/listener
being alive; background or killed-state lock-screen actions are the first
thing to prove on the real phone. The plugin launch also trusts the FCM
notification payload's display rather than a native action PendingIntent path.

## iOS / APNs attach point (deferred)

No APNs sending, iOS registration or Apple credential handling is built in
this pass. It waits for a Mac. The daemon attach point is the `"ios"` arm in
`daemon/src/push/service.rs` (`send_to_device`): it builds the same
`ApprovalNotice` as an APNs payload, authenticates with the Apple key, and
`DeviceRegistry` accepts platform `ios` then. The proof app's registration flow
uses the same plugin API for APNs on iOS.

## Checks

```sh
cargo test -p hutch-mobile-proof
cargo check -p hutch-mobile-proof
```

The live device proof (steps 4 and 5) is blocked on the prerequisites above.
