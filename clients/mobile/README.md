# Hutch mobile push proof (S3.1 / S3.1b / S3.2)

A minimum Tauri v2 Android test screen, not a designed client. S3.1 proved the
daemon push path; S3.1b replaces the community plugin's action path with a small
native bridge so Approve and Deny work from a secure lock screen. The design
record is [S3.1b-STATE-BACK.md](S3.1b-STATE-BACK.md).

The proof surface is deliberately small: pairing, registration state, the FCM
path, signed phone-originated decisions, a local action-notification check and
a repeatable test trigger. It has no chat, bot list or approval inbox; those
are S3.4 and S3.5 behind the design gate.

## What is built

- `src-tauri/` — `hutch-mobile-proof`, identifier `com.hutch.pushproof`. It
  registers the native bridge (`src-tauri/plugins/hutch-push`), keeps the FCM
  device token in Rust state only, and speaks only to the local daemon over
  `http://127.0.0.1:<port>` (the adb reverse dev transport). The loopback check,
  the bearer channel token, the pairing payload parser and the signed decision
  command are enforced in Rust; the decision body carries no unsigned phone
  header claim.
- `src-tauri/plugins/hutch-push/android/` — the native bridge:
  - `HutchFirebaseMessagingService` receives FCM messages in any app state and
    posts the approval notification.
  - The notification's Approve and Deny actions are explicit broadcast
    `PendingIntent`s to `ApprovalActionReceiver`. No action launches an
    activity, so a secure lock screen (password plus fingerprint) has nothing
    to unlock before the decision runs.
  - The receiver signs `POST /v1/approvals/<id>/decision` with the phone's
    Ed25519 device key on a background executor over the adb-reverse loopback.
    The signature headers bind the approval id, decision, paired device id,
    timestamp and nonce; the daemon records `decided_by: "phone"` from the
    verified signature. A header alone is refused.
  - `DeviceKey.kt` is the device-key module seam. S3.3 routes it through
    `src-tauri/plugins/hutch-secure-storage`, whose Android Keystore AES-GCM
    wrapping key protects the Ed25519 seed and credential slots at rest; the
    iOS Keychain half is code-complete in that plugin's `ios/` directory and
    waits for a Mac. The interim S3.2 prefs key is migrated under the Keystore
    key on first use and removed, keeping the existing pairing. The private
    key never leaves the platform store and no command exports it. See the
    plugin README for the Ed25519/Keystore platform note and refusals.
  - Transport and device id are written to app-private SharedPreferences by the
    pairing flow; the channel bearer token uses the secure storage plugin's
    encrypted credential slot. Cold lock-screen actions can sign without the
    app open.
- `web/` — the test screen: daemon URL and channel token fields (never logged),
  bridge arming and FCM registration, the desktop pairing payload field and
  device name, one or ten test approvals, a local action-notification check,
  the last native action result and the event log.

## Prerequisites Kevin supplies

1. Android SDK platform + build-tools, `adb`, a JDK, the Rust Android targets
   and the Tauri CLI (present on the build host as of December 16, 2026).
2. The Samsung A36 with USB debugging, connected to this host.
3. A Firebase project with an Android app registered for
   `com.hutch.pushproof`, its `google-services.json` at
   `src-tauri/gen/android/app/google-services.json` (never committed;
   `.gitignore` covers it), and the Google Services Gradle plugin wired into
   the generated project (classpath `com.google.gms:google-services` and
   `apply(plugin = "com.google.gms.google-services")`).
4. A Firebase service-account JSON key with FCM HTTP v1 send permission held
   outside the repo, supplied to the daemon as a keychain or env reference (see
   `daemon/README.md`).

## Runbook

1. Start the daemon on the host with its engine running and the FCM credential
   reference set (`hutch-daemon serve --port 8787`, `HUTCH_FCM_CREDENTIAL`).
2. `adb reverse tcp:8787 tcp:8787`. The daemon channel stays `127.0.0.1` only;
   no bind widening and no new auth exist in this slice.
3. Generate and build the Android project:
   `cd clients/mobile/src-tauri && cargo tauri android init`, add
   `google-services.json` and the Gradle plugin as above, then
   `cargo tauri android dev` (or `cargo tauri android build --apk` and
   `adb install -r`). A reinstall is required if the old S3.1 proof app is
   still installed: the notification channel's lock-screen visibility is set
   at creation.
4. On the desktop Settings > Phone tab tap "Pair a phone" and copy the
   pairing payload (code, session id and loopback URL; single use, 120
   seconds; the bearer token stays in the phone transport field). On the
   phone enter the daemon URL and channel token, tap
   "Arm bridge + register FCM", paste the payload into the Pairing field and
   tap "Pair this phone". The daemon stores the phone's public key in the
   existing device registry and records the paired_at moment.
