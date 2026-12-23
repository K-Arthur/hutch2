# Hutch Phase 0 Codebase Audit (Read-Only)

- Repository: `/home/karthur/CodingProjects/hutch`
- Commit: `2fb08a0` (`fix(relay): close S4.2 review gaps ...`)
- Date: 2026-12-22
- Scope: static inspection of `daemon/`, `clients/desktop/`, `clients/tui/`, `clients/mobile/`, `relay/`, `accounts/`, `scripts/`, and docs, plus read-only local probes. No application code was changed.
- Local probes used for evidence:
  - `target/release/` contains `hutch-desktop` only; `hutch-daemon` and `hutch-practice-acp` are absent. `which hutch-daemon` is empty.
  - `cargo run -p hutch-desktop --release -- --help` exits 101: `could not determine which binary to run ... available binaries: hutch-desktop, hutch-practice-acp`.
  - `secret-tool` is installed; `secret-tool lookup service hutch provider openrouter` exits 0; D-Bus and `gnome-keyring-daemon` are running on this machine.
  - `~/.local/share/hutch/desktop/onboarding.json` records a completed setup (`provider: opencode-go`, `test_run_id`), and `~/.local/share/hutch/desktop/chats.json` contains local-only `local-*` "New chat" rows created after the release desktop binary was built.
  - `python3 scripts/check_deps.py` reports 15 third-party dependencies because it scans `.worktrees/`; the tracked workspace declares 14 (see section 4).

---

## 1. Daemon Surface & Services

### 1.1 Channel transport and auth

- Loopback HTTP/1.1 server: `daemon/src/channel/mod.rs:104-105` binds `127.0.0.1:port`. Default `serve` port is `8787` (`daemon/src/cli/serve.rs:33`). Desktop/TUI spawn with `--port 0` and read the `{"event":"listening","port":N}` line (`daemon/src/cli/serve.rs:56`, `clients/desktop/src-tauri/src/daemon_service.rs:115-147`, `clients/tui/src/service.rs:77-85,226-273`).
- Auth: every route requires `Authorization: Bearer <token>` (`daemon/src/channel/server.rs:59-66,76-84`). Token resolution order is `--token`, `HUTCH_CHANNEL_TOKEN`, then `<app-data>/state/channel-token` (minted 0600 if missing) (`daemon/src/channel/token.rs:7-42`).
- Protocol: plain HTTP/1.1 on loopback, no TLS, no WebSocket. Live run stream is SSE at `GET /v1/runs/{id}/events` (`daemon/src/channel/routes/stream.rs:104-143`). No `OPTIONS`/CORS handling; response has `Cache-Control: no-store` (`daemon/src/channel/http.rs:180-203`). Header cap 64 KiB, body cap 1 MiB (`http.rs:6-7,137-177`).
- Concurrency: one OS thread per accepted connection; SSE holds that thread (`server.rs:22-34`). No request-rate limit on the channel.

### 1.2 HTTP routes (complete inventory)

| Method | Path | Handler (file:line) | Notes / state |
| --- | --- | --- | --- |
| GET | `/v1/daemon/status` | `daemon/src/channel/routes.rs:163` | Supervisor state mapped to UI state |
| POST | `/v1/daemon/start` | `routes.rs:170` | 409 `already_running`, 502 `start_failed` |
| POST | `/v1/daemon/stop` | `routes.rs:196` | 502 `stop_failed` |
| POST | `/v1/daemon/shutdown` | `routes.rs:214` | Stops engine and channel |
| GET | `/v1/runs?limit=&state=` | `routes.rs:231` | Limit 1..200 |
| POST | `/v1/runs` | `routes.rs:254`, `create.rs` | Requires `Idempotency-Key` (>=8 chars); in-memory idempotency map |
| GET | `/v1/runs/{id}` | `routes.rs:110`, `routes/stream.rs:17` | Run summary |
| POST | `/v1/runs/{id}/cancel` | `routes.rs:282` | 409 if terminal |
| GET | `/v1/runs/{id}/events?after=` | `routes.rs:117`, `routes/stream.rs:104` | SSE; private runs use polling path |
| GET | `/v1/runs/{id}/detail` | `routes.rs:118`, `routes/stream.rs:30` | Run + events + unmapped + tool_calls |
| GET | `/v1/runs/{id}/transcript?after=` | `routes.rs:119`, `routes/stream.rs:66` | Private runs return empty arrays |
| POST | `/v1/runs/{id}/proposals` | `daemon/src/channel/proposals.rs:21` | Path `run_id` must match body |
| POST | `/v1/proposals` | `proposals.rs:15` | Parks skill/memory proposal |
| GET | `/v1/approvals?state=&run_id=` | `daemon/src/channel/routes/approvals.rs:11` | Filters |
| GET | `/v1/approvals/{id}?wait_seconds=` | `approvals.rs:43` | Long-poll up to 60 s |
| POST | `/v1/approvals/{id}/decision` | `approvals.rs:89` | Requires `Idempotency-Key`; phone origin requires Ed25519 signature headers (`routes/approvals_origin.rs:48-88`) |
| GET | `/v1/standing-rules` | `routes/rules.rs:14` | List |
| POST | `/v1/standing-rules` | `routes/rules.rs:14` | Requires `Idempotency-Key` |
| PATCH | `/v1/standing-rules/{id}` | `routes/rules.rs:26` | Requires `Idempotency-Key` |
| POST | `/v1/standing-rules/{id}/revoke` | `routes/rules.rs:72` | Requires `Idempotency-Key` |
| GET | `/v1/digest` | `daemon/src/channel/automation.rs:15` | 404 `digest_not_ready` until scheduler writes one |
| GET | `/v1/brief` | `automation.rs:18` | 404 `brief_not_ready` until scheduler writes one |
| POST | `/v1/triggers/webhook[/...]` | `automation.rs:21` | Refuses `private:true` bodies |
| GET | `/v1/setup` | `daemon/src/channel/setup.rs:21` | Setup state + engine status |
| POST | `/v1/setup/provider/key` | `setup.rs:27` | Key in JSON body; stores in keychain + real test call |
| POST | `/v1/setup/provider/local` | `setup.rs:33` | Probe (no model) or connect (model) |
| POST | `/v1/setup/workspace` | `setup.rs:39` | Validates existing writable dir, writes policy, patches bot |
| POST | `/v1/setup/bot` | `setup.rs:45` | Creates main bot |
| GET | `/v1/setup/subscriptions` | `daemon/src/channel/subscription.rs:25` | Plan catalog + status |
| GET | `/v1/setup/subscriptions/{id}` | `subscription.rs:39` | Includes open `sign_in` for OAuth |
| DELETE | `/v1/setup/subscriptions/{id}` | `subscription.rs:40` | Sign out / forget key |
| POST | `/v1/setup/subscriptions/{id}/sign-in` | `subscription.rs:41` | OAuth only (ChatGPT) |
| DELETE | `/v1/setup/subscriptions/{id}/sign-in` | `subscription.rs:48` | Cancel attempt |
| POST | `/v1/setup/subscriptions/{id}/key` | `subscription.rs:55` | PlanKey only (OpenCode Go, Command Code) |
| POST | `/v1/setup/subscriptions/{id}/check` | `subscription.rs:62` | Models/usage/optional test call |
| GET | `/v1/skills` | `daemon/src/channel/skills.rs:20` | List skills + gate status |
| GET | `/v1/skills/{id}` | `skills.rs:21` | Full skill content |
| POST | `/v1/skills/{id}/gate` | `skills.rs:23` | Requires shown digest |
| GET | `/v1/policy/caps` | `daemon/src/channel/caps.rs:22` | Reads `policy/policy.json` caps |
| PUT/PATCH | `/v1/policy/caps` | `caps.rs:27` | Requires `Idempotency-Key`; atomic rewrite + reload |
| GET | `/v1/providers/keys` | `daemon/src/channel/provider.rs:21,36` | Provider-key limits from config |
| GET | `/v1/housekeeping/routes` | `daemon/src/channel/housekeeping.rs:10` | Housekeeping route summary |
| GET | `/v1/private/model?bot_id=&provider=&model=` | `daemon/src/channel/private_route.rs:10` | Pre-send private model preview |
| GET | `/v1/bots` | `daemon/src/channel/bots.rs:21` | List (includes implicit main) |
| POST | `/v1/bots` | `bots.rs:22` | Requires `Idempotency-Key` |
| GET | `/v1/bots/{id}` | `bots.rs:29` | Get |
| PATCH | `/v1/bots/{id}` | `bots.rs:30` | Requires `Idempotency-Key` |
| GET | `/v1/spend` | `daemon/src/channel/spend.rs:20` | Aggregated from transcript ticks |
| POST | `/v1/coding/runs` | `daemon/src/channel/coding.rs:19` | Requires `Idempotency-Key`; no client UI starts one |
| GET | `/v1/coding/runs/{id}/diff` | `coding.rs:22` | Diff artifact |
| POST | `/v1/coding/runs/{id}/diff/{apply|discard}` | `coding.rs:25` | Apply/discard |
| GET | `/v1/push/devices` | `daemon/src/channel/routes/push.rs:32` | Redacted device list |
| POST | `/v1/push/devices` | `routes/push.rs:32` | Android only; iOS refused |
| POST | `/v1/push/test` | `routes/push.rs:39` | Requires `Idempotency-Key`; parks proof approval |
| POST | `/v1/push/relay/subscriptions` | `routes/push/relay.rs:26` | Paired device only |
| POST | `/v1/push/relay/subscriptions/{id}/verified` | `routes/push/relay.rs:32` | Confirms relay enrolment |
| POST | `/v1/pairing/sessions` | `daemon/src/channel/routes/pairing.rs:29` | Short-lived single-use QR session |
| POST | `/v1/pairing/complete` | `routes/pairing.rs:35` | Consumes code, stores public key |
| GET | `/v1/pairing/devices` | `routes/pairing.rs:41` | Paired list |
| DELETE | `/v1/pairing/devices/{id}` | `routes/pairing.rs:47` | Unpair |
| GET/PUT/POST/DELETE | `/v1/account` | `daemon/src/channel/routes/account.rs:34-112` | Link/read/unlink account; GET refreshes entitlement |
| POST | `/v1/account/refresh` | `routes/account.rs:37` | Force entitlement refresh |
| POST | `/v1/account/sync/push` | `routes/account.rs:55` | Encrypted sync push |
| POST | `/v1/account/sync/pull` | `routes/account.rs:55` | Encrypted sync pull |
| POST | `/v1/account/sync` | `routes/account.rs:47` | Deliberate 404 pointing to push/pull |

