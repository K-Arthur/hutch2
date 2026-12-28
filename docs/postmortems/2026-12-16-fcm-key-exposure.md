# 2026-12-16: the FCM key was exposed in terminal output

## What happened

During the S3.1 push proof setup and debugging on December 16, 2026, the Firebase Cloud Messaging service-account key for the Hutch project was printed once in terminal output on the build machine. The key itself is not in this repository, in any log the daemon keeps, or in any file this entry links to. Checks run the same day confirmed where the key material actually lived: the service-account key only in the OS keychain, the Firebase config file only at its gitignored location, and the temporary download copies deleted.

## What it cost

A credential that has been visible once cannot be treated as private again, however careful the handling afterwards. The key has to be rotated before the relay's live proof can be trusted, and that rotation is still owed as of December 28, 2026. Until it happens, the S4.1 relay live proof waits on a fresh key, because proving delivery with a compromised sender credential would prove the wrong thing.

## What changed

- The S4.1 brief now requires a freshly rotated key created for the forwarder, and forbids reusing or copying the exposed credential onto the forwarder host. If only the old key is available at live-proof time, the builder stops and reports the rotation as the blocker.
- Credential placement checks (keychain only, config only at its gitignored path, no copies in downloads) are part of the written proof record, not an afterthought.
- Rotation steps are recorded on the project board as a named owner step: create the new key, replace the keychain entry, delete the old key, restart the daemon.

## Status

Open. The rotation is the maintainer's step and has not been done yet.
