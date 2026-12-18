# hutch-secure-storage

The first-party Tauri plugin that wraps platform secure storage for the Hutch
mobile proof app. It holds the phone's device key and exposes the bounded
credential slots S4.1 relay credentials will use. It is separate from
`hutch-push` so storage has one responsibility and can be reused by the S3.4
shell without widening the push bridge.

## Platform reality and the S3.3 design

Android Keystore has no Ed25519 key algorithm on the API 37 platform surface
(supported key algorithms are RSA, EC, AES, HMAC, 3DES and ML-DSA). The S3.2
daemon verifies only 32-byte Ed25519 keys and 64-byte signatures, and this
slice's write set does not widen into the daemon. The design therefore keeps
the S3.2 Ed25519 contract and moves the key at rest under a non-exportable
Android Keystore AES-256-GCM wrapping key: the key is generated inside
Keystore, never exported, and encrypts the Ed25519 seed and every credential
before they reach SharedPreferences. The seed is unwrapped in process memory
only while a canonical approval message is signed. This is weaker than a
Keystore-native signing key, which the platform cannot provide for Ed25519;
moving to an EC P-256 device key signed inside Keystore needs a cleared daemon
verification change and a re-pair.

The iOS side uses `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` with
`kSecAttrSynchronizable` off for the device key and credentials. It is
code-complete in `ios/` and waits for a Mac to build and verify on a device.

## Surface and refusals

Rust exposes `device_key_public`, `sign_approval`, and the credential slots
`credential_put`, `credential_get` and `credential_delete`. Native commands
mirror the same names. The plugin uses Tauri's native plugin handle, not a
webview command surface; no secret-bearing call is exposed to the webview.

- There is no private-key export command and no response carries private key
  bytes or the raw Ed25519 seed.
- `signApproval` accepts structured approval id, decision, device id,
  timestamp and nonce fields, validates them with the daemon's rules and
  rebuilds the canonical `hutch-approval-v1` message itself. Any other
  message shape is refused before signing, and `DeviceKey.sign` refuses a
  message that does not exactly parse as canonical.
- Credential slots are 1 to 64 lowercase identifier characters and values are
  non-empty UTF-8 up to 4096 bytes with no NUL. Reads and deletes accept only
  a slot name; there is no enumeration.

## Android Keystore properties

- The wrapping key is generated inside Android Keystore as AES-256-GCM.
- `setUserAuthenticationRequired(false)` and no `setUnlockedDeviceRequired`
  keep the key usable whenever the app process runs, including with the
  keyguard showing and before first unlock after a reboot, so the S3.1b cold
  lock-screen action path can sign without per-use authentication.
- Credential-encrypted app storage is still unreadable before the first
  unlock after a reboot; decisions fail closed as "secure storage is
  unavailable" or "bridge is not armed". The daemon approval TTL is minutes,
  so the recorded S3.1b edge remains acceptable.

## Migration and storage items

- The live paired A36 carried an interim Ed25519 private key in
  `BridgeConfig` SharedPreferences. On first key use after upgrade,
  `DeviceKeyStore` imports that key under the Keystore wrapping key, keeps the
  same public key and pairing, and removes the plaintext prefs entry. Clearing
  app data or uninstalling destroys Keystore keys, which requires a re-pair on
  that device; the daemon registry key is replaced by the shipped S3.2 pairing
  route.
- The S3.1b `channel_token` is a bearer credential and moves to an encrypted
  credential slot; the legacy plaintext value is migrated on first read and
  removed.
- The loopback `base_url`, public `device_id` and redacted `last_action_result`
  stay in app-private SharedPreferences because they are non-secret bridge
  state the cold receiver reads directly. The FCM token stays in Rust memory
  only and is never persisted or returned to the webview. Relay credentials
  have a tested storage surface but no relay client is built in this slice.

## Verification

Host checks: `cargo test -p hutch-secure-storage` and `./scripts/check.sh`.
The crate tests cover refusal behaviour: canonical approval shape and field
edges, unshaped message refusal, malformed credential slots and values, and
the wire shapes. The daemon pairing and signing suite is unchanged.

Real-device A36 runbook and results (executed Dec 17, 2026 UTC):

