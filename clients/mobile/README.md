# Hutch mobile shell, chat and approvals (S3.1 / S3.1b / S3.2 / S3.3 / S3.4 / S3.5)

The designed phone companion shell grown out of the S3.1 push proof app. S3.1
proved the daemon push path; S3.1b replaced the community plugin's action path
with a small native bridge so Approve and Deny work from a secure lock screen;
S3.2 added QR pairing and signed decisions; S3.3 moved the device key and
credential slots under platform secure storage; S3.4 replaced the proof test
screen with the mobile shell, bot list, chat, run watch and designed
unpaired/offline states. The design records are
[S3.1b-STATE-BACK.md](S3.1b-STATE-BACK.md) and
[S3.4-STATE-BACK.md](S3.4-STATE-BACK.md).

S3.4 keeps the proof plugins, pairing route, device key seam and lock-screen
receiver unchanged. The proof Rust commands stay registered (unsurfaced) so
the S3.1b/S3.2 proofs keep working; there is no in-app approval decision
surface in S3.4 (S3.5 owns that).

## What is built

- `src-tauri/` — `hutch-mobile-proof`, identifier `com.hutch.pushproof`. It
  registers the native bridge (`src-tauri/plugins/hutch-push`), keeps the FCM
  device token in Rust state only, and speaks only to the local daemon over
  `http://127.0.0.1:<port>` (the adb reverse dev transport). The loopback check,
  the bearer channel token, the pairing payload parser and the signed decision
  command are enforced in Rust; the decision body carries no unsigned phone
  header claim.
  - `c1.rs` calls the C1 v1.3 channel: bots (`GET /v1/bots`), runs
    (`GET /v1/runs`, detail), send (`POST /v1/runs`), cancel
    (`POST /v1/runs/{id}/cancel`), daemon status and unpair. No chat store is
    added on the phone; chat history is derived from the bot's runs.
  - `watch.rs` and `sse.rs` read `GET /v1/runs/{id}/events?after=<run_seq>` over
    the loopback and emit `run-watch` Tauri events. Approval records are absent
    from the stream and arrive as run state (`waiting_approval` with
    `pending_approval_id`), rendered as the needs-you state without a decision
    surface. Disconnects keep the last synced view and reconnect with the last
    applied `run_seq`.
  - `session.rs` persists only non-secret pairing metadata in the app data
    directory and migrates the S3.1b/S3.2 bridge prefs on first launch; the
    channel token stays in the secure storage `channel_token` slot shared with
    the cold receiver.
  - The shell commands never return the channel token or device key to the
    webview. Errors keep stable codes so the webview renders designed unpaired,
    offline and refusal states instead of raw errors.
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
- `web/` — the designed shell from the 03 Phone companion frames, at 390px
  width with C5 tokens and Geist/Geist Mono bundled locally:
  - First run: Welcome (`Mobile / 11`) and Pair (`Mobile / 11b` rendered with
    the shipped S3.2 payload, loopback URL, channel token and device name
    fields; no camera dependency), then the paired state (`Mobile / 14`,
    without the S3.5 practice approval gate).
  - Shell: the four-tab bar (`Phone tab bar` component) with Feed as a quiet
    empty state per the cleared ruling, Chat (`Mobile / 15`), Activity Tasks
    (`Mobile / 06`) and Computer (`Mobile / 09`).
  - Bot list (`Mobile / 16`) from `GET /v1/bots` with truthful derived states:
    Needs you, Running or Ready. Paused is not shown because C1 has no paused
    field or pause route; the desktop keeps that state in local bot metadata.
  - Run watch (`Mobile / 07`): steps from tool records, cost/time/model,
    Stop via C1 cancel, and the amber needs-you state when the run parks.
  - Computer -> Assistants (`Mobile / 16`) opens a bot's chat; Computer ->
    Settings (`Mobile / 18`) carries the paired state and Unpair this phone.
  - Offline state: the Activity spec's vocabulary ("Last synced HH:MM,
    actions wait"), an unreachable banner, disabled actions and cached views.