Extension routes explicitly marked "not in C1 yet" in source: `/v1/setup/*`, `/v1/spend`, `/v1/providers/keys`, `/v1/housekeeping/routes`, `/v1/private/model`, `/v1/coding/*`, `/v1/push/*`, `/v1/pairing/*`, `/v1/account/*`, `/v1/skills*`, `/v1/policy/caps`, `/v1/brief`, `/v1/digest`, `/v1/triggers/*`, `/v1/proposals`. Only `/v1/daemon/*`, `/v1/runs*`, `/v1/approvals*`, `/v1/standing-rules*` are the base C1 surface.

Provider proxy (separate loopback listener, ephemeral port): `daemon/src/provider/proxy/server.rs:77-117`

| Method | Path | Handler | Notes |
| --- | --- | --- | --- |
| GET | `*/models` | `proxy/server.rs:78-86` | Stub: always returns empty `data: []` |
| POST | `*/chat/completions` | `proxy/server.rs:87-116` | Forwards only when an active ACP run is attributed |

Standalone services (not the daemon channel):
- `hutch-relay` (`relay/src/server.rs:44-62`): `GET /healthz`, `GET /readyz`, `GET /metrics`, `POST /v1/register`, `POST /v1/push/{sealed}`. APNs sending is implemented here (`relay/src/provider/apns.rs`).
- `hutch-accounts` (`accounts/src/handlers.rs:12-23`, `accounts/src/handlers_accounts.rs`): `GET /healthz`, `GET /` and `/checkout`, `GET /plans`, `POST /v1/accounts`, `POST /web/signup`, `GET /account`, `POST /web/checkout`, `POST /v1/accounts/{id}/checkout`, `POST /web/trial`, `POST /v1/accounts/{id}/trial`, `POST /v1/accounts/{id}/student/reverify`, `GET /v1/accounts/{id}/entitlement`, `POST /v1/accounts/{id}/devices`, `DELETE /v1/accounts/{id}/devices/{device_id}`, `GET /v1/accounts/{id}/referral`, `POST /v1/accounts/{id}/referrals/redeem`, `POST /v1/stripe/webhook`, `POST|GET /v1/sync/{id}`.

Desktop Tauri IPC (registered in `clients/desktop/src-tauri/src/main.rs:135-246`): `daemon_status`, `account_view`, `account_refresh`, `get_app_info`, `list_chats`, `get_chat`, `send_message`, `create_chat`, `list_assistants`, `get_assistant`, `list_activity`, `list_feed`, `list_files`, `get_file`, `export_file`, `choose_attachment`, `check_attachment`, `allow_attachment`, `open_hutch_folder`, `get_memory`, `list_routines`, `search`, `selftest_mode`, `selftest_data`, `selftest_report`, `shell_stage`, `shell_first_frame`, `brief_view`, `open_brief_source`, `daemon_start`, `daemon_stop`, `create_run`, `cancel_run`, `decide_approval`, `run_detail`, `list_runs`, `subscribe_run`, `unsubscribe_run`, `selftest_drop_run_stream`, `private_model_preview`, `private_model_options`, `private_create_run`, `private_approvals`, `selftest_marker`, `selftest_daemon_emit`, `selftest_resize_window`, `presence_snapshot`, `spend_view`, `caps_view`, `set_caps`, `settings_view`, `settings_save_key`, `settings_remove_key`, `settings_test_key`, `export_everything`, `delete_everything`, `pairing_list`, `pairing_start`, `pairing_remove`, `approvals_view`, `set_approval_settings`, `approval_decide`, `onboarding_*` (status/options/connect_own_key/connect_local/local_detect/local_size/local_download/download_status/workspace_default/choose_workspace/set_workspace/permissions/practice_start/practice_status/skip/engine_start/first_run/complete), `window_close_or_hide`, `app_quit_now`, `preferences_get`, `preferences_patch`, `shortcuts_get`, `shortcuts_save`, `shortcuts_reset`, `bot_create`, `bot_update`, `standing_rules_list`, `standing_rule_edit`, `standing_rule_revoke`, `skills_list`, `skill_get`, `skill_pass_gate`, `coding_diff_get`, `coding_diff_action`, `feed_instructions_get`, `feed_instructions_save`, `feed_version_restore`, `feed_mute_source`, `feed_dismiss`, `routine_create`, `routine_toggle`, `memory_save`, `memory_open`, `channels_list`, `channel_save`, `models_catalog`, `create_pasted_attachment`.

Mobile Tauri IPC (`clients/mobile/src-tauri/src/lib.rs:40-66`): `configure_bridge`, `pair_phone`, `register_push`, `registration_state`, `register_device`, `trigger_test_approval`, `decide`, `show_approval_notification`, `last_action_result`, `get_approval`, `decide_in_app`, `create_practice_approval`, `take_pending_approval`, `take_surface_route`, `shell_state`, `list_bots`, `list_runs`, `get_run_detail`, `send_message`, `cancel_run`, `daemon_status`, `watch_run`, `unwatch_run`, `unpair_phone`.

### 1.3 Background services

| Service | Spawn / loop | Behaviour / gap |
| --- | --- | --- |
| Channel HTTP server | `daemon/src/channel/server.rs:13-35` | Thread per connection; non-blocking accept poll 25 ms |
| Transcript hub tailer | `daemon/src/channel/hub.rs:94-132` | Polls transcript file every 25 ms; feeds SSE |
| Scheduler | `daemon/src/scheduler/runner.rs:29-40`; started by `serve.rs:53-55` | ~250 ms loop; bot cron, event triggers, watchers, digest, brief |
| Telegram worker | `daemon/src/channels/telegram.rs:29-53`; spawned `channels/mod.rs:59-66` | Long-poll; starts only if config enabled and credential resolves |
| Email worker | `daemon/src/channels/email.rs:25-50`; spawned `channels/mod.rs:67-75` | IMAP poll; starts only if config enabled and credentials resolve |
| Account refresh | `daemon/src/channel/mod.rs:240-272` | Every `account::REFRESH_INTERVAL_SECONDS`; only if account linked |
| Supervisor health thread | `daemon/src/supervisor/mod.rs:140` | Health-checks ACP engine |
| Provider proxy | `daemon/src/supervisor/mod.rs:330-351`; `provider/proxy/mod.rs` | Loopback ephemeral port; used by ZeroClaw config |
| Push delivery | `daemon/src/push/service.rs:220-241` | Spawns a thread per parked approval; FCM/relay delivery |
| Relay / Accounts | `relay/src/main.rs`, `accounts/src/main.rs` | Standalone binaries with 1-hour sleep main loops |
| Mobile surfaces/outbox | `clients/mobile/src-tauri/src/lib.rs:37-40` | Background surface poll and durable outbox dispatch |