5. Before trusting FCM: park an approval, enter its id under "Local action
   notification", tap "Show action notification", lock the phone and tap
   Approve. The daemon record must show a phone-originated decision without
   the app opening.
6. Then trigger one or ten test approvals and repeat the lock-screen check.

## Done conditions (all live, recorded in the state-back and the PR)

- Ten of ten test approvals arrive.
- At least one Approve and one Deny are decided from the lock screen without
  opening the app, with the phone's normal secure lock enabled, both landing as
  `decided_by: "phone"`.
- The notification-shade path still decides as before.
- A private run parked in the same session produces no notification.
- An expired approval's lock-screen action is refused by the daemon as expired,
  visibly in the record, not applied.
- `./scripts/check.sh` passes on the PR head, with the gate receipt in the PR.

## Payload shape

The daemon sends data-only FCM messages (`data` plus `android.priority=high`,
no `notification` block), so `HutchFirebaseMessagingService` runs in every app
state and builds the notification itself from `bot_id`, `action_class`,
`summary` and `approval_id`. This was the widened S3.1b daemon change approved
by Kevin on December 16, 2026; `daemon/src/push/tests/notice.rs` asserts the
shape. A message that also carried a `notification` block would be displayed
by the FCM SDK in the background and the handler would never run, so the shape
is load-bearing, not cosmetic.

## iOS / APNs attach point (deferred)

No APNs sending, iOS registration or Apple credential handling is built in this
pass. It waits for a Mac. The bridge shape is ready for a counterpart:
`src-tauri/plugins/hutch-push/ios/README.md` records where the Swift plugin,
notification delegate and token forwarding go, and the daemon attach point is
the `"ios"` arm in `daemon/src/push/service.rs` (`send_to_device`).

## Live retest (Dec 17, 2026 UTC, Samsung A36, secure lock enabled)

All done conditions passed live, with full evidence in
[S3.1b-STATE-BACK.md](S3.1b-STATE-BACK.md):

- Ten of ten test approvals arrived with the app process cold; all 10
  notifications carried both actions and public visibility.
- Lock-screen Approve and Deny both landed as `decided_by: "phone"` without
  unlocking; a shade Approve also landed as `decided_by: "phone"`.
- A real private run parked with the engine running and produced no
  notification.
- An expired approval's lock-screen Approve was refused by the daemon with
  HTTP 409 and an `approval.expired` record, not applied.

## Checks

```sh
cargo test -p hutch-push -p hutch-secure-storage -p hutch-mobile-proof
cargo check -p hutch-push -p hutch-secure-storage -p hutch-mobile-proof
./scripts/check.sh
```

The Kotlin compiles in the generated Android project:
`./gradlew :tauri-plugin-hutch-push:compileDebugKotlin`. The live retest ran
on the Samsung A36 on Dec 17, 2026; its receipt is in the state-back.

## S3.3 secure storage live proof (Dec 17, 2026 UTC, Samsung A36)

The `hutch-secure-storage` plugin's real-device receipt is in
[`src-tauri/plugins/hutch-secure-storage/README.md`](src-tauri/plugins/hutch-secure-storage/README.md).
Summary: the debug APK installed over kept S3.1b data, armed and paired
through S3.2's routes, stored the Ed25519 key wrapped by the Android Keystore
key with no plaintext key in app files, survived a second `adb install -r`
with the same public key, and landed cold-keyguard Approve and Deny decisions
as `decided_by: "phone"` (HTTP 200, `approved` and `denied`). `pm clear`
removed the wrapped device key and a re-pair created a fresh key; factory
reset was not performed because it would erase the phone. The iOS half is
code-complete and unverified, waiting on a Mac.

Closing secure-lock proof (Dec 17, 2026, 11:10:53–11:12:01 UTC): the A36
secure lock was engaged for the run (`CredentialType: PASSWORD`, `LockType:
PASSWORD, Fingerprint`, `deviceLocked=1`, `isKeyguardShowing=true`,
`trustState=UNTRUSTED`, `locksettings get-disabled` false) and the app process
was confirmed cold before each tap. Lock-screen Approve
(`hutch-approval-1797505853163-3`, 11:11:24Z) and Deny
(`hutch-approval-1797505906916-5`, 11:12:01Z) both landed in the daemon
transcript as `approval.decided` with `decided_by: "phone"` and HTTP 200
(`approved` and `denied`); the phone stayed locked after each tap. The run
used the documented local action-notification path over adb reverse because
the phone was offline in airplane mode. No lock settings, pairing or code were
changed. S3.3 is closed (see the S3.3 card in `BUILD-PLAN.md`).
