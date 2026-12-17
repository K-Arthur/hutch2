# Mobile and website design completion — 17 December 2026

Source of truth: Figma "Hutch — Design Foundation" (`lqUxHTLyVIWyqEMw2Fwo1G`),
pages **03 Phone companion**, **04 Website**, **01 Foundation** and **05
Mascot**, reviewed against hutch2 PR #69 (`agent/S3.5-mobile-approvals`).

## Review findings

- The phone page used shared icons, avatars, buttons, update cards, feed cards
  and messages, but had no phone-level component library: buttons, fields,
  list rows, composer, status bar, home indicator, sheets and cards were raw
  layers duplicated across frames.
- Several "shipped" frames still showed controls or surfaces not in the code
  (camera scan in 11b, search/filter chrome on Chat and Activity, add-assistant
  and add-on rows, computer pause/spend/routine/file rows, settings sections
  for unbuilt models/notifications/appearance/feed) and had no receipt or
  refusal frames for S3.5.
- Website copy still said the mobile shell/push were not built, described the
  relay as available nearby, and used stale "not built" pricing/security/press
  copy; the phone companion hero text overflowed its fixed box.
- Code still had a hardcoded practice-gate fixture and a `__HUTCH_MOCK__`
  fallback in `web/api.js`; the welcome screen had no brand lockup; tokens.css
  had no text scale; scroll behaviour was not asserted by the capture checks.

## Figma changes

### Phone component system (03 Phone companion / 0 · Components)

Built from the shipped frames and bound to the existing C5 `color`, `radius`
and `spacing` variables and `type/*` text styles:

- `Phone / Status bar`, `Phone / Home indicator`
- `Phone / Button` — primary/secondary × full/half × default/disabled
- `Phone / Field` — text/textarea/password
- `Phone / Composer` — default/disabled
- `Phone / List row` — nav-assistants, nav-routines, nav-files, nav-settings,
  nav-models, nav-links, nav-approvals, nav-notifications, nav-appearance,
  nav-feed, nav-paired
- `Phone / Settings row` — static, confirm
- `Phone / Bot row` — working/waiting/idle
- `Phone / Task row` — needs_you/running/failed/finished
- `Phone / Step row` — done/waiting/running/todo
- `Phone / Handoff card`, `Phone / Segmented`, `Phone / Computer panel`,
  `Phone / Practice gate`, `Phone / System confirm`, `Phone / Approval sheet`
- Brand row using the 05 Mascot `Mark`, `Lockup` and `App icon` components.

The shipped frames now use instances: 11 Welcome (with brand lockup), 11b Pair
(real payload form built from `Phone / Field` + `Phone / Button`), 12 Confirm
setup and 14 All set, 15 Chat, 06 Activity, 07 Job chat, 09 Computer, 16
Assistants, 18 Settings (THIS PHONE + Confirm approvals + Unpair this phone),
02 Approval, 03 Confirm and all shared chrome.

### Added flows and interactions

- `Mobile / 02b Approval receipt — allowed once`
- `Mobile / 02c Approval receipt — denied`
- `Mobile / 02d Approval receipt — practice complete`
- `Mobile / 02d2 Approval receipt — practice denied`
- `Mobile / 02e Approval refused — expired, nothing applied`
- `Mobile / 09b Computer unreachable — last synced, actions wait`
- `Mobile / F00 Feed — quiet empty state (shipped)`
- Section `K · Build state & design system` with honest shipped/design-target
  lists and the layout/token rules.
- Prototype links wired for tab bar → shipped Feed empty/Activity Tasks, 12 →
  14, practice buttons → practice receipts, approval → confirm → receipt,
  deny/expired → receipts/refusal, 11b Pair → 12 and close → Welcome.

### Website (04 Website) and foundation

- Page 20 Phone companion hero/cards, 05 Pricing, 02 Download, 12 Security,
  16 Press, the flow map and the build-state card updated to current code:
  Android shell and in-app approvals are built in the repo; no store build,
  public installer, relay or iOS app exists yet.
- Added `Web / Interaction states — what is wired` documenting the wired
  header, drawer, accordion, install-copy, evidence tabs, OS cards, status bar
  and disabled preview states.
- Fixed text overflow in the phone hero, pricing and add-on detail.
- Added the Hutch Mark, Lockup and App icon instances to `01 Foundation / B ·
  Logos`.

## Code changes

- `web/approval-render.js`: practice gate renders the daemon's real proof
  approval (title, summary, offered labels) and has loading/unavailable states.
- `web/approval-actions.js`: `ensurePracticeApproval` creates and refreshes the
  proof approval; practice decisions reuse the real approval.
- `web/api.js`: removed the `__HUTCH_MOCK__` preview branch.
- `design/capture.py`: injects a Tauri bridge in the harness, no runtime
  fixture hook; waits for the real practice approval; asserts the chat thread
  scrolls while the composer stays fixed above the tab bar.
- `web/components.js` + `web/assets/brand/`: Mark, wordmark and lockup on
  Welcome; SVGs copied from the desktop brand assets.
- `web/tokens.css`, `web/shell.css`, `web/screens.css`, `web/approval.css`:
  text scale, spacing/radius aliases, brand styles, scroll containment,
  scrollable receipt/refusal panes and fixed composer.
- `tests/structure.test.mjs`: regression guards for fixture removal, real
  practice gate, brand/token system and scroll/composer structure.

## Verification

- `node --test clients/mobile/tests/*.mjs` — 16 pass.
- `python3 clients/mobile/design/capture.py` — 17 screens, zero horizontal
  overflow or clipped controls; scroll check passes.
- Figma audit: phone text overflow 0; website text overflow 0. Remaining
  vertical content inside phone scroll frames is the scrollable list/thread
  itself (prototype overflow set to vertical); remaining website overflow is
  the decorative hero rings (three circles in 01 Home and its dark clone), and
  the Feed media carousel is an intentional horizontal scroller.
- `./scripts/check.sh` — full workspace gate receipt is in PR #69.
