# Desktop design review and completion — 17 December 2026

Source of truth: Figma "Hutch — Design Foundation" (`lqUxHTLyVIWyqEMw2Fwo1G`),
pages **02 Desktop app** and **04 Website**, reviewed against hutch2 main `338ea03`.

## What was reviewed

- Every desktop section A–K and the component library (buttons, kbd, nav, composer,
  approval card, cards, dialogs, brand lockup). Key screens compared to code:
  main chat, job chat, Settings › Connections, Approvals inbox, Routines,
  Shortcuts, and the light equivalents.
- Website sections A–H, component library, page specs, dark/mobile variants and
  the flow map, checked against the shipped `hutch-website` build.
- Code: shell layout, scroll containers, composer, main chat data wiring, loaders,
  fixtures, Add-ons, permission copy, brand assets and tests.

## Problems found and fixed

### Code (clients/desktop)

- **Brand**: the sidebar rendered the main assistant avatar and a text title
  instead of the brand lockup. Added the Visor mark and vector wordmark from the
  brand sheet (`brand.js`, `shell-brand.css`, `assets/brand/`) with the emerald
  dot bound to `--color-primary`; renamed assistants keep the text fallback.
  Onboarding uses the mark too.
- **Main chat**: the daemon's real `needs_you` and `status_line` fields were not
  rendered (dead exports in `rows.js`). Main chat now shows the Needs you panel
  with a Review link to `#/approvals?approval=<id>` and the recorded-runs status
  line; the backend adds `approval_id` and `href` to each pending item.
- **Scroll and composer**: chat and private chat keep `composer-wrap` /
  `private-composer-wrap` `flex: none`; only `.chat-thread` / `.private-scroll`
  scroll. Split shells use `flex: 1 1 0`, `min-height: 0`, and every scroll pane
  sets `overscroll-behavior: contain`. List routes keep scrolling the main pane.
- **Fixtures and stale copy**: removed the hardcoded specialist/demo list from
  Add-ons (the screen now says no first-party specialists are in this build),
  the leftover `HUTCH_FIXTURES` help line, and fabricated Feed fallback times
  and `$0.00` values. Updated the permission statements to the shipped intent
  checker and thread-reply gate (S1.13).
- **Tests**: new `chat-view.test.js` covers real Needs you/status rendering and
  no fixture leakage; `layout.test.js` covers brand assets, honest copy,
  fixture removal and scroll containment. 16 node tests pass.

### Figma

- Fixed the clipped `legend` frame (height 24 → 363, parent reflowed) and the
  clipped dialog/card frames; fixed the overlapping `Web / StatusBar60d` and
  `Web / OsDownloadCard` components.
- Updated **Desktop 13 Settings, connections** to the shipped provider /
  local-model / tools structure, **41 Add-ons** to remove fixture specialists,
  packs, shelf items and sample memory/spend figures, and renamed 43 to
  "not enabled in this build".
- Updated **Website** home, download, pricing, phone companion, terminal,
  security, capabilities and component FAQ/labels to the current build state:
  no public download or installers, no paid plans, relay not built, phone
  pairing backend shipped but app shell not built, TUI merged, open source
  Apache-2.0, intent checker/private chat/phone signing shipped.
- Added two visible **Build state** cards: one in Desktop section K, one in
  Website section H, listing shipped vs design-target surfaces, samples versus
  runtime data, and the composer/scroll layout rules.

## Verified

- `node --test clients/desktop/web/tests/*.test.js` — 16 pass.
- `./clients/desktop/check.sh` — design checks pass (tokens idempotent, 0 raw
  colours/sizes, contrast table pass).
- `python3 scripts/check_limits.py` — OK (all files ≤ 400 lines).
- `./scripts/check.sh` — full workspace gate (format, clippy, typecheck, tests,
  limits, deps).
- Browser harness at 1440×900 with a mocked Tauri bridge: main chat thread is
  1157 px scrollable, composer stays at y=743–900, shell-main scroll is 0;
  split views scroll their inner pane only.
- Figma: clipping audit reduced 112 → 47 desktop nodes and the remaining 47 are
  the intentional scroll-fade list in 07b; website clipping is limited to
  decorative hero rings and provider logo crops; zero component overlap.
