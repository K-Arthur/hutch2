# Desktop shell first-paint state-back (PERF-SHELL)

Built on branch `agent/perf-desktop-shell` from `origin/main` at `afc6998`
(which includes PERF-DESKTOP-DATA, PR #76). Write set is `clients/desktop/`
only; dependencies remain at the 7 approved third-party crates and there is no
npm project or bundler.

## Base and scope

- `origin/main` at `afc6998`; shared checkout was left untouched.
- Runtime trace confirmed the framework assumption before the fix: on Tauri
  2.13 synchronous `#[tauri::command]` handlers run on the IPC dispatch path, so
  a delayed 1,200 ms `list_runs` blocked a cheap `daemon_status` for 1,139 ms
  (`PERF-SHELL-CONCURRENCY.json`, pre-fix capture). All 107 commands now carry
  `#[tauri::command(async)]`, which executes on Tauri's tokio runtime; the same
  trace shows the cheap call returning in 1 ms while the heavy call is still in
  flight (heavy 1,218 ms, cheap started 80 ms after heavy).

## Design

1. **Shell before data.** `shell.html` carries the skeleton markup directly
   (`shellSkeleton` still exists as the fallback), sets the theme before any
   stylesheet, and includes the critical skeleton layout/background inline. The
   full stylesheets load asynchronously (`media="print" onload=...`) so first
   paint does not wait on 34 stylesheet files. An inline script marks
   `navigation`, `parse` and `skeleton` stages in the frame log; the module
   entry then marks `boot` after the boot data load and sidebar/topbar render,
   and the existing `first_frame` mark after the routed screen paints. Stage
   lines are `stage name=<name> at=<js-epoch-ms> received=<rust-epoch-ms>`.
   Boot still loads its seven reads in parallel; the routed screen load is a
   separate stage (`boot_to_screen_ms`). A failed static markup falls back to
   `shellSkeleton()`; a missing `__TAURI__` bridge falls back to
   `stageAfterPaint("skeleton")`.
2. **Command concurrency.** Every `#[tauri::command(async)]` keeps its body in
   the existing module but runs on the Tokio runtime instead of the webview IPC
   handler, so one blocking HTTP call no longer stalls other invokes or the
   window. The trace harness is `check_invoke_concurrency.py` with a route proxy
   that delays `GET /v1/runs?limit=50` by 1.2 s; the selftest mode is
   `invoke-concurrency`.
3. **Onboarding catalog cache.** `provider_catalog::catalog(app_data)` caches
   the CLI JSON in memory and at `app_data/desktop/provider-catalog.json`,
   keyed by the resolved daemon binary path, byte length and modification time.
   A warm open reads memory or disk (`provider_catalog source=memory|disk`); a
   cold open or new daemon binary spawns `hutch-daemon setup options` once and
   logs `provider_catalog source=spawn ms=...`. Settings provider lists use the
   same cache. Cache writes are best-effort and logged on failure; CLI errors
   are not cached, so the next open retries.
4. **Targeted status DOM.** Presence updates no longer call `refreshSidebar` or
   `refreshTopbar`: they update the activity badge count and call
   `applyPresenceDom(document)`, whose attribute/text/mark-Slot helpers only
   write when a value actually changes. Daemon-status updates update only the
   engine badge state/word, settings engine detail/log fields, and on chat the
   `[data-brief-slot]`, `[data-engine-slot]` and composer state/placeholder via
   `syncChatDaemon`. They never call `renderRoute`. Render counters
   (`sidebar`, `topbar`, `route`, `presence`, `daemon`) are exposed on
   `window.hutch.renders`; the `render-counts` selftest observes mutations on the
   4,000-record backlog fixture while its last run is active (`run-00199`,
   `working` -> `completed` after a real appended `run.ended`) and emits one
   daemon-status change.

## Measured results

- **Stages** ([PERF-SHELL-RESULTS.md](PERF-SHELL-RESULTS.md), JSON beside it,
  produced by `measure_perf_shell.py`): on the 1,000-record baseline fixture
  median spawn-to-skeleton is 497–548 ms across the four routes (skeleton is
  route-independent; variance is process/WebKit startup). Of that, `app: setup`
  is ~230 ms and navigation starts ~470–520 ms after spawn; parse and skeleton
  paint follow navigation by ~25–40 ms. Boot data is ready ~590–640 ms and the
  routed screen paints ~750–800 ms, so `skeleton→boot` (~90–100 ms) and
  `boot→screen` (~155–205 ms) are reported separately. On 2,000/4,000 records
  the skeleton is likewise 482–537 ms while `boot→screen` grows with the screen
  data; no screen wait moved into skeleton paint.
- **Asset loading first, no bundling.** Pre-change asset numbers measured
  before the changes: 34 stylesheet links, 93 statically reachable JS modules
  (one module entry script), WebKit resource timing returned 0 entries for the
  custom asset protocol, and DOMContentLoaded was 89–115 ms after navigation
  while the full screen was ~800 ms. The blocking cost was small compared with
  process/WebKit startup (~240 ms before setup plus ~240 ms to navigation start)
  and boot/screen data (~350 ms); making full CSS asynchronous removed it from
  first paint. A bundler would add tooling/new dependency and save at most the
  ~60 ms parse block, so bundling was deliberately not adopted; the asset
  measurement remains recorded in `PERF-SHELL-ASSETS.json`.
- **Onboarding cold vs warm**: cold open on a fresh app data has catalog source
  `spawn` (3.5 ms CLI call in the measured run); warm launches read `source=disk`
  with zero spawns (`warm_spawned: false`). Cold open itemisation from the frame
  log: spawn→setup 227 ms (process/GTK/WebView creation), setup→skeleton 257 ms
  (navigation/WebKit startup + ~25 ms first paint), skeleton→boot 37 ms, boot→screen
  87 ms (onboarding status/options/practice reads plus the 3.5 ms catalog spawn),
  total spawn→screen 608 ms; warm median total 615 ms with disk-cache catalog.
  The in-memory cache makes a route reopen in one session spawn-free too.
- **Render counts on backlog fixture** ([PERF-SHELL-RENDER-COUNTS.json](PERF-SHELL-RENDER-COUNTS.json)):
  route `#/activity?tab=tasks`, 568 sidebar elements and 825 main elements.
  The real active run transition `run-00199:running` -> `run-00199:completed`
  caused `presence` update 1 with 350 mutations across 150 changed presence
  elements, 0 sidebar/topbar/route renders and 0 mutations outside presence
  nodes. The emitted daemon-status change caused 2 mutations on 2 engine-badge
  elements, 0 sidebar/topbar/route renders and 0 unrelated mutations.

## Edge cases and failure paths

- Duplicate or identical daemon-status views stop before DOM work (`JSON`
  comparison); identical presence values leave attributes untouched; mark slots
  only replace innerHTML when markup changes.
- Provider catalog: a corrupt, non-object, missing-list or mismatched-binary
  cache file is ignored; cache write failure logs a frame line and still returns
  the live options; failed CLI reads return the existing error and are not
  cached; the same binary key is shared across concurrent callers under the
  memory mutex so only one subprocess spawns.
- Shell skeleton: static markup is used when present; missing markup falls back
  to `shellSkeleton()`, and no Tauri bridge keeps the fatal "inside the Hutch
  app" path. Async stylesheets only affect first paint; critical skeleton CSS
  covers background/basic layout and the skip link stays hidden.
- Command async conversion keeps validation and error strings in the same
  functions; hidden-state locks are released inside each command (no lock held
  across an await).
- Presence/daemon status update only existing DOM nodes; if a node is absent
  (route change in progress, folded sidebar) the updater is a no-op and the next
  render paints current state.

## Tests named

- Rust unit tests in `provider_catalog::tests`:
  `cache_round_trips_only_for_the_same_binary_key`,
  `a_damaged_cache_file_is_ignored`, plus existing option-shape tests.
- Desktop selftest modes: `invoke-concurrency`, `render-counts`,
  `shell-assets`.
- Tools: `clients/desktop/tools/measure_perf_shell.py`,
  `check_invoke_concurrency.py`, `check_render_counts.py`,
  `measure_shell_assets.py`, `perf_shell_support.py`.
- Gate: `./scripts/check.sh` passes in full (`ALL CHECKS PASSED`).
