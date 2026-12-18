# iOS Live Activity (Swift, code-complete, unverified)

These files are the S3.6 Live Activity extension source. They are written
against ActivityKit, WidgetKit and CryptoKit for iOS 16.1 and newer. No Mac,
Xcode or iOS device was available in this build session, so they are
code-complete and unverified until a Mac compiles and runs them.

## Files

- `RunActivityAttributes.swift` is the content-free `ActivityAttributes`
  model. Static attributes hold only the HMAC-keyed `runRef` and `startedAt`.
  `ContentState` holds the generic status (`working` or `needs_you`), cost
  known flag and USD amount, optional HMAC `approvalRef`, and update/sync
  times plus stale flag. No prompt, reply, bot name, approval summary, command
  or target exists in the model.
- `SurfaceRefs.swift` implements HMAC-SHA-256 references over
  `hutch-surface-v1:<kind>:<rawId>` with a 256-bit key stored as a Keychain
  generic-password item (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`,
  synchronizable off). The key is created on first use and deleted on unpair.
- `RunLiveActivityController.swift` starts, updates and ends one activity in
  the app process. It validates status words and reference shapes, sets a
  stale date and shows honest stale copy instead of inventing counts.
- `RunLiveActivityWidget.swift` is the Widget Extension entry point
  (`@main`) using `ActivityConfiguration` for the lock screen and Dynamic
  Island. It renders only generic state words, cost so far or `Cost unknown`,
  and update or stale times. Tapping opens the app, which reads the active
  activity's HMAC reference in process and resolves it through the shipped
  S3.4 job chat.

## What a Mac must add

1. Create a Widget Extension target in the generated iOS project for
   `RunLiveActivityWidget.swift`, include `RunActivityAttributes.swift` in
   both the app and extension targets, and add `NSSupportsLiveActivities =
   YES` to the app Info.plist. Live Activities require iOS 16.1 or newer.
2. Wire `RunLiveActivityController` into the Tauri plugin lifecycle for the
   app target. The extension does not need an App Group because the live
   activity carries its HMAC `runRef` in its own content state; the app reads
   its active `Activity<RunActivityAttributes>` in process.
3. Build on a Mac, install on an iPhone 14 Pro or newer for Dynamic Island
   verification (or any iOS 16.1+ device for lock screen), and record the
   unverified file review becoming a real build receipt.

## Remote updates

ActivityKit remote updates need `pushType: .token`, a per-activity APNs push
token, and a daemon APNs sender using topic `<bundle>.push-type.liveactivity`.
The daemon currently has no APNs sender (its `ios` arm in
`daemon/src/push/service.rs` is an attach point), so this S3.6 shape updates
from the app process only. Content-free push-to-update stays a Mac plus daemon
follow-up, not a silent fallback.

## Content-free check

Every displayed field is a state word, cost number, time or HMAC reference.
No surface may add a prompt, reply, bot name, approval detail, command or
target. The Android side and the iOS model follow the same vocabulary as
`Mobile / 04 Lock screen - content-free push and live status`.