### 1.4 Stubbed, broken, disconnected, or missing

1. **Desktop release cannot spawn the daemon or provider CLI (P0).** `daemon_service.rs:156-174` finds `HUTCH_DAEMON_BIN`, a sibling of the current exe, or `hutch-daemon` on PATH. The documented release build (`README.md:57`) builds only `hutch-desktop`; `target/release` has no `hutch-daemon`, and none is on PATH. `provider_catalog.rs:53` and `daemon_service.rs:39-51` therefore fail to spawn. `main.rs:331` logs only to stderr.
2. **Desktop practice onboarding falls back to the desktop executable (P1).** `practice.rs:229-244` looks for a sibling `hutch-practice-acp`; if absent it returns the current desktop binary as the "engine" source. The release command builds only `hutch-desktop`, so `hutch-practice-acp` is absent. `daemon/src/supervisor/install.rs:77-92` then runs `<copied desktop> --version`, but desktop `main.rs` has no `--version` handler and launches the app, blocking/hanging the probe.
3. **Desktop `start_channel` silently does nothing until `provider_configured` (P0).** `clients/desktop/src-tauri/src/main.rs:300-334`, gate at `:310-312`; `setup::provider_configured` (`setup.rs:112-125`) requires provider JSON, router, policy and `test_run_id`. No UI error is emitted when the gate fails.
4. **Desktop channel is started once at process startup only (P1).** Connecting a key later in Settings (`settings_providers.rs:57-92`) or completing onboarding does not call `service::ensure_service`/`start_channel`; `ensure_service` is only reached from `start_engine` (`service.rs:39-73,94-104`), called by onboarding engine start/first run (`onboarding.rs:165-171,189`). A key saved in Settings leaves the app unconnected until restart.
5. **Desktop silently falls back to local/static data (P0).** `commands_run.rs:21-40` uses `fallback` (`:230-257`) reading `state/supervisor.json` (`status.rs:53-93`) with `source:"file", channel:false`. `real_bots.rs:56-112` invents an implicit `default` main bot from disk, `real_chats.rs:117-159` always adds `main` plus `desktop/chats.json` local chats, `fetch_runs` returns empty (`:314-323`). The web shell does not gate screens on `daemon.channel`; `views/chat.js:42-60` only disables Restart when `channel === false`, with a misleading "stopped deliberately" detail when the service failed to spawn.
6. **No channel routes for several client actions (P1).** Missing daemon routes: provider key test/remove, notifications, export/delete everything, feed instructions, MCP server config, update check/apply, coding-run start (route exists but no client calls `POST /v1/coding/runs`), and channel/notification settings shared with desktop. Desktop implements some locally; TUI reports them as unavailable (`clients/tui/src/input/t5.rs:139-166,248,274`).
7. **TUI stubs/disconnected controls (P1/P2).** Feed `e`/`l`/`r`/`m` return "no ... route/store in this build" (`clients/tui/src/input/t5.rs:335-350`); routines create/pause are blocked (`:262-275`); provider screen is read-only (`:244-253`); settings rows for notifications/sync/export/delete/motion are unavailable (`:137-166`); coding diff panel still prints the S1.11 gap note (`clients/tui/src/work/diff.rs:7`) even though the daemon route exists (`daemon/src/channel/coding.rs:88-113`).
8. **TUI plan-key shortcut posts to the provider-key route (P2).** `begin_plan_key_setup` (`clients/tui/src/app/setup.rs:46-55`) positions the picker on `opencode-go`, but `dispatch_connect_provider_key` (`app/actions.rs:82-98`) sends `ConnectProviderKey`, which calls `/v1/setup/provider/key` (`api.rs:146-157`), not `/v1/setup/subscriptions/{id}/key`. Plan-key usage verification/record is skipped.
9. **Desktop plan-key/subscription wiring skips subscription route (P2).** Onboarding subscription buttons set the provider id and then call `connectOwnKey` (`clients/desktop/web/src/shell/views/onboarding.js:192-195`, `onboarding-bindings.js:65-88,206-213`), which runs `hutch-daemon setup connect-key` -> provider-key path (`provider_setup.rs:62-85`), not `/v1/setup/subscriptions/{id}/key`. Same keychain slot is used, but plan verification/record is skipped. ChatGPT sign-in has no GUI/TUI screen (daemon route only).
10. **Desktop hard-coded "not wired" surfaces (P2).** OpenRouter per-key reconciliation always inactive (`clients/desktop/src-tauri/src/commands_spend.rs:67-73`); update checks disabled (`web/src/shell/views/settings-general.js:72-79`); file share says not live (`web/src/shell/bindings.js:83`).
11. **Desktop `delete_everything` depends on spawning the daemon CLI (P2).** `settings_delete.rs:34-44` calls `provider_setup::options` -> `hutch-daemon setup options`; if the daemon binary is missing, deletion fails before deleting anything.
12. **Desktop account/pairing commands do not wait for the channel (P2).** `commands_account.rs:16-29` and `commands_pairing.rs:27-50` use `client(&state)` instead of `client_wait`; they fail during startup attach.
13. **Daemon direct push gaps (P3, documented/deferred).** iOS registration refused (`daemon/src/push/registry_file.rs:23`), non-Android direct delivery refused (`daemon/src/push/delivery.rs:63-68`). Relay APNs exists; daemon direct APNs does not.
14. **Provider proxy `/models` is an empty stub (P3).** `daemon/src/provider/proxy/server.rs:78-86`.
15. **Anthropic via ACP proxy fails closed (documented).** `daemon/src/provider/execute/proxy/mod.rs:137-151`; direct router runs work.
16. **`check_deps.py` scans `.worktrees/` (P2 tooling).** `scripts/check_deps.py:14` `SKIP_DIRS` lacks `.worktrees`, so stale worktree Cargo files add `tauri-plugin-notifications` and report 15 dependencies instead of the tracked 14.
17. **Desktop `onboarding_first_run` posts `bot_id: "hutch"` while daemon main bot is `default` (P2).** `clients/desktop/src-tauri/src/onboarding.rs:193`; `daemon/src/bots/config.rs:8` `MAIN_BOT_ID = "default"`. `daemon/src/channels/jobs.rs:132` also uses `"hutch"`. Router/config lookup for `"hutch"` finds no bot config, so persona/memory/skills and pinned bot choice are not applied to those runs. Clients alias `hutch` to `default` for display only (`real_chats.rs:360-371`, TUI `worker.rs:340`).
18. **Desktop onboarding never creates `bots/default.json` (P2).** Desktop setup only writes policy/marker (`setup.rs:147-173`, `onboarding.rs:97-105,207-227`); daemon `setup_state` considers `bot_configured` part of completion (`daemon/src/setup/state.rs:92-98`). TUI has a main-bot creation step; desktop does not.
19. **`HUTCH_KEYCHAIN_SERVICE` ignored by channel credential defaults (P3).** `daemon/src/channels/config.rs:9-10` and `clients/desktop/src-tauri/src/real_channels.rs:8-9` hardcode `keychain:hutch/...`; allowlist accepts `hutch` or configured service (`allowlist.rs:336-338`), so it works but is not isolated.
20. **Desktop `HUTCH_APP_DATA`/env vars missing from help (P3).** `paths.rs:4-7` honors `HUTCH_APP_DATA`; `main.rs:368-378` help omits it and omits `HUTCH_DAEMON_BIN`, `HUTCH_ZEROCLAW_BIN`, `HUTCH_KEYCHAIN_SERVICE`, `HUTCH_PROVIDER`, `HUTCH_MODEL`, `HUTCH_INITIAL_ROUTE`.

---

## 2. Desktop App (GUI) Demo Behavior

**Phase 3 status: completed (2026-12-22).** The demo/mock fallbacks in this
section are removed and the surface now reports explicit daemon connection
states:

- §2.1 items 1–3: the release build command, binary lookup and live
  `GET /v1/setup/options` catalog replace the missing-CLI path; provider setup
  key/local/check/remove and subscription login routes now run over the live
  daemon channel.
- §2.1 items 4–8: `daemon_view` reports `connecting` / `connected` /
  `disconnected` / `error` (never the on-disk status file), spawn/attach errors
  are emitted, a connection banner with Retry renders on every screen, the chat
  composer and engine panel show the real state, `HUTCH_DAEMON_URL` reads the
  app-data channel token when `HUTCH_CHANNEL_TOKEN` is unset, and the implicit
  local bot/activity/feed fallbacks are gone.
