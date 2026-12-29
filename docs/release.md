# Building the installers

Hutch's desktop installers carry everything a person needs to start: the
desktop app, the background service (`hutch-daemon`), the terminal app
(`hutch-tui`), the practice engine and ZeroClaw's pinned release archive. No
terminal, Rust toolchain or environment variable is needed to run them.

## Build on your own machine

From the repository root:

```bash
python3 scripts/release/stage_sidecars.py
cd clients/desktop/src-tauri
cargo tauri build --config tauri.release.conf.json --bundles deb,appimage   # Linux
cargo tauri build --config tauri.release.conf.json --bundles nsis,msi      # Windows
```

You need the Tauri CLI (`cargo install tauri-cli --version "^2" --locked`) and,
on Linux, the WebKitGTK build packages listed in `clients/desktop/README.md`.

`stage_sidecars.py` builds the three Hutch programs in release mode and copies
them to `clients/desktop/src-tauri/binaries/` (ignored by git) with the target
triple Tauri expects. It downloads ZeroClaw's release archive for the target
and stops unless the archive's SHA-256, and the size and SHA-256 of the engine
inside it, match the pins in `daemon/src/supervisor/release.rs`.

## What the installer does on first launch

1. The desktop app finds `hutch-daemon` beside itself and starts it.
2. It finds the bundled ZeroClaw archive (`/usr/lib/Hutch/engine/` on Linux,
   `engine\` beside the app on Windows) and passes it as `--source`.
3. The daemon checks the archive against the pinned hash, unpacks only the
   engine, checks the engine's size and hash, installs it under the app-data
   folder and starts it. Any mismatch stops here with a plain error.

The engine ships as the original archive, not a loose binary, because the
AppImage builder rewrites every ELF file it bundles (it patches library
paths), which changed the engine's size and broke the pin. The archive passes
through every packager untouched.

## Verified

- Linux `.deb` and `.AppImage`, built and run on Ubuntu 24.04 (x86_64) from a
  fresh home folder with no environment variables: the daemon started, the
  engine was checked, installed and started, and setup opened. Screenshots are
  kept with the pull request.
- Windows: the release workflow builds NSIS and MSI installers, but they have
  not been run on a Windows machine yet. Provider keys go to Windows Credential
  Manager (S2.7 follow-up 5); a key an older build left in the permissioned file
  store is still read, and moves to Credential Manager the next time it is saved.

## Draft releases from GitHub

Actions > release > Run workflow, with a tag such as `v0.1.0`, builds every
file below on GitHub's own Linux and Windows machines and puts them in a
**draft** release. A draft is visible only to people who can push to the
repository; nothing is public until someone opens the draft and presses
Publish. A pull request that changes the release files runs the same builds
and the Store package test, but makes no release.

| File | What it is |
| --- | --- |
| `Hutch_<version>_amd64.deb` | Debian and Ubuntu installer |
| `Hutch_<version>_amd64.AppImage` | Any-Linux app, no install |
| `Hutch_<version>_x64-setup.exe` | Windows installer (unsigned) |
| `Hutch_<version>_x64_en-US.msi` | Windows installer for managed PCs (unsigned) |
| `Hutch_<version>_x64.msix` | Microsoft Store package (the Store signs it) |
| `SHA256SUMS.txt` | One line per file: the SHA-256 in hex, two spaces, the file name (`sha256sum` format) |

To check a download: `sha256sum -c SHA256SUMS.txt --ignore-missing` on Linux,
or `Get-FileHash .\Hutch_<version>_x64-setup.exe` in PowerShell and compare.

## The Microsoft Store route

The Store signs the app for free, so Windows shows no unknown-publisher
warning for people who install from the Store.

1. Register as an individual developer in Partner Center (free; it asks for ID
   and a selfie). This and the submission are yours to do.
2. Reserve the name "Hutch" and open Product identity. Copy
   `Package/Identity/Name` and `Package/Identity/Publisher`.
3. Run the release workflow with those two values in `store_name` and
   `store_publisher`. The `.msix` in the draft then carries your identity.
4. Upload that `.msix` in the submission. Partner Center asks you to declare
   the `runFullTrust` capability: Hutch is a desktop app that runs its own
   background service and needs it.

`scripts/release/build_msix.ps1` lays out the same files the installer
carries (the app as `Hutch.exe`, the three helper programs and the pinned
engine archive under `engine\`) and packs them with the Windows SDK's
`makeappx`. `scripts/release/test_msix.ps1` signs a copy with a throwaway
certificate, installs it, opens Hutch from its Start menu entry and checks that
the background service starts from inside the package.

## Not here yet

- **Signing the direct downloads.** Linux packages need none. The Windows
  `.exe` and `.msi` are unsigned, so SmartScreen warns; Azure Artifact Signing
  (a monthly fee) would fix that and is Kevin's decision. The Store package
  doesn't need it.
- **Publishing.** The workflow only makes drafts. Pressing Publish is a
  person's decision.
- **Updates.** No auto-update yet.
- **Voice and video.** `hutch-voice` and `hutch-media` (with its pinned
  FFmpeg) are not bundled. Those features say they are unavailable until a
  later download step exists.
- **macOS.** Not built; it needs an Apple Developer ID to avoid Gatekeeper
  warnings.
