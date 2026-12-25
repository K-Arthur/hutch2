# Runtime Diagnostics — Boot-to-First-Turn Sweep (Task 1)

Inspected cold launch through first streamed turn for Desktop, TUI, daemon, supervisor,
provider proxy and credential storage. Kept uncommitted per task instructions.

## P0 / P1 Runtime Blockers (fixed in this task)

1. **P0 — Router config v1.0.0 rejected at engine-config render (`502`).**
   Reproduced against the real dirty profile: `router.json` carried
   `contract_version: "1.0.0"` (created before contract amendments v1.4 bumped C4);
   `load_router_config` parsed it, then `validate_router_config` failed with
   `router config contract_version must be 1.1.0` while preparing ZeroClaw config.
   Fixed with idempotent, atomic on-load migration of `1.0.0 -> 1.1.0` preserving every
   user field (providers, bots, rules, notes, context_management, housekeeping, etc.).
   Unknown/missing versions still fail with an actionable message and leave the file untouched.
   Evidence: `daemon/src/provider/migrate.rs`, `daemon/src/provider/store_config.rs`, tests.

2. **P0 — Provider records retained pre-1.1.0 schema in reads/writes.**
   Existing provider records (openrouter, opencode-go, commandcode) were `1.0.0`;
   `fetch_provider` preserved the old version when refreshing existing files and
   `write_provider_record` emitted whatever version was passed. Fixed writers to always emit
   current `1.1.0`, and auto-migrated old provider files on load, changing only the version
   marker and preserving credentials/auth refs/model metadata.
   Evidence: `daemon/src/provider/fetch.rs`, `store_config.rs`, migration tests.

3. **P0 — Cold launch never started the supervised engine.**
   `hutch-daemon serve` only opened the loopback channel; Desktop/TUI reported connected
   but left the engine `stopped` until a manual Start/Restart. Fixed `serve` to start the
   installed (or newly installed `--source`) pinned engine before printing the listening
   line; failures are recorded in supervisor state/status instead of aborting the channel.
   Verified real Desktop and TUI cold launches reach `daemon=ready/running` with no failure.
   Evidence: `daemon/src/cli/serve.rs`, cold-profile and dirty-profile runs.

4. **P1 — Empty existing `providers/` directory crashed proxy-config render with `502`.**
   `zeroclaw::render` only checked whether the directory existed, then `load_config`
   failed “no provider configuration”. Now an empty provider set falls back to the seed
   proxy config; malformed provider files still surface their real error.
   Evidence: `daemon/src/provider/zeroclaw.rs`, regression test.

5. **P1 — Supervisor startup crash omitted engine log tail in `Why did it stop?`.**
   Exit recording only collected log tails for `Ready`/`Restarting`; an engine that died
   during `Starting` lost its stderr/log tail. Included `Starting` for intended-running exits,
   so failure details and tail survive on startup crashes/handshake failures.
   Evidence: `daemon/src/supervisor/runtime/child.rs`, existing + new state tests.

6. **P1 — Desktop onboarding summary ignored provider auth config (`env:` refs / lifecycle).**
   Desktop `provider_setup::summary` always looked up `keychain:<service>/<provider>` instead
   of the provider record's `auth.method` / `credential_ref`, so an env-referenced or
   non-default credential was shown disconnected (or a missing key could look healthy).
   Now reads the record; `env:` presence and keychain refs are checked, local/no-auth is
   treated correctly, and missing keys remain an explicit disconnected state.
   Evidence: `clients/desktop/src-tauri/src/provider_setup.rs`, new unit test.

7. **P1 — Wayland showed a generic window icon; icon metadata was not bundled.**
   `tauri.conf.json` had `bundle.active: false`, no icon list, and `enableGTKAppId: false`,
   so the Linux/Wayland window had no GTK app id matching a `.desktop` entry.
   Set `app.enableGTKAppId: true`, `bundle.active: true`, `bundle.icon: ["icons/icon.png"]`
   and added config/PNG validation test.
   Evidence: `clients/desktop/src-tauri/tauri.conf.json`, `config_tests.rs`.

8. **P1 — Startup failure diagnostics were swallowed by client daemon spawners.**
   Desktop/TUI spawned `hutch-daemon serve` with stderr inherited/null and reported only
   “no listening line”, hiding install/pin/config/proxy-bind errors. Both now capture stderr,
   include the last error lines in the spawn error, and drain stderr after success.
   Evidence: `clients/desktop/src-tauri/src/daemon_service.rs`, `daemon_service/stderr.rs`,
   `clients/tui/src/service/launch.rs`, `service.rs`.