- §2.1 item 9 and §2.3 fixed items: `hutch-practice-acp` fails closed,
  `onboarding_first_run` uses `bots/default.json`, the main bot is created via
  `POST /v1/setup/bot`, keychain presence uses the shared file store, and
  `settings_delete` no longer spawns `hutch-daemon setup options`.
- Still open from §2.3 and not part of the connection/demo behaviour:
  OpenRouter per-key reconciliation is hard-coded inactive, update checks have
  no daemon route, and desktop `setup::status` remains desktop-local while the
  daemon's `setup_state` is authoritative for daemon completion.

### 2.1 Root-cause chain (why it looks like a demo and cannot connect)

1. **Documented desktop run does not produce a usable service.**
   - Root README: `README.md:54-58` runs `cargo run -p hutch-desktop --bin hutch-desktop --release`. Cargo builds only `hutch-desktop`, not the workspace member `hutch-daemon` (`Cargo.toml:3-14`) and not the package's second binary `hutch-practice-acp` (`clients/desktop/src-tauri/Cargo.toml:7-13`). `target/release` currently contains only `hutch-desktop`.
   - Desktop README: `clients/desktop/README.md:10-12` uses `cargo run -p hutch-desktop --release`, which fails immediately because the package has two binaries and no `default-run`; verified exit 101.
2. **Desktop cannot find `hutch-daemon`.** `clients/desktop/src-tauri/src/daemon_service.rs:156-174` checks `HUTCH_DAEMON_BIN`, a sibling `hutch-daemon`, then PATH. Neither exists in the documented release layout or on this machine (`which hutch-daemon` empty).
3. **Provider catalog and key connect also need `hutch-daemon`.** `provider_setup::connect_own_key` (`provider_setup.rs:38-55`) first calls `provider_catalog::hosted` (`:44`), which calls `provider_catalog::catalog` (`provider_catalog.rs:32-68`) -> `run_cli(["setup","options"])` (`provider_setup.rs:247-282`). Spawn failure produces `catalog_error` in onboarding (`views/onboarding.js:51-56`) and key connect fails before any key is stored. This is why key setup "fails" even though `secret-tool` works on this machine.
4. **`start_channel` error is swallowed.** `clients/desktop/src-tauri/src/main.rs:300-334` spawns the service in a background thread; a spawn failure only calls `eprintln!("hutch desktop: {error}")` at `:331`. Nothing updates `AppState.channel`, and no Tauri event/error is emitted.
5. **UI falls back to the on-disk status file.** `commands_run::daemon_view` (`commands_run.rs:21-40`) sees no channel -> `fallback(state, false)` (`:230-257`) -> `status::read_status` (`status.rs:53-93`) reads `state/supervisor.json`. If the file is missing it reports `stopped` ("engine has not reported state yet"); if stale it reports the last recorded state. It sets `source:"file", channel:false`. The web shell (`main.js:293-327`, `daemon-dom.js:11-38`) renders this as a normal engine state.
6. **The shell still renders plausible local content.** With no channel:
   - `real_bots::raw_bots` falls back to `disk_bots` (`real_bots.rs:56-64`), which injects an implicit `default` assistant named "Hutch" (`:66-112`).
   - `real_chats::list_chats` always returns `main` plus any `desktop/chats.json` local chats (`real_chats.rs:117-159`); `fetch_runs` returns `[]` (`:314-323`).
   - `real_activity` reports "All caught up" with no groups (`real_activity.rs:11-54`); `real_feed` renders empty/first-run copy (`real_feed.rs:45-73`); `real_rules` errors "engine not connected".
   - On this machine, `~/.local/share/hutch/desktop/chats.json` has two `local-*` "New chat" rows created 2026-12-22 12:23, right after `target/release/hutch-desktop` was built at 12:20, matching this failure mode.
7. **Recovery is blocked in the UI.** When `daemon.channel === false`, `clients/desktop/web/src/shell/views/chat.js:53-55` disables the Restart button, and the fallback does not include the live-service-unreachable detail (only appended when `connected` is true, `commands_run.rs:242-254`). The user sees a stopped engine with Restart disabled.
8. **If `HUTCH_DAEMON_URL` is set alone, attach fails silently.** `main.rs:302-305` defaults `HUTCH_CHANNEL_TOKEN` to `""`; the daemon returns 401 (`server.rs:59-66`). `attach_client` retries for 5 s then only logs to stderr (`main.rs:352-355`).
9. **Practice onboarding is broken in the release layout.** See §1.4 item 2: missing sibling `hutch-practice-acp` causes `practice.rs:229-244` to return the desktop executable, and `install.rs:77-92` probes it with `--version`, which desktop `main.rs` does not handle.

### 2.2 Explicitly ruled out

- **Port/socket mismatch is not the cause on the spawn path.** Desktop spawns `serve --port 0` and parses the listening JSON (`daemon_service.rs:87-95,115-147`; `serve.rs:33,56`); token is passed in `HUTCH_CHANNEL_TOKEN` (`daemon_service.rs:41,94`) and daemon resolves the same env var (`token.rs:13-17`). `DaemonClient::address` parses `127.0.0.1:port` correctly (`channel.rs:191-208`).
- **CORS is not the cause.** The webview never fetches the daemon directly; it calls `window.__TAURI__.core.invoke` (`clients/desktop/web/src/shell/state.js:5-15`), and Rust `DaemonClient` opens raw TCP with the bearer header (`channel.rs:139-173`). The daemon has no CORS/`OPTIONS` handling (`http.rs:180-203`), which would matter only for a browser fetch client. Tauri config has `withGlobalTauri: true`, CSP null, capability `core:default` (`clients/desktop/src-tauri/tauri.conf.json`, `capabilities/default.json`).
- **No hardcoded mock/fixture data remains in runtime web source.** Selftests assert fixture leakage is gone and grep found no runtime fixture arrays; the "demo" feel comes from the implicit/local fallback above, not from mock fixtures.
- **Token mismatch with `secret-tool` is not the cause here.** On this machine `secret-tool` exists, D-Bus/keyring are up, and `secret-tool lookup service hutch provider openrouter` exits 0.

### 2.3 Other desktop defects observed

- `provider_reconciliation` is hard-coded inactive (`commands_spend.rs:67-73`) even though `/v1/providers/keys` exists.
- Update checks are disabled in UI (`views/settings-general.js:72-79`); no daemon channel route for update check/apply.
- `settings_delete` requires spawning `hutch-daemon setup options` (`settings_delete.rs:34-44`), so it fails when the daemon binary is missing.
- `onboarding_first_run` uses `bot_id: "hutch"` instead of `default` (`onboarding.rs:193`); daemon has no `hutch` alias.
- Desktop `setup::status` (`setup.rs:77-110`) and daemon `setup::state::setup_state` (`daemon/src/setup/state.rs:78-118`) disagree on what "complete" means (daemon requires a configured main bot; desktop does not).
- Desktop `provider_setup::summary` (`provider_setup.rs:10-36`) requires `keychain::exists`, which always returns false on non-Linux (`keychain.rs:19-20`).

---

## 3. API Keys, Logins & Agent Auth

### 3.1 Where credentials live and how they are referenced

| Secret | Reference / storage | Writer | Reader |
| --- | --- | --- | --- |
| Hosted provider API key | `keychain:<service>/<provider>` (default `keychain:hutch/<provider>`) or `env:<NAME>` if hand-edited | `setup::provider::connect_hosted` (`daemon/src/setup/provider.rs:57-112`), via `SystemCredentials` | `metadata::resolve_secret` (`daemon/src/provider/metadata/mod.rs:113`), `Router::secret_for` (`execute/mod.rs:234-248`) |
| Per-bot provisioning key | `keychain:<service>/<provider>/<bot>` | `daemon/src/provider/provision.rs:47-48` | `Router::secret_for` (`execute/mod.rs:239-245`) |
| Plan key (OpenCode Go, Command Code) | `keychain:<service>/<id>` (same keychain slot family as provider key) | `subscription/plan_key.rs:62-63,130-138` | `plan_key::status` / `stored_key` (`plan_key.rs:90-100,170-178`) |
| ChatGPT OAuth tokens | one JSON secret at `keychain:<service>/chatgpt` | `subscription/store.rs:72` | `subscription/store.rs:64` |
| FCM service account | `HUTCH_FCM_CREDENTIAL` (reference) default `env:HUTCH_FCM_SERVICE_ACCOUNT` | read-only from env/keychain (`push/mod.rs:53-60`, `push/fcm.rs:62`) | FCM sender |
| Telegram/email channel creds | `keychain:<service>/telegram[/slot]`, `keychain:<service>/email[/slot]` (defaults hardcode `hutch`) | desktop `real_channels.rs:115-199` or `hutch-daemon channel` CLI | daemon channel workers (`channels/config.rs`, `channels/mod.rs:29-57`) |
| Local model auth | `env:HUTCH_LOCAL_AUTH_NONE` (`setup/catalog.rs:85-87`), method `none` | setup local | router no secret |

