# iOS / APNs counterpart (deferred to a Mac)

No iOS code is built in this pass. When a Mac is available, the APNs bridge
sits beside Android in this same plugin crate:

- Add the `ios/` Xcode project and the iOS build wiring to the plugin's
  `build.rs` (the current build script advertises only the Android Gradle
  module), then register a Swift `HutchPushPlugin` from `init()` with
  `register_ios_plugin(init_plugin_hutch_push)` and expose the same four
  commands (`configure`, `registerPush`, `showApproval`, `lastActionResult`).
- Registration: `UIApplication.registerForRemoteNotifications()` and forward
  `didRegisterForRemoteNotificationsWithDeviceToken` to Rust; the FCM token
  path stays Android-only.
- Display and actions: `UNUserNotificationCenter` with
  `UNNotificationAction` entries for Approve and Deny. The actions go to a
  `UNUserNotificationCenterDelegate` in the app process, not to an activity
  launch, so the same "no unlock required" property holds.
- Decision: reuse the loopback HTTP contract (`POST
  /v1/approvals/<id>/decision`, `X-Hutch-Client: android` today; the daemon's
  `"ios"` arm in `daemon/src/push/service.rs` is the server attach point and
  will need its own origin mapping when iOS lands).

Server sending is not built here either: the daemon's `send_to_device` has the
`"ios"` arm waiting for an Apple key and a device registration with platform
`ios`.

## S3.6 Live Activity

`LiveActivity/` contains the code-complete S3.6 Swift model, Keychain HMAC
reference helper, controller and WidgetKit extension entry point. It is
unverified without a Mac. See `LiveActivity/README.md` for the extension
target steps, `NSSupportsLiveActivities`, content-free model fields and the
APNs push-to-update gap.


## S4.1 relay push extension (code-complete, unverified)

`RelayPushDecrypt.swift` mirrors the Android relay decryption with CryptoKit:
P-256 ECDH, HKDF-SHA256, AES-128-GCM and fixed-size padding removal. The
Keychain item for the P-256 private key and auth secret must use an access
group shared with the notification extension; the extension calls `decrypt`
on the `hutch.body` field and shows only the fixed generic alert from the APNs
envelope when decryption fails or cannot run. No Swift on this host can compile
or run it; the Mac pass adds the Keychain sharing entitlement, extension target
wiring and a live APNs proof, the same standing caveat as S3.3/S3.6.