9. **P1 — Shutdown could orphan daemon/engine processes; parent death left daemons running.**
   Client shutdown waited only 2–3 s while supervisor stop grace can take >6 s, then killed
   the daemon, potentially orphaning ZeroClaw. Increased the shutdown wait/timeouts to match
   stop grace, drained stderr, and added a daemon parent-PID watchdog (`HUTCH_PARENT_PID`) so
   client crashes/kills stop the supervisor cleanly. Also made first-time channel-token
   creation atomic (`create_new`) so concurrent starts agree on one token.
   Evidence: `daemon/src/channel/watch.rs`, `token.rs`, `daemon_service.rs`, TUI `service.rs`/`api.rs`.

## Deferred to UI / Feature Audit (Tasks 2–4; not fixed here)

- Desktop/TUI launch args freeze the selected provider/model in `serve` startup env/metadata;
  changing the model in Settings updates routing but `run.started` stored `provider/model`
  can lag until the daemon restarts. (UI/feature gap; routing/proxy itself is correct.)
- TUI relies on focus/action/terminal events rather than idle polling; an idle engine crash
  or external restart is not reflected until the next focus/action refresh (by design of the
  performance pass, but a visible-status parity gap).
- Desktop `Why did it stop?` panel is only rendered when the engine is down; last failure is
  preserved in `/v1/daemon/status` but not exposed while running.
- Diagnostic details from corrupted/invalid credential files are collapsed to a boolean in
  some Desktop summary surfaces (the daemon setup/check route surfaces the detailed error).
- Placeholder brand icon is still the generated 128×128 mark; final brand/package assets and
  `.desktop` installation are packaging work. On a raw `cargo run` without an installed
  desktop entry, Wayland compositors may still fall back to a generic icon even with the
  app id configured.
- TUI attach with `HUTCH_DAEMON_URL` requires explicit `HUTCH_CHANNEL_TOKEN` (documented;
  unlike Desktop it does not read `state/channel-token`).
- Full daemon APIs for chats/feed/routines/share/question/account management listed in
  `UI_PARITY_AUDIT.md` remain feature work.

## Verification Receipts

- Dirty profile (real legacy `contract_version: 1.0.0` router + provider records):
  migrated in place to `1.1.0`; real OpenCode Go key resolved; engine ready; prompt streamed
  and persisted `READY`; TUI PTY run completed and exited cleanly; Desktop cold launch
  reached `daemon=ready` and terminated back to `stopped` with no orphan processes.
- Clean profile (empty app-data): `serve --source` installed pinned engine, auto-started,
  `/v1/daemon/status` = `running`, `/v1/setup` first-run state valid.
- Kill/restart: SIGKILL recorded `unexpected_exit` with signal detail; explicit Stop leaves
  no failure; Restart from stopped and from failed recovers to `running` with a new pid.
- Gates: `TMPDIR=$PWD/.agent/tmp ./scripts/check.sh` -> `ALL CHECKS PASSED`
  (fmt, clippy `-D warnings`, check, workspace tests, limits 1298 files, deps 14,
  perf harness); `python3 scripts/check_limits.py` -> OK; `python3 scripts/check_deps.py` -> OK.

## Version Drift Prevention (follow-up to Task 1)

- Centralized daemon contract/config schema versions in `daemon/src/versions.rs`
  and policy config versions in `policy/src/lib.rs`; all writers and validators
  now reference these constants instead of hardcoded semver literals.
- Fixed the remaining C3 writer drift: transcript writers now emit the C3
  current schema version (`1.4.0` via `C3_SCHEMA_VERSION`) instead of `1.3.0`.
- Generalised C4 on-load migration to normalize every listed legacy version
  (`C4_LEGACY_CONTRACT_VERSIONS`) to `C4_CONTRACT_VERSION`, with migration
  happening before schema validation and unknown versions rejected untouched.
- Added stdlib-only `scripts/check_versions.py` (plus `scripts/version_source_checks.py`)
  to `scripts/check.sh`: verifies C1-C5 machine versions against titles, prose,
  contract table, generated desktop tokens, Rust constants, C3/C4 accepted
  version enums, conformance evidence, owner references, and absence of
  hardcoded semver literals in production Rust.
- Updated `contracts/README.md`, `daemon/README.md` and `README.md` with the
  contract-change and migration workflow.
- Verification: `TMPDIR="$PWD/.agent/tmp" ./scripts/check.sh` -> ALL CHECKS PASSED
  (fmt, clippy -D warnings, check, workspace tests, size limits, deps, contract
  versions, perf harness).