Provider records (`<app-data>/providers/<id>.json`) keep only `provider.auth.credential_ref`; `router.json` pins provider/model per bot; `desktop/onboarding.json` stores the marker (`provider`, `model`, `test_run_id`, `connected_at`, `workspace`, `completed_at`). No secret material is written to these files.

### 3.2 Connect, validation and test flow

1. **Hosted API key (daemon):** `setup connect-key` reads the key from stdin only (`daemon/src/cli/setup.rs:56-98`; `--key` is refused). `connect_hosted` validates non-empty, <=4096 chars, no whitespace/control (`setup/provider.rs:242-266`), chooses model (named or live directory default), reads the previous key for rollback, stores via `credentials.provider_key_store` (`:73-75`), fetches live provider models/metadata with the key, upserts router (`:128`), runs one real `connection_test` through `Router` with a probe policy (`setup/router.rs:81-102`), restores the old key on failure (`setup/provider.rs:87-90`), and only then writes the shared marker (`:92-101`, `setup/router.rs:123-142`).
2. **Hosted API key (channel route):** `POST /v1/setup/provider/key` does the same in-process (`daemon/src/channel/setup.rs:82-134`), key travels in the token-gated loopback JSON body.
3. **Local model:** `POST /v1/setup/provider/local` (`channel/setup.rs:136-188`) or desktop `connect_local` (`provider_setup.rs:87-122`) probes the local server, fetches a provider record (`--auth-method none`), writes router, runs a test call, writes marker. Local API base must be loopback HTTP (`setup/catalog.rs:89-122`).
4. **Plan key:** `POST /v1/setup/subscriptions/{id}/key` (`channel/subscription.rs:136-174`) validates the key against the plan (`plan_key::verify`: OpenCode Go checks `GET /v1/usage`; both list models), runs `connect_hosted`, then keeps the plan key/record (`plan_key::keep`). Failures never replace a working key.
5. **ChatGPT sign-in:** `POST /v1/setup/subscriptions/chatgpt/sign-in` starts PKCE S256 + state + nonce against `auth.openai.com`, binds `127.0.0.1:1455` or a free port, validates callback state, exchanges code, verifies RS256 ID token against JWKS/issuer/audience/expiry/nonce/sub (`subscription/signin.rs`, `config.rs:21,177`), then stores tokens in the keychain. No client UI exposes sign-in (only status).
6. **Channel creds:** desktop saves secrets with `secret-tool` directly (`clients/desktop/src-tauri/src/keychain.rs:78-126`, called from `real_channels.rs:131-133,170-173`) and writes `channels/config.json`; daemon workers resolve through `SystemCredentials` (`channels/mod.rs:29-57`).
7. **Validation controls that work:** allowlisted secret operations and slot-family validation (`daemon/src/provider/credentials/allowlist.rs`); references cannot read arbitrary keychain slots; errors redact keys (`setup/provider.rs:349-356`, `provider_setup.rs:293-298`); `Idempotency-Key` on mutating routes.

### 3.3 How credentials reach the agent runtime

- The daemon renders ZeroClaw `config.toml` with `[providers.models.custom.hutch_proxy] uri = "http://127.0.0.1:<proxy-port>/v1"` and no credential in the file (`daemon/src/provider/zeroclaw.rs:20-53,115-136`; `supervisor/runtime/config.rs:6-27`).
- ZeroClaw's provider calls go to the daemon's loopback proxy. The proxy resolves the secret per request (`provider/execute/mod.rs:234-248`) via `CredentialStore`, attaches provider auth headers (`proxy/attempt.rs:73-97` via `metadata::auth_headers`), and scrubs secrets from request/error paths.
- Desktop and TUI pass **no provider key env var** to ZeroClaw. They only set `ZEROCLAW_providers__models__{family}__{alias}__max_tokens=4096` (`clients/desktop/src-tauri/src/platform.rs:210-241`; `clients/tui/src/service.rs:201-224`). Note: the rendered config uses family `custom` / alias `hutch_proxy`, while this env var is named for the real provider family/id, so the override appears not to target the rendered section (config already sets `max_tokens = 4096`).
- Anthropic routes through the ACP proxy fail closed (`provider/execute/proxy/mod.rs:137-151`); direct router runs support Anthropic messages.
- The proxy `/v1/models` response is an empty list (`provider/proxy/server.rs:78-86`); ZeroClaw is configured with an explicit model so this does not block runs, but model discovery through the proxy is absent.

### 3.4 Why key/login setup currently fails

1. **Desktop cannot reach the setup code path (P0).** Missing `hutch-daemon` binary means `provider_catalog::catalog` and `setup connect-key` fail; onboarding shows `catalog_error`, and connect-key fails before keychain access (§2.1 items 1-3).
2. **Keychain is Linux `secret-tool` only (P0 for macOS/Windows and headless Linux).** `daemon/src/provider/credentials/backend.rs:78-189` shells out to `secret-tool` for lookup/store/clear/present; no macOS Keychain or Windows Credential Manager backend. Desktop duplicates the same dependency and explicitly refuses non-Linux (`clients/desktop/src-tauri/src/keychain.rs:19-20,44-49,84-88`). On a Linux host without `secret-tool`/D-Bus Secret Service, `connect_hosted` returns 502 `keychain_unavailable` (`setup/provider.rs:73-75`), and plan-key/ChatGPT storage fails the same way (`plan_key.rs:131-134`, `signin.rs:252`). This prerequisite is undocumented.
3. **Desktop status lies off Linux.** `provider_setup::summary` (`provider_setup.rs:10-36`) and `settings_providers_store::key_fields` (`settings_providers_store.rs:50-70`) call desktop `keychain::exists`, which is hard-false on non-Linux, so `connected`/`key_present` are false even when a provider record exists.
4. **Desktop Settings save does not start the daemon (P1).** After a successful `settings_save_key`, `state.channel` stays None if the app started before a provider was configured; restart is required.
5. **Plan login is not wired to the subscription route in GUI/TUI (P2).** TUI `b` and desktop onboarding subscription buttons go through provider-key connect, not `POST /v1/setup/subscriptions/{id}/key`; plan verification/usage/record is skipped. ChatGPT sign-in has no GUI/TUI button at all (daemon route exists; `docs/subscriptions/README.md:106-111` says the sign-in screen is not in the slice).
6. **Environment-reference fallback is supported but undiscoverable (P2).** The credential seam accepts `env:<NAME>` for provider keys (`backend.rs:29-49`, `allowlist.rs:280-285`), but setup always writes `keychain:<service>/<provider>` (`setup/catalog.rs:76-83`), and no doc explains how to use `env:` as a workaround.
7. **Onboarding first-run loses bot config/memory (P2).** `onboarding.rs:193` sends `bot_id: "hutch"`; daemon's main bot id is `default` (`bots/config.rs:8`), so `load_optional("hutch")` is None and persona/memory/skills/pinned bot choice are not applied. `channels/jobs.rs:132` has the same issue for Telegram/email-started runs.
8. **Channel credential references ignore `HUTCH_KEYCHAIN_SERVICE` (P3).** Defaults in `channels/config.rs:9-10` and `real_channels.rs:8-9` are fixed to `hutch`, so isolation via the env var is incomplete.
9. **Deleting everything depends on the daemon binary (P2).** `settings_delete.rs:34-44` spawns `hutch-daemon setup options` to enumerate provider key refs; without the binary, delete fails before removing files/keys.
10. **Keychain present check can report false negatives.** `secret-tool lookup` returns nonzero if the keyring is locked/unavailable; `keychain_present` (`backend.rs:181-189`) and desktop `exists` (`keychain.rs:14-40`) both collapse that into `false` with no distinction from "not stored".

---

## 4. Documentation Drift

**Phase 4 status: completed (2026-12-22).** Every documentation drift
item in this section is resolved or verified against the current code; the
status column records the disposition.

