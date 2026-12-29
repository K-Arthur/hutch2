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

## Not here yet

- **Signing.** Linux packages need none. Windows installers are unsigned, so
  SmartScreen warns. The two routes are the Microsoft Store (free for
  individual developers; the Store signs MSIX packages) or Azure Artifact
  Signing for direct downloads (a monthly fee). Both are Kevin's decision.
- **Publishing.** The workflow keeps installers as artifacts and publishes
  nothing. A public release waits on the licence decision.
- **Updates.** No auto-update yet.
- **Voice and video.** `hutch-voice` and `hutch-media` (with its pinned
  FFmpeg) are not bundled. Those features say they are unavailable until a
  later download step exists.
- **macOS.** Not built; it needs an Apple Developer ID to avoid Gatekeeper
  warnings.
