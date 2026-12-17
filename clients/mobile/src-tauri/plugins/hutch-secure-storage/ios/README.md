# iOS Keychain side (code-complete, waits for a Mac)

This directory is the Swift half of S3.3's secure storage plugin. It is
written and reviewed as code in this slice and is not compiled or device
tested here because no Mac is available. Report it as code-complete and
unverified, waiting on a Mac, until a Mac build and real-device check land.

## Shape

- `Sources/HutchSecureStoragePlugin.swift` registers the Tauri plugin class
  and exposes `deviceKeyPublic`, `signApproval`, `credentialPut`,
  `credentialGet` and `credentialDelete`. It has no private-key export command
  and no raw-blob signing command.
- `Sources/DeviceKeyStore.swift` holds the Ed25519 (Curve25519 signing) device
  key as a generic-password Keychain item. Signing parses and validates the
  canonical `hutch-approval-v1` message before signing. The related credential
  store uses the same Keychain surface for S4.1 relay credentials.
- `Sources/KeychainStore.swift` uses
  `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` with
  `kSecAttrSynchronizable` explicitly off. That class is the tightest one
  that keeps the device key readable by the cold notification-action path
  while the phone is locked after the first unlock. Before the first unlock
  after a reboot the item is unreadable and actions fail closed, matching the
  recorded S3.1b edge. `ThisDeviceOnly` keeps the key out of backups and
  device migration; synchronizable off keeps it out of iCloud Keychain.
- `Sources/ApprovalMessage.swift` mirrors the Rust and Android field refusals.

## Deferred to the Mac

- Wire the Swift package into the generated iOS project (the app crate calls
  `hutch_secure_storage::init()`, and Rust already uses
  `register_ios_plugin(init_plugin_hutch_secure_storage)` under
  `target_os = "ios"`).
- Build the Swift sources, run the cold notification-action path with the
  phone locked, and verify the device key's reinstall and device-wipe
  behaviour on a real iPhone. Keychain items persist across app reinstall and
  do not survive a device wipe; no live claim is made in S3.3.