| Doc location | Claim | Reality / code | Fix | Status |
| --- | --- | --- | --- | --- |
| `README.md:54-58` | Desktop: `cargo run -p hutch-desktop --bin hutch-desktop --release` is enough | Builds only `hutch-desktop`; desktop needs sibling `hutch-daemon` (`daemon_service.rs:156-174`), `hutch-practice-acp` for onboarding practice (`practice.rs:229-244`), and an installed ZeroClaw pin (`service.rs:23-29`) | Add daemon + practice build and `hutch-daemon install --source PATH` steps, or provide a wrapper script/default-run | Done (Phase 4) |
| `clients/desktop/README.md:10-12` | `cargo run -p hutch-desktop --release` | Fails with "could not determine which binary to run" (two bins, no `default-run`) | Use `--bin hutch-desktop` and document prerequisites | Done (Phase 4) |
| `clients/desktop/README.md:60-69` | Shell reads live daemon channel; no fixture/seed left | True for fixtures, but without a channel it renders implicit local bot/chats (`real_bots.rs:56-112`, `real_chats.rs:117-159`) and silently disables Restart | Document fallback behavior and make it explicit in UI; or gate screens on `channel` | Done (Phase 4) |
| `README.md:60-65`, `clients/tui/README.md:7-14` | TUI run command / attach envs | Root README correctly says build daemon first; TUI README omits it. Both omit `hutch-daemon install --source PATH` (ZeroClaw pin) and `HUTCH_DAEMON_BIN`/`HUTCH_ZEROCLAW_BIN` | Add the daemon build, ZeroClaw install and binary env vars | Done (Phase 4) |
| `clients/tui/README.md:21-24` | "Provider and workspace writes have no channel route yet, so steps 2 and 3 say so" | Routes exist: `/v1/setup/provider/key`, `/v1/setup/provider/local`, `/v1/setup/workspace`, `/v1/setup/bot` (`channel/setup.rs:27-50`); TUI calls them (`api.rs:146-189`) and renders inputs (`ui/first_run/steps.rs`, `input/first_run.rs`) | Rewrite the T1 screen description | Done (Phase 4) |
| `clients/tui/README.md:51-53` | "S1.11's diff artifact is not on this build" | Daemon route exists (`channel/coding.rs:88-113`) and desktop uses it (`real_rules.rs:135-137`); only TUI hasn't wired it (`work/diff.rs:7`) | State TUI gap accurately, or wire TUI to the route | Done (Phase 4) |
| `clients/tui/README.md:77-82` | Runtime screens draw only live records; no fixture/demo data | True for fixtures, but TUI has many explicit "blocked/no route" stubs (`input/t5.rs:137-166,248,274,335-350`) | List the stubs or implement them | Done (Phase 4) |
| `docs/tui/TUI-KEYBOARD-AND-INTERACTION.md:97-103,202` | Feed `e` edit instructions, `l` plan-and-estimate, `r` remind, `m` manage stopped-showing work | Code returns `blocked: ... no ... route/store in this build` for all four (`input/t5.rs:335-350`) | Align the key map with shipped behavior | Done (Phase 4) |
| `daemon/README.md:16-18` | CLI commands are `install`, `probe`, `update`, `status`, `logs`, `version` | `daemon/src/main.rs:17-48` also has `serve`, `runs`, `run`, `rollups`, `replay`, `policy`, `proposals`, `provider`, `bot`, `setup`, `memory`, `handoff`, `channel`, `skills`, `mcp`, `websearch`, `help` | Update the command list (or point to `hutch-daemon help`) | Done (Phase 4) |
| `daemon/README.md:203-209` | `X-Hutch-Client: android` maps to `decided_by: "phone"` | Header alone is refused `403 phone_signature_required`; Ed25519 signature headers required (`routes/approvals_origin.rs:35-88`); later `daemon/README.md:254-256` says the new rule | Delete/update the stale paragraph | Done (Phase 4) |
| `daemon/README.md:213-215` | APNs sending deferred until a Mac | Relay APNs is implemented (`relay/src/provider/apns.rs`, `relay/README.md`); daemon direct APNs is still deferred (`push/delivery.rs:63-68`) | Distinguish daemon-direct vs relay APNs | Done (Phase 4) |
| `daemon/README.md:591` | Relay routes live in `src/channel/routes/relay.rs` | Actual path `daemon/src/channel/routes/push/relay.rs` | Fix path | Done (Phase 4) |
| `daemon/README.md:20-23` and README runbooks | App-data defaults to `~/.local/share/hutch`; `HUTCH_APP_DATA` overrides | Also honors `XDG_DATA_HOME` (`supervisor/paths.rs:52-57`; desktop `paths.rs:19-21`; TUI `service.rs:368-372`); `serve` default port 8787, token file `state/channel-token` not documented | Document XDG, default port and token source | Done (Phase 4) |
| `clients/mobile/README.md:85-90` | `hutch-daemon serve --port 8787`, adb reverse, `HUTCH_FCM_CREDENTIAL` | Engine needs `hutch-daemon install --source PATH`; phone needs the channel token from `HUTCH_CHANNEL_TOKEN` or `<app-data>/state/channel-token`; default FCM env is `HUTCH_FCM_SERVICE_ACCOUNT` (`push/mod.rs:53-60`) | Add install, token retrieval and default env var | Done (Phase 4) |
| `clients/README.md:16-18` | Generated tokens live under `clients/desktop/src/tokens/` | Actual path `clients/desktop/web/src/tokens/` | Fix path | Done (Phase 4) |
| `clients/README.md:20-29` | Mobile is the S3.1 proof test screen using `tauri-plugin-notifications`; shell/pairing/approval inbox stay in S3.2/S3.4/S3.5 | S3.2 pairing, S3.3 secure storage, S3.4 shell exist (`clients/mobile/README.md`); `tauri-plugin-notifications` was removed (`docs/dependencies.md:32`, `clients/mobile/S3.1b-STATE-BACK.md:75`); only S3.5 in-app approval surface may remain | Rewrite the mobile summary | Done (Phase 4) |
| `clients/README.md:3-4` and `README.md:38` | Clients speak only the versioned C1 client API | Desktop/TUI/mobile call many extension routes (`/v1/setup*`, `/v1/spend`, `/v1/policy/caps`, `/v1/providers/keys`, `/v1/private/model`, `/v1/coding/*`, `/v1/account/*`, `/v1/pairing/*`, `/v1/push/*`, `/v1/skills*`, `/v1/brief`, `/v1/digest`, `/v1/proposals`, `/v1/housekeeping/routes`) | Say "C1 plus named extension routes" and list them | Done (Phase 4) |
| `docs/providers/README.md:4-7,79-81` | Route and list claims | Routes match; `hutch-daemon setup options` prerequisite (daemon binary) not stated; `docs/providers/README.md:82-83` says none were connected live, but local `providers/*.json` and onboarding marker show openrouter/opencode-go/commandcode connects on 2026-12-17 | Add prerequisite and refresh the "not connected live" note | Done (Phase 4) |
| `docs/providers/README.md:70-72`, `docs/subscriptions/README.md:106-111` | Plan keys connect via `POST /v1/setup/subscriptions/{id}/key`; desktop/TUI reach plan keys | Desktop/TUI send plan keys through `/v1/setup/provider/key` / `setup connect-key` (`actions.rs:82-98`, `onboarding-bindings.js:65-88`), skipping `plan_key::verify/keep` | Wire clients to the subscription key route or document the behavior | Done (Phase 4) |
| `docs/dependencies.md:32,69` | `tauri-plugin-notifications` removed; declared total is 14 | Tracked workspace has 14, but `scripts/check_deps.py:14` scans `.worktrees/`, where old Cargo files still declare it, reporting 15 | Add `.worktrees` to `SKIP_DIRS` (and document ignored dirs) | Done (Phase 4) |
| `clients/desktop/src-tauri/src/main.rs:368-378` | Desktop `--help` lists `--app-data`, `--status-json`, `--search-json`, `--selftest`, and channel envs | Omits `HUTCH_APP_DATA` (supported at `paths.rs:4-7`), `HUTCH_DAEMON_BIN`, `HUTCH_ZEROCLAW_BIN`, `HUTCH_KEYCHAIN_SERVICE`, `HUTCH_PROVIDER`, `HUTCH_MODEL`, `HUTCH_INITIAL_ROUTE` | Complete help/env docs | Done (Phase 4) |
| `README.md:49-52` and `clients/desktop/README.md:1-4` | "You need a Rust toolchain" | Also needs `secret-tool` + Secret Service on Linux, `curl`, `openssl`, a pinned ZeroClaw binary (`hutch-daemon install --source PATH`), and for desktop `hutch-daemon`/`hutch-practice-acp` built or on PATH | Add a Prerequisites section | Done (Phase 4) |
| `docs/subscriptions/README.md:48-55` | Callback port 1455; tokens at `keychain:<service>/chatgpt` | Matches `subscription/config.rs:21-28,177` | No change | Verified (no change) |