- `design/` — frame references (`design/frames/`), browser-rendered screenshots
  at 390x844 (`design/evidence/build/`), side-by-side comparisons
  (`design/evidence/compare/`), layout checks (`design/evidence/ui-checks.json`)
  and the capture scripts (`design/capture.py`, `design/compose.py`).
  The retired proof test screen files are removed; the proof commands remain
  registered in Rust for the S3.1b/S3.2 paths.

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
   `daemon/README.md`). The default is `HUTCH_FCM_CREDENTIAL=env:HUTCH_FCM_SERVICE_ACCOUNT`,
   so exporting the service-account JSON in `HUTCH_FCM_SERVICE_ACCOUNT` is enough.

## Runbook

1. Build the daemon, install the pinned ZeroClaw engine once, and start the
   daemon on the host with its engine running and the FCM credential reference
   set:

   ```sh
   cargo build --release -p hutch-daemon
   cargo run -p hutch-daemon --release -- install --source "$(command -v zeroclaw)"
   cargo run -p hutch-daemon --release -- serve --port 8787
   ```

   The default channel port is `8787`; the bearer token is
   `HUTCH_CHANNEL_TOKEN` or the minted 0600 file
   `<app-data>/state/channel-token` (`HUTCH_APP_DATA` overrides the default
   `~/.local/share/hutch` or `$XDG_DATA_HOME/hutch`). Set `HUTCH_FCM_CREDENTIAL`
   only if you are not using the default `env:HUTCH_FCM_SERVICE_ACCOUNT`.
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
   phone open Hutch, tap "Pair with your computer", paste the payload and
   enter the loopback URL (`http://127.0.0.1:8787`), channel token (read from
   `HUTCH_CHANNEL_TOKEN` or `<app-data>/state/channel-token`) and device name,
   then tap "Pair this phone". The shell registers the FCM token through the existing bridge and
   uses the shipped S3.2 pairing route unchanged. The daemon stores the
   phone's public key in the existing device registry and records the
   paired_at moment.
5. After pairing, open Computer -> Assistants for the daemon's real bots and
   their states; open Chat to read the bot's runs and send a message; open a
   run from Chat or Activity to watch its live events and the needs-you state
   when it parks. A desktop-started run appears in the same list.
6. The S3.1b/S3.2 lock-screen proof path is unchanged: park an approval from
   the daemon or desktop and decide from the notification. The S3.4 shell
   renders parked runs as state only; the in-app approval flow is S3.5.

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

Daemon-direct APNs sending, iOS registration and Apple credential handling are
not built. The push-only relay forwarder already contains an APNs provider
(`relay/src/provider/apns.rs`, `relay/README.md`); the direct path waits for a
Mac. The bridge shape is ready for a counterpart:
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

## S3.5 mobile approvals

S3.5 adds the in-app approval flow on top of the S3.4 shell and the shipped
S3.2/S3.3 signed decision path. The full state-back, frame map, refusal table
and friction list are in [S3.5-STATE-BACK.md](S3.5-STATE-BACK.md).

- Approval sheet (Figma 02): entry points from the job chat needs-you card,
  Activity needs-you rows, Chat waiting cards and Assistants Needs you rows.
  The sheet renders the daemon's own `options` array from
  `GET /v1/approvals/{id}` and keeps the price, policy and intent notes.
- Confirmation (Figma 03): the platform BiometricPrompt (Android 9 and newer)
  with face, fingerprint or phone PIN in the app's `decide_in_app` path, after
  the approval is re-read and before the device key signs. Cancel, failure and
  unavailability send nothing. A phone without a secure screen lock cannot
  decide in the app.
- Setup (Figma 12): Every approval (default) or Only sending and payments;
  send and pay always ask. Change later from Settings.