1. Build: `cargo tauri android build --debug --apk --target aarch64`, then
   `adb install -r` over the existing S3.1b install with app data kept. The
   proof app armed its FCM token and paired fresh through S3.2's routes. The
   secure prefs held `device_public_hex` and the wrapped
   `device_private_wrapped` only; `hutch_push_bridge` had no
   `device_private_key`/`channel_token`, and a recursive app-files scan found
   no `BEGIN PRIVATE KEY` or plaintext key name.
2. Reinstall survival: `adb install -r` over the kept app data was repeated
   after pairing. The device public key was identical before and after
   (`cc90a124...7c2845`) and the wrapped key remained present. With the app
   process killed (`pidof` empty), the keyguard showing (`deviceLocked=1`) and
   the phone in flight mode with only the adb-reverse loopback, notification
   Approve and Deny both signed and reached the daemon:
   - Approve `hutch-approval-1797499778572-7`: transcript
     `approval.decided` with `decided_by: "phone"`, `decision: "approve_once"`,
     HTTP 200, GET state `approved`.
   - Deny `hutch-approval-1797499953362-9`: transcript `approval.decided`
     with `decided_by: "phone"`, `decision: "deny"`, HTTP 200, GET state
     `denied`.
   The first tap while flight mode had dropped adb reverse returned a recorded
   transport error and changed nothing; restoring `adb reverse tcp:8787
   tcp:8787` and retrying decided the same pending approval normally.
3. Clear/wipe behaviour: `adb shell pm clear com.hutch.pushproof` was run, then
   the app relaunched. The wrapped seed and device key were gone, the next
   launch created a different public key (`3e04ebc5...e75284`), and the phone
   re-paired as `dev-02000051ff25274d`; the stale pre-clear device record was
   removed through the shipped pairing route. A post-clear approval
   `hutch-approval-1797500224064-11` then approved from the locked keyguard as
   `decided_by: "phone"` with HTTP 200. A real device wipe (factory reset) was
   not performed because it would erase Kevin's phone; Android's platform
   behaviour is that factory reset removes app data and Android Keystore keys.
4. Lock-screen note: the earlier S3.3 run in this session had the A36
   keyguard on `Swipe`, not a credential-gated password plus fingerprint
   screen (`locksettings get-disabled` false; swipe unlocked without a
   credential), so the cold receiver there proved `decided_by: "phone"`
   across the showing keyguard (`deviceLocked=1`) but not the credential-gated
   tap. The closing proof (Dec 17, 2026 UTC, 11:10:53–11:12:01) re-ran the
   lock-screen path with the secure lock engaged: `CredentialType: PASSWORD`,
   `LockType: PASSWORD, Fingerprint`, `deviceLocked=1`,
   `isKeyguardShowing=true`, `trustState=UNTRUSTED`, `locksettings
   get-disabled` false. With the app process killed (`pidof` empty), the phone
   locked and offline in airplane mode, lock-screen Approve
   `hutch-approval-1797505853163-3` (11:11:24Z) and Deny
   `hutch-approval-1797505906916-5` (11:12:01Z) both landed in the daemon
   transcript as `approval.decided` with `decided_by: "phone"`, decision
   `approve_once` / `deny`, HTTP 200, state `approved` / `denied`; the keyguard
   stayed showing and `deviceLocked=1` after each tap. The notifications used
   the documented local action-notification path over adb reverse because the
   phone was offline; the wrapped key remained paired as
   `dev-02000051ff25274d` (`3e04ebc5...e75284`). The iOS half remains
   code-complete and unverified on a Mac.
5. Inspect logcat and app files for the absence of private key material; no
   command or log returns it.

## S3.5 note

The canonical `hutch-approval-v1` signing validation now accepts
`approve_class` alongside `approve_once` and `deny`, so the in-app sheet can
use the daemon's Always allow option. The lock-screen receiver still sends
only `approve_once` and `deny`; the device key itself and the cold lock-screen
signing path are unchanged.

## S3.6 note

The S3.6 surfaces use the same encrypted credential slot mechanism for a
separate 256-bit HMAC key in slot `surface_hmac_key` (Android Keystore-wrapped
AES-GCM SharedPreferences; iOS Keychain AccessibleAfterFirstUnlockThisDeviceOnly,
synchronizable off). `SurfaceRefs` deletes the slot on unpair; the key is never
returned to the webview or logs and produces only `hrun_`/`hapv_` HMAC
references for the notification, widget and Live Activity snapshots.