Ports and env vars checked and found consistent where documented: daemon default `8787` (`serve.rs:33`), relay example `8788` (`relay/README.md`), accounts config `listen`, `HUTCH_KEYCHAIN_SERVICE` (`setup/catalog.rs:63-74`), `HUTCH_FCM_CREDENTIAL` default `env:HUTCH_FCM_SERVICE_ACCOUNT` (`push/mod.rs:53-60`), `HUTCH_DAEMON_URL`/`HUTCH_CHANNEL_TOKEN` (`main.rs:302-305`, `tui/service.rs:42-44`), `HUTCH_APP_DATA` (`paths.rs:4-7`, `tui/service.rs:358-361`), `HUTCH_RELAY_*` (`relay/src/config.rs`), `HUTCH_ACCOUNTS_CONFIG` (`accounts/src/main.rs:32-38`).

---

## 5. Prioritized Fix Checklist

### P0 — makes the product actually connect and store keys

- [x] Make the documented desktop run build/find the daemon: added `default-run`, `--bin`, build steps in README/desktop README, and `find_binary_named()` searches beside the exe and workspace `target/{release,debug}` plus `HUTCH_DAEMON_BIN` (`clients/desktop/src-tauri/src/daemon_service.rs`).
- [x] Surface daemon spawn/attach failures in the desktop UI: `AppState.service_error` is set on launch/spawn/attach failures, emitted in `daemon-status`, rendered as the unreachable detail, and Restart now retries `ensure_service` (`main.rs`, `service.rs`, `commands_run.rs`, `views/chat.js`).
- [x] Start/re-attach the daemon when a provider is configured after launch: `settings_save_key` and `daemon_start` call `ensure_service`, which records errors in `service_error` (`commands_settings.rs`, `commands_run.rs`, `service.rs`).
- [x] Replace the Linux-only `secret-tool` backend with a cross-platform credential seam: `secret-tool` when available, plus a permissioned `<app-data>/secrets/credentials.json` fallback (0700/0600) in daemon and desktop; `HUTCH_CREDENTIAL_STORE=file` forces it on headless hosts and `exists()` checks both.
- [x] Fix desktop onboarding first run: `onboarding_first_run` sends `bot_id: "default"`, desktop `ensure_main_bot` writes `bots/default.json` before the first run/completion, and channel jobs use `MAIN_BOT_ID`.
- [x] Fix release practice onboarding: `practice_source()` searches beside the exe and workspace `target/{release,debug}` via `find_binary_named` and fails closed with the rebuild command instead of returning the desktop executable; README builds all bins.

### P1 — remove silent fallbacks and broken client paths

- [ ] Gate desktop screens on `daemon.channel` (or show an explicit "service not connected / failed to start" state) instead of rendering implicit bot/local chat content as if live (`real_bots.rs:56-112`, `real_chats.rs:117-159`, `screens.js`, `views/chat.js`).
- [ ] Wire TUI coding diff to `GET /v1/coding/runs/{id}/diff` and remove the stale S1.11 gap note (`clients/tui/src/work/diff.rs:7`, `clients/tui/src/api_work.rs`, `ui/coding.rs`).
- [x] Route plan-key connects through the plan check: TUI `b`/plan providers post `/v1/setup/subscriptions/{id}/key`; daemon `setup connect-key` (used by desktop onboarding) detects plan ids, runs `plan_key::verify/keep` and records the subscription; ChatGPT sign-in stays daemon-only.
- [ ] Add or explicitly disable missing channel-backed actions: provider test/remove/add, notifications, export/delete, feed instructions, updates, MCP config; update TUI notices/docs to match (`clients/tui/src/input/t5.rs:137-166,244-275,335-350`, `commands_spend.rs:67-73`, `views/settings-general.js:72-79`, `bindings.js:83`).
- [x] Fix `scripts/check_deps.py` and `scripts/check_limits.py` to skip `.worktrees/`; dependency total stays 14.
- [x] Correct the highest-impact docs: desktop/TUI run commands and prerequisites (`README.md:54-65`, `clients/desktop/README.md:10-12`, `clients/tui/README.md:7-24`), TUI diff/first-run text, daemon CLI list and phone-origin paragraph (`daemon/README.md:16-18,203-215,591`), feed key map (`docs/tui/TUI-KEYBOARD-AND-INTERACTION.md:97-103,202`), mobile runbook (`clients/mobile/README.md:85-90`), clients overview (`clients/README.md:3-4,16-29`).
- [x] Add a Prerequisites section listing `secret-tool`/Secret Service, `curl`, `openssl`, pinned ZeroClaw install (`hutch-daemon install --source PATH`), and all env vars (`HUTCH_APP_DATA`, `HUTCH_DAEMON_BIN`, `HUTCH_ZEROCLAW_BIN`, `HUTCH_KEYCHAIN_SERVICE`, `HUTCH_DAEMON_URL`, `HUTCH_CHANNEL_TOKEN`, `HUTCH_NO_DAEMON_SPAWN`, `HUTCH_PROVIDER`, `HUTCH_MODEL`, `HUTCH_FCM_CREDENTIAL`, `HUTCH_FCM_SERVICE_ACCOUNT`, `HUTCH_DEFAULT_WORKSPACE`, `HUTCH_RELAY_*`, `HUTCH_ACCOUNTS_CONFIG`).
- [x] Fix `settings_delete` to enumerate provider refs from provider files and the setup marker without spawning the daemon CLI (`settings_delete.rs`).
- [x] Make desktop `commands_account`/`commands_pairing` use `client_wait`.

### P2 — correctness and consistency

- [ ] Fix the `ZEROCLAW_providers__models__...__max_tokens` env name mismatch (or drop it) so it targets the rendered `custom.hutch_proxy` section (`platform.rs:210-241`, `tui/service.rs:201-224`, `provider/zeroclaw.rs:115-136`).
- [ ] Use `HUTCH_KEYCHAIN_SERVICE` for default channel credential refs (`channels/config.rs:9-10`, `real_channels.rs:8-9`).
- [x] Document `env:<NAME>` provider credentials and the `HUTCH_CREDENTIAL_STORE=file` headless fallback in `docs/providers/README.md` and `README.md`.
- [ ] Fix desktop `provider_setup::summary` and settings key presence to use the same credential seam as the daemon (`provider_setup.rs:10-36`, `settings_providers_store.rs:50-70`).
- [ ] Add regression tests: daemon spawn failure surfaces in `daemon_view`; release binary lookup; onboarding `bot_id`; plan-key subscription route; keychain-unavailable error; practice source missing; TUI diff route.
- [x] Implement the provider proxy `/v1/models` route from configured provider records/router order (`daemon/src/provider/execute/mod.rs:models_json`, `provider/proxy/server.rs`) and test it (`daemon/tests/provider_router.rs`).
- [ ] Track remaining known gaps explicitly: daemon direct iOS/APNs push (`registry_file.rs:23`, `delivery.rs:63-68`), no coding-run start in clients, desktop update channel route, feed TUI actions, TUI settings stubs.

### P3 — polish / future

- [x] Add `--help`/README env var inventory for desktop and TUI.
- [ ] Decide whether the desktop webview should ever call the daemon over HTTP directly; if not, keep the Rust `DaemonClient` path and document that CORS/OPTIONS are intentionally absent. If yes, add explicit loopback CORS/`OPTIONS` handling in `daemon/src/channel/http.rs`.
- [x] Add an unauthenticated `GET /healthz` liveness route (`daemon/src/channel/server.rs`) and test it (`daemon/tests/channel.rs`); `/v1/daemon/status` remains token-gated.
- [x] Update `daemon/README.md` relay path and APNs wording; update `docs/providers/README.md` live-connect note.

---

## 6. Phase 1 & Phase 2 Completion Summary (2026-12-22)

### Phase 1 — Daemon surface and core services (fixed and verified)

- **Lifecycle and health:** `GET /healthz` is public and returns
  `{"status":"ok","service":"hutch-daemon","version":"..."}`; `/v1/daemon/status`
  stays bearer-token gated. `POST /v1/daemon/shutdown` returns structured `502
  stop_failed` on engine-stop errors instead of reporting success, channel accept
  failures stop the channel cleanly, `Channel::wait` signals workers, and all
  response writes log write failures instead of silently dropping them
  (`daemon/src/channel/server.rs`, `routes.rs`, `mod.rs`).
- **No stub proxy model list:** the provider proxy's `GET /v1/models` now builds
  the OpenAI-compatible list from `router.json` provider order and provider
  records (`Router::models_json`), returning `502` with the structured error when
  config is unavailable instead of a fake empty array.