- Practice and receipt (Figma 14): the paired screen's practice gate mints a
  proof approval through `POST /v1/push/test` and runs the same confirmation
  and signed decision path with no real run at stake. Phone receipts show the
  decision, `Decided on this phone` from `decided_by: "phone"`, the time and
  standing-rule or practice note; refusals are shown in plain language.
- Push-to-sheet: tapping the approval notification body opens the app with the
  approval id and the shell opens the sheet. The lock-screen Approve/Deny
  broadcast actions are unchanged and do not call the confirmation gate.
- Design completion: the Figma phone page now carries the real component
  library (status bar, button, field, composer, list/settings/bot/task/step
  rows, handoff, segmented, computer panel, practice gate, system confirm,
  approval sheet, receipts and refusal frames) bound to the C5 colour, radius,
  spacing and `type/*` text systems, and the shipped frames are composed from
  instances. The website page copy, flow map, interaction-state card and
  Foundation brand row were aligned to the current build. The review record is
  in `docs/design-review-2026-12-17.md`.
- The runtime has no fixture/mock bridge: the practice gate reads a real
  daemon proof approval, the brand lockup uses the Mark + wordmark assets in
  `web/assets/brand/`, `web/tokens.css` carries the text/spacing/radius
  system, and the composer is fixed chrome while only `.screen-body` scrolls
  (`overscroll-behavior: contain`).

Checks added by S3.5:

```sh
node --test clients/mobile/tests/*.mjs
cargo test -p hutch-mobile-proof -p hutch-push -p hutch-secure-storage
python3 clients/mobile/design/capture.py
```

`capture.py` writes `design/evidence/ui-checks.json` (17 screens, zero
overflow) and `design/evidence/ui-scroll-checks.json` (composer fixed above
the tab bar, thread scrolls, page scroll hidden).

## S3.6 Live Activity, promoted notification and widget

The full state-back, field list, update mechanism, identity scheme and live
proof are in [S3.6-STATE-BACK.md](S3.6-STATE-BACK.md). No daemon change and
no new dependency were added.

- Android promoted notification (`SurfaceNotifications.kt`): one ongoing
  notification for the active run showing only `Working` or `Needs you`,
  `Cost so far $...` or `Cost unknown`, and `Updated HH:MM` or `Last synced
  HH:MM · actions wait`; it requests Android 16+ promotion and falls back to
  a normal ongoing notification. It clears at terminal state and has no
  Approve/Deny actions.
- Android home-screen widget (`SurfaceWidgetProvider.kt`, layout
  `hutch_widget.xml`): follows frame 36 with generic lines only (`HUTCH`,
  `N things need you`, `N run working/needs you`, `Tap to review · $...
  spent today` or staleness). Tapping the count resolves an HMAC approval
  reference to the S3.5 sheet; tapping the run line resolves the HMAC run
  reference to the S3.4 job chat.
- Identity (`SurfaceRefs.kt`): a 256-bit key in the S3.3 secure storage slot
  `surface_hmac_key` produces `hrun_`/`hapv_` HMAC-SHA-256 references; raw ids
  never enter a snapshot, PendingIntent extra or OS surface.
- Update sources: `surfaces.rs` polls `GET /v1/runs?limit=20` and
  `GET /v1/spend` while the app process lives; `SurfaceWatchService` keeps
  an active run tracked to terminal; cold FCM approval wakes and the
  decision receiver call `SurfaceRefresh.kt` over the stored loopback
  transport. Stale snapshots keep their last counts and show `Last synced
  HH:MM · actions wait`.
- iOS Live Activity (`plugins/hutch-push/ios/LiveActivity/`): code-complete
  Swift `ActivityAttributes`, controller, widget and Keychain-backed HMAC
  refs, content-free; unverified until a Mac builds and runs the extension.
- Evidence: `design/evidence/live/S3.6-verification.md`, device captures
  under `design/evidence/live/device-*.png`, frame exports in
  `design/frames/36-widget.png` and `04-lock-screen.png`, and comparisons
  built by `design/native_compare.py` in `design/evidence/compare/`.
