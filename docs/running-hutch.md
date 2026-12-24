# Running Hutch: terminal, desktop, or both

This is the one page to follow when you want Hutch running. It covers the
terminal app (TUI), the desktop app (GUI), and both at once on one engine.
Reference detail stays in [README.md](../README.md), the
[TUI README](../clients/tui/README.md), the
[desktop README](../clients/desktop/README.md) and the
[daemon README](../daemon/README.md); this page is the path through them.

Hutch has three programs:

| Program | What it is |
|---|---|
| `hutch-daemon` | The local service. It owns your chats, runs, spend and the agent engine (ZeroClaw). Both apps are windows onto it. |
| `hutch-tui` | The terminal app. |
| `hutch-desktop` | The desktop app (a Tauri window). |

Neither app does any work of its own. If you can reach a daemon, you can use
either app against it.

## 1. Pick how to run it

| I want | Do this | Section |
|---|---|---|
| Just the terminal app | Start `hutch-tui`. It starts and stops its own daemon. | [3](#3-terminal-app-only) |
| Just the desktop app | Start `hutch-desktop`. It starts and stops its own daemon. | [4](#4-desktop-app-only) |
| Both, seeing the same chats and one engine | Start a daemon yourself, then attach both apps to it. | [5](#5-both-apps-on-one-daemon) |
| To try something without touching my real data | Give every program its own `HUTCH_APP_DATA`. | [6](#6-a-separate-test-instance) |

Do not open the terminal app and the desktop app both in their default
"starts its own daemon" mode on the same data folder: the second one is refused
with a message. See [one daemon per data folder](#one-daemon-per-data-folder).

## 2. One-time setup

Run these from the repository root. They are the same for every way of running
Hutch.

1. Build all three programs in one profile. Release is faster to run:

   ```sh
   cargo build --release -p hutch-daemon -p hutch-tui -p hutch-desktop --bins
   ```

   The programs land in `target/release/`. The apps look for `hutch-daemon` in
   the same folder as themselves, so keep them together and build them in the
   same profile. If you use `cargo run -p hutch-tui` (a debug build), run
   `cargo build -p hutch-daemon` first so a debug daemon exists beside it.

2. Install the pinned engine into the data folder, once per data folder:

   ```sh
   ./target/release/hutch-daemon install --source "$(command -v zeroclaw)"
   ```

   `--source` must be the pinned ZeroClaw 0.9.0 binary; the command checks its
   size and hash. An app that starts its own daemon also looks for the engine
   itself on first run (`HUTCH_ZEROCLAW_BIN`, then `~/.cargo/bin/zeroclaw`, then
   `zeroclaw` on `PATH`), but a daemon you start yourself does not, so install
   it first for [section 5](#5-both-apps-on-one-daemon).

3. Pick where credentials live. The default is your operating system's keychain
   (on Linux that needs `secret-tool` and an unlocked Secret Service). On a
   machine without one, set this in **every** terminal you use for Hutch:

   ```sh
   export HUTCH_CREDENTIAL_STORE=file
   ```

   Keys are then kept in `<data folder>/secrets/credentials.json`, in a `0700`
   folder with a `0600` file. The daemon and both apps must agree on this
   setting, or one of them will not see the other's keys.

4. Connect a provider once, from either app: the TUI **Providers** screen
   (`n` adds a key) or the desktop **Settings, Connections**. Or from a
   terminal, with the key on standard input and never on the command line:

   ```sh
   printf '%s\n' "$OPENROUTER_API_KEY" | ./target/release/hutch-daemon setup connect-key --provider openrouter
   ```

   [README.md](../README.md#configure-api-keys-and-provider-logins) lists the
   other providers, plan keys, ChatGPT sign-in and local models.

### Where your data lives

The data folder is `HUTCH_APP_DATA` if set; otherwise:

| System | Default |
|---|---|
| Linux | `$XDG_DATA_HOME/hutch`, or `~/.local/share/hutch` |
| macOS | `~/Library/Application Support/hutch` |
| Windows | `%LOCALAPPDATA%\hutch` |

Inside it: `installed.json` and `bin/` (the installed engine), `state/`
(`channel-token`, `supervisor.json`), `logs/zeroclaw.log`, and
`secrets/credentials.json` when you use the file credential store. Some screens
in the apps (for example Files) read this folder directly, so always point the
apps at the same folder as the daemon they use.

## 3. Terminal app only

```sh
./target/release/hutch-tui
```

The app starts `hutch-daemon serve --port 0` itself, keeps a private random
token for that daemon, and stops the daemon when you quit. Useful options:

```sh
./target/release/hutch-tui --screen feed         # open on a screen
./target/release/hutch-tui --app-data ~/hutch-x  # use a different data folder
HUTCH_TUI_ASCII=1 ./target/release/hutch-tui     # plain ASCII glyphs
```

Screens for `--screen`: `start`, `first-run`, `chat`, `activity`, `feed`,
`routines`, `files`, `settings`, `providers`, `themes`. It needs a UTF-8
terminal of at least 80x24. `hutch-tui --help` prints every option.

- **First launch is slower.** On a fresh data folder the daemon installs and
  verifies the engine before the first screen. One measured cold start took
  about 10 seconds (taken while a build was running, so treat it as an upper
  bound); a warm start was about 0.1 seconds.
- **Quit.** Press Ctrl+C. If a run is going, the first press stops the run.
  With nothing running, the notice reads "Quit armed: press the same key
  again"; press Ctrl+C again. Quitting also stops the daemon the app started.
- **Help.** `?` lists the keys for the current screen. The full map is in
  [tui/TUI-KEYBOARD-AND-INTERACTION.md](tui/TUI-KEYBOARD-AND-INTERACTION.md).

## 4. Desktop app only

```sh
./target/release/hutch-desktop
```

The app needs a display. It finds `hutch-daemon` through `HUTCH_DAEMON_BIN`,
then beside its own executable, then `target/release` and `target/debug` of the
workspace, then `PATH`. It starts the daemon with a private random token and
stops it when you close the window.

```sh
./target/release/hutch-desktop --app-data ~/hutch-x   # different data folder
./target/release/hutch-desktop --status-json          # print the on-disk engine state as JSON and exit (a diagnostic)
```

If the window shows a connection banner, read its detail line first and use
**Retry**. [Troubleshooting](#8-troubleshooting) lists the common causes.

## 5. Both apps on one daemon

Start a daemon yourself, then attach each app to it. Both apps then show the
same chats, runs and spend, and there is one engine.

Use the same data folder for all three programs. Set it once per terminal:

```sh
export HUTCH_APP_DATA="${XDG_DATA_HOME:-$HOME/.local/share}/hutch"   # or any folder you choose
export HUTCH_CREDENTIAL_STORE=file                                   # only if you have no keychain
```

**Terminal 1, the daemon.** Leave it running:

```sh
./target/release/hutch-daemon serve --port 8787
```

It prints `{"event":"listening","port":8787}` and mints a token at
`$HUTCH_APP_DATA/state/channel-token` (`0600`, 64 hex characters) if there is
none. Use `--port 0` to take any free port; then use the port it prints below.

**Terminal 2, the terminal app:**

```sh
export HUTCH_APP_DATA=... HUTCH_CREDENTIAL_STORE=file   # as above
export HUTCH_DAEMON_URL=http://127.0.0.1:8787
export HUTCH_CHANNEL_TOKEN="$(cat "$HUTCH_APP_DATA/state/channel-token")"
./target/release/hutch-tui
```

**Terminal 3, the desktop app,** with the same three exports:

```sh
./target/release/hutch-desktop
```

Notes on attaching:

- **The terminal app needs `HUTCH_CHANNEL_TOKEN`.** It does not read the token
  file. Without it every call fails with `unauthorized (401) - a valid bearer
  token is required`. The desktop app can read the token file itself when
  `HUTCH_APP_DATA` points at the daemon's folder, but setting
  `HUTCH_CHANNEL_TOKEN` works for both.
- **`HUTCH_DAEMON_URL` means "do not start one".** Neither app starts a daemon
  of its own while it is set, and nothing falls back to starting one if the URL
  is wrong.
- **The token is a password to your Hutch.** Keep it out of shell history you
  share, screenshots, logs and bug reports. The daemon only listens on
  `127.0.0.1`.
- **Quitting an app does not stop this daemon.** It belongs to you; see
  [stopping things](#7-stopping-things).

## 6. A separate test instance

To try a build or a setting without touching your real chats, point every
program at its own folder:

```sh
export HUTCH_APP_DATA="$HOME/hutch-sandbox"
export HUTCH_CREDENTIAL_STORE=file
./target/release/hutch-daemon install --source "$(command -v zeroclaw)"
./target/release/hutch-tui
```

With the file credential store the keys are inside the sandbox folder, so
nothing is shared. With the OS keychain, keys are stored under a service name
(`hutch` by default), not per data folder, so a "separate" instance would see
your real keys; set `HUTCH_CREDENTIAL_STORE=file` or a different
`HUTCH_KEYCHAIN_SERVICE` to separate them. Delete the sandbox folder to throw
the instance away.

## 7. Stopping things

| What you started | How it ends |
|---|---|
| `hutch-tui` on its own | Quit (Ctrl+C, then Ctrl+C again). Its daemon and engine stop with it. |
| `hutch-desktop` on its own | Close the window. Its daemon and engine stop with it. |
| A daemon you started | Ctrl+C in its terminal, or the clean stop below. The engine stops with it. |

An app that dies without closing (a crash, `kill -9`) leaves its daemon to
notice and exit by itself; the daemon watches for its parent.

The clean way to stop a daemon you started, from any terminal:

```sh
curl -X POST -H "Authorization: Bearer $(cat "$HUTCH_APP_DATA/state/channel-token")" \
  http://127.0.0.1:8787/v1/daemon/shutdown
```

It answers `{"stopped":true}`. Ctrl+C also works, but it ends the daemon
without a clean shutdown, so `hutch-daemon status` may then print
`stale state: recorded pid ... is not running`. That is harmless; the next
`serve` replaces it.

The engine can also be controlled from inside the apps without stopping the
daemon: in the terminal app press **Ctrl+Shift+E** (Start, Stop, Restart,
Refresh, plus state and log tail); in the desktop app use the engine menu
("Stop the engine" or "Restart the engine"). If the engine process dies, the
daemon restarts it by itself within about a second, so you rarely need to.

## 8. Troubleshooting

Each row was reproduced against a running daemon.

| What you see | Cause | Fix |
|---|---|---|
| TUI shows `unauthorized (401) - a valid bearer token is required` | Attached with `HUTCH_DAEMON_URL` but no `HUTCH_CHANNEL_TOKEN` | Export the token as in [section 5](#5-both-apps-on-one-daemon) |
| Desktop banner: "HUTCH_DAEMON_URL is set but no channel token was provided" | No token in the environment and none at `<data folder>/state/channel-token` for the folder the desktop is using | Set `HUTCH_CHANNEL_TOKEN`, or set `HUTCH_APP_DATA` to the daemon's folder, then **Retry** |
| Desktop connects but shows no providers or chats | The desktop is using a different data folder than the daemon | Set the same `HUTCH_APP_DATA` for both |
| `hutch-daemon: another Hutch daemon is already serving this data folder (pid ..., port ...)` | A daemon (often the other app's) already holds this folder | Follow the message, or see [one daemon per data folder](#one-daemon-per-data-folder) |
| `hutch-daemon: cannot start the channel: Address already in use (os error 98)` | Port 8787 is taken, often by a daemon you forgot | Stop that daemon, or start this one with `--port 0` and use the printed port |
| Engine shows "stopped" on a new data folder | The engine was never installed there | Run `hutch-daemon install --source ...` ([section 2](#2-one-time-setup)) |
| Engine "crashed" or will not start | The engine binary is missing, not executable, or failed its check | Read the failure and log tail: `curl -H "Authorization: Bearer $TOKEN" http://127.0.0.1:8787/v1/daemon/status`, or `hutch-daemon logs`. The failure kind and message are in the reply. Reinstall with `install --source ...`, then Start from the engine control |
| Keychain errors, or keys saved in one place are missing in another | The daemon and an app use different credential stores | Set the same `HUTCH_CREDENTIAL_STORE` in every terminal |
| The app cannot find `hutch-daemon` | Not built in the same profile, or not beside the app | Build both in one profile, or set `HUTCH_DAEMON_BIN=/path/to/hutch-daemon` |
| First TUI screen takes several seconds | Engine install and check on a fresh data folder | Wait once; later starts are fast |
| TUI looks broken or garbled | Terminal is not UTF-8 or is under 80x24 | Use a UTF-8 terminal at 80x24 or larger, or set `HUTCH_TUI_ASCII=1` |

### One daemon per data folder

Two daemons on one data folder would both append to the same transcript and
each supervise an engine, with nothing to coordinate the two writers. So a
daemon takes an exclusive lock on `<data folder>/state/daemon.lock` before it
opens anything, and a second one on the same folder refuses to start:

```
hutch-daemon: another Hutch daemon is already serving this data folder (pid 4242,
port 41873), so this one did not start: two daemons would write the same
transcript. ...
```

The message ends with what to do. If the daemon that holds the folder uses the
token file (you started it with plain `hutch-daemon serve`), it gives a
line to paste, `HUTCH_DAEMON_URL=http://127.0.0.1:<port> HUTCH_CHANNEL_TOKEN="$(cat "<token file>")"`
(the path is quoted because a macOS data folder contains a space), as in
[section 5](#5-both-apps-on-one-daemon). If the holder has not finished starting
it says to try again in a few seconds. If it was started by an app (each app
starts its own daemon with a private token, which cannot be shared), close that
app, give the new one its own `HUTCH_APP_DATA`, or start one daemon yourself and
attach both apps to it.

Things worth knowing:

- A daemon that cannot write its own `state/daemon.json` (a full or read-only
  disk) exits with an error instead of running without it, because otherwise a
  second daemon would be told "still starting" for as long as the first runs.
  `probe` keeps the folder until its engine has stopped, not just until its own
  code finishes.
- This is what you will see if you open `hutch-tui` and then `hutch-desktop` in
  their default mode on one folder. It is intended: before the lock, both ran
  and wrote to the same transcript.
- The lock is released the moment the holder exits for any reason, including
  `kill -9` and a crash, so there is no stale lock to clean up. `daemon.json`
  next to it (`pid`, `role`, `port`, `shareable`) can outlive a crashed daemon;
  it is only a hint and the lock decides.
- `hutch-daemon probe` and `hutch-daemon update` take the same lock, so they
  refuse while a daemon holds the folder (and a daemon refuses while one of
  them runs); `update` also refuses if `supervisor.json` names a live process,
  which catches a daemon from before the lock existed. These commands do not
  take it: `install`, and the ones that open the transcript (`handoff`, `mcp`,
  `memory`, `policy`, `proposals`, `provider`, `setup`, `skills`, `websearch`,
  and the readers `runs`, `run`, `rollups`). Two processes writing at once has
  not been tested, so do not run the writing ones, or ever `install`, while a
  daemon is serving the folder.
- If a daemon is killed with `kill -9`, the engine it was supervising can keep
  running; the next daemon does not adopt or stop it. Check for a stray engine
  process before starting again.
- Different folders never block each other.
- A folder on a file system without file locking (some network shares) makes the
  daemon refuse to start with a message about the lock, not run unprotected. Use
  a local `HUTCH_APP_DATA`.

## 9. The same job in both apps

| Job | Terminal app | Desktop app |
|---|---|---|
| Edit what the Feed looks for | Feed screen, `e` (Ctrl+S saves, every version is kept) | Feed, the **Edit instructions** button |
| Pause an assistant's routines | Routines screen, `p` | Assistants, **Pause** / **Resume** |
| Add, test or remove a provider key | Providers screen: `n`, `t`, `x` | Settings, Connections |
| Start, stop or restart the engine | Ctrl+Shift+E | Engine menu |
| Search chats, bots, runs, files, memory | Search overlay | Search |

Every count, cost and status either app shows is computed from the same
transcript, so the two always agree when they are attached to the same daemon.