- **Startup/shutdown and tooling:** workspace checks skip `.worktrees/`; the
  desktop shell records daemon launch/spawn/attach failures in `daemon-status`
  (`service_error`), retries spawn from Restart, and finds `hutch-daemon` /
  `hutch-practice-acp` in the workspace target directory or fails closed.
- **Verified:** `cargo test -p hutch-daemon` (all unit/integration tests green),
  plus local boot probe: `hutch-daemon serve --app-data <tmp> --port 0` printed
  its listening line, `GET /healthz` returned `{"status":"ok","service":
  "hutch-daemon","version":"0.1.0"}`, unauthenticated `GET /v1/daemon/status`
  returned `401`, token-auth status returned the supervisor view,
  `POST /v1/daemon/shutdown` returned `{"stopped":true}` and the process exited
  cleanly with empty stderr.

### Phase 2 — API keys, logins and agent provider auth (fixed and verified)

- **Credential storage:** daemon and desktop share a cross-platform seam: Linux
  `secret-tool` when available and a permissioned `<app-data>/secrets/credentials.json`
  fallback (0700 folder, 0600 file), forceable with `HUTCH_CREDENTIAL_STORE=file`.
  Secrets stay out of provider records, transcripts, logs and error messages;
  `exists()`/`present()` check both stores. Pending removal of a stored key also
  clears stale fallback entries.
- **Key/login API surface:** added `POST /v1/setup/provider/check` (live
  metadata validation, optional `test: true` chat probe) and `DELETE
  /v1/setup/provider/key` (removes hosted, plan or sign-in slot and clears the
  connected marker), plus CLI `setup check-key` and `setup remove-key`;
  `setup connect-key` and `POST /v1/setup/provider/key` now run plan checks and
  record OpenCode Go / Command Code subscriptions. TUI `b`/plan providers use
  `/v1/setup/subscriptions/{id}/key`, and the Providers screen tests (`t`) and
  removes (`x`) keys through the daemon. Desktop Settings saves call
  `ensure_service`; desktop key management falls back to the shared permissioned
  file and `settings_delete` no longer needs the daemon CLI.
- **Agent auth wiring:** stored keys still resolve per request in the router and
  loopback proxy. A missing credential now fails direct and proxied agent runs
  with `provider_auth_missing: no usable API key for provider ...` naming the
  provider and the exact `hutch-daemon setup connect-key --provider <id>` /
  `POST /v1/setup/provider/key` action; direct router runs write a terminal
  failed run record instead of leaving an open run.
- **Verified:** new tests cover file-store round-trip and 0600/0700 permissions,
  check/remove routes with real file secrets, missing-key actionable failure and
  terminal run state, desktop keychain file round-trip, provider key connects
  and plan-key verification/keep/disconnect, and TUI provider key actions;
  `cargo test -p hutch-daemon` (all suites), `cargo test -p hutch-tui`,
  `cargo test -p hutch-desktop` (50 unit tests), and the full gate
  `./scripts/check.sh` printed `ALL CHECKS PASSED` (format, clippy
  `--workspace --all-targets -D warnings`, check, workspace tests, size limits,
  dependency manifest 14, performance harness).

### Known remaining items (not claimed)

- TUI still has separate display-only fallbacks when the channel is down;
  remaining desktop/TUI stubs are listed in Section 1.4 / §2.3 (TUI diff
  route, notifications/export/update routes, OpenRouter per-key
  reconciliation, daemon direct APNs, channel `HUTCH_KEYCHAIN_SERVICE`
  defaults, desktop env inventory in `--help`). Desktop GUI now has explicit
  connection states and a ChatGPT sign-in/sign-out surface.

---

## 7. Phase 3 Completion Summary — Desktop GUI wired to the live daemon (2026-12-22)

- **No demo fallback:** `commands_run::daemon_view` returns only a live channel
  view or an explicit `connecting` / `disconnected` / `error` state;
  `status::read_status` remains the diagnostic `--status-json` adapter only.
  A connection banner with Retry renders globally, the sidebar badge reports the
  connection state, and chat/first-run composers stay disabled while the daemon
  is down. `real_bots::raw_bots` no longer falls back to disk when the live
  `/v1/bots` read fails and never invents an implicit main assistant; Activity,
  Feed and Routines refuse to render offline instead of showing empty
  "all caught up" state.
- **Live channel setup and login routes:** daemon adds authenticated
  `GET /v1/setup/options`. Desktop onboarding and Settings use
  `/v1/setup/options`, `/v1/setup/provider/{key,local,check}`, DELETE
  `/v1/setup/provider/key`, `/v1/setup/workspace`, `/v1/setup/bot`,
  `/v1/setup/subscriptions/{id}/key`, `/v1/setup/subscriptions/{id}/sign-in`
  (start/status/cancel) and sign-out instead of spawning the daemon CLI.
  ChatGPT sign-in is exposed in Settings and the onboarding subscription path
  (browser opening is guarded by `HUTCH_NO_BROWSER=1` for tests).
- **Connection lifecycle:** `service.rs` owns background start, external attach
  (token fallback to `<app-data>/state/channel-token`), a single-spawn lock,
  stale-channel detection, per-error actionable messages, a 2 s disconnected
  status poll and `daemon_retry`; the engine binary check moved to engine start
  so setup routes work before ZeroClaw is installed.
- **Verified:** `python3 clients/desktop/tools/check_gui_integration.py`
  (21 assertions over the real webview + real daemon channel): disconnected and
  error banners with Retry, Retry spawning and connecting, connected state with
  banner hidden, a live agent task returning store output, a real daemon PKCE
  sign-in start/cancel through Settings, invalid API key rejected and not
  persisted, and a local provider connected/validated/persisted through
  onboarding. Also `node --test clients/desktop/web/tests/*.test.js` (23 tests,
  including new connection-state tests), `cargo test -p hutch-desktop` (49),
  `cargo test -p hutch-daemon --test setup_routes` (17),
  `./clients/desktop/check.sh`, and the full gate `./scripts/check.sh`
  (`ALL CHECKS PASSED`). Evidence: `clients/desktop/design/evidence/gui-integration.json`.
  Outbound network is unavailable in this environment, so a hosted provider's
  live key exchange could not be exercised end to end; the daemon provider-key
  integration tests and the GUI's real error path cover validation, and the
  local-provider path covers GUI connect/validation/persistence.


---

## 8. Phase 4 Completion Summary — Documentation sync (2026-12-22)

- **Docs synced to current code:** [README.md](README.md) now carries the
  prerequisites, pinned ZeroClaw install, daemon/desktop/TUI build and run
  commands, API key and provider-login setup, ports/sockets/env vars and
  troubleshooting. [daemon/README.md](daemon/README.md),
  [clients/desktop/README.md](clients/desktop/README.md),
  [clients/tui/README.md](clients/tui/README.md),
  [clients/README.md](clients/README.md),
  [clients/mobile/README.md](clients/mobile/README.md),
  [docs/providers/README.md](docs/providers/README.md),
  [docs/subscriptions/README.md](docs/subscriptions/README.md) and
  [docs/tui/TUI-KEYBOARD-AND-INTERACTION.md](docs/tui/TUI-KEYBOARD-AND-INTERACTION.md)
  were aligned with the Phase 1-3 behavior and the shipped client stubs.
- **Stale claims removed/fixed:** desktop `--bin` command and prerequisites,
  TUI daemon build/ZeroClaw install/env vars, first-run route description and
  diff gap wording, feed key map, daemon full CLI list, phone-origin signature
  rule, relay-vs-daemon APNs, relay route path, app-data/XDG/port/token docs,
  mobile runbook/install/token/default FCM env, tokens path, mobile S3.2-S4.1
  summary, C1-plus-extension-routes wording, provider catalog prerequisite and
  live-connect note, plan-key subscription routing note, dependency `.worktrees`
  skip note, and desktop `--help` env inventory. TUI `--help`/`--version` added
  so its README inventory is directly discoverable.
- **Verified by execution:** release build of daemon/desktop bins, pinned-engine
  install, `hutch-daemon setup options`/`state`, `serve --port 0` with
  `/healthz` 200, unauthenticated `/v1/daemon/status` 401, token-authenticated
  status 200, token file mode 0600 and clean `/v1/daemon/shutdown`; desktop
  `--help`/`--version` and real GUI startup to first frame; gallery static
  server; TUI build, `--help`/`--version` and real PTY first frame; empty/unconfigured
  key CLI error paths; and the full `./scripts/check.sh`, desktop check, node
  tests and `check_gui_integration.py` suites (`ALL CHECKS PASSED`, 23 node
  tests, 21 GUI assertions). The host already had a daemon on 8787, so the
  manual default-port start failed with `Address already in use`; the documented
  `--port 0` path was verified instead.