- Checks: `node --test clients/mobile/tests/*.mjs` (21 tests) and
  `cargo test -p hutch-mobile-proof -p hutch-push -p hutch-secure-storage`
  (29 + 3 + 6 tests).

## ARDEN-OUTBOX durable outbox

The full state-back, design, edge analysis and test list are in
[ARDEN-OUTBOX-STATE-BACK.md](ARDEN-OUTBOX-STATE-BACK.md). Clients/mobile only;
no daemon or contract change and no new dependency.

- Rust outbox (`src-tauri/src/outbox.rs`): decisions and commands are written
  atomically to `<app data>/mobile/outbox.json` (temp + fsync + rename) before
  any send attempt. Pending items flush FIFO with one stable `Idempotency-Key`
  each; retryable failures keep the head and stop the pass; terminal refusals
  remove only that item. Decisions keep a local answered set that refuses a
  second send, and a background worker drains the queue when the daemon is back.
  `send_message` and `cancel_run` go through the same queue and return a queued
  marker when offline; the online state then survives the reconnect.
- Decisions stay signed the S3.2/S3.5 way: `DecisionClient` still signs the
  canonical message with a fresh timestamp and nonce; the outbox only supplies
  the persisted idempotency key (`idempotencyKey` on `DecideRequest`). The in-app
  sheet caches the last public approval record so an offline decision can still
  be confirmed (forced confirmation) and queued; private records are never
  cached.
- Cold lock-screen decisions use `DecisionOutbox.kt` with the same
  write-before-send, FIFO, stable-key and answered-set rules in app-private
  storage, plus `DecisionOutboxJobService` on a network-required JobScheduler
  job so they drain when connectivity returns. The Rust worker also calls the
  native `flushOutbox` while the app lives. Unpair clears both outboxes.
- Run streams persist their last `run_seq` in
  `<app data>/mobile/streams/<run_id>.json`, resume with `?after=`, save each
  accepted record, and skip any replayed `run_seq <= last`.
- Offline chat send and Stop now queue and show a saved-to-send notice instead
  of being disabled; the offline vocabulary "actions wait" is literal.
- Checks: `cargo test -p hutch-mobile-proof -p hutch-push -p
  hutch-secure-storage` (38 + 4 + 6) and `node --test
  clients/mobile/tests/*.mjs` (25), including the outbox persistence,
  restart/replay, command-order and stream-resume tests.


## S4.1 relay push (code-complete Android, live proof owed)

The push-only relay path wakes this phone when work waits while the desktop is
off the local network; the data path stays on the direct connection. The
forwarder holds no readable content and no stored subscription.

- `RelayCrypto.kt` generates a per-device P-256 key pair and a 16-byte auth
  secret. The private key is wrapped by the S3.3 Android Keystore AES-GCM key
  in a secure credential slot and never leaves the device or crosses to the
  webview. It decrypts RFC 8291 aes128gcm records and parses the content-free
  S3.6 shape (counts, times, HMAC-keyed ids).
- `RelayEnrolment.kt` registers the subscription over the paired loopback
  transport (`POST /v1/push/relay/subscriptions`) and records the verified
  answer only after a relay push decrypts on the device. The native command is
  `enrolRelay` (`hutch_push::enrol_relay`).
- `HutchFirebaseMessagingService` handles `kind: hutch_relay`: a failed or
  absent decryption posts only the fixed generic fallback (`Hutch` / `New
  notification`, no actions, no extras); success posts counts/time only, marks
  enrolment verified, and schedules the direct-connection surface refresh.
  Notification taps open the app, which fetches over the direct connection.
- No new Android dependency or permission is added. The live A36/FCM proof and
  Kotlin/Gradle compile run are owed on the build host with the A36 and FCM
  credential, as recorded in `relay/S4.1-STATE-BACK.md`.
