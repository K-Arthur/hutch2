# M6: computer approvals with a redacted picture

A browser step that needs the person's answer (Figma AH02, AH03, terminal 64,
phone AJ04/AJ05) now parks as an approval of kind `computer`. The record
carries the typed target and, when a page is open in a non-private run, a
redacted screenshot of the page with the target outlined. The person decides
in the same approval queue as every other parked action.

Contracts move additively: C1 1.18.0, C2 1.4.0, C3 1.9.0
([c1-client-api.yaml](../../contracts/c1-client-api.yaml),
[c2-policy-decision.json](../../contracts/c2-policy-decision.json),
[c3-transcript-events.json](../../contracts/c3-transcript-events.json)).
Conformance records: `contracts/conformance/v1.9-*`.

## What is recorded

`approval.requested` accepts optional `kind: "computer"` and `computer`:

| Field | Meaning |
| --- | --- |
| `sentence` | The action in words, e.g. `Click “Add to cart” on shop.example.com` |
| `class` | The policy class Hutch judged (network, send, ...) |
| `actor` | The assistant's display name |
| `intent` | The person's stated intent (first 2000 characters) |
| `target` | `{role, name, url}` of the element Hutch will act on |
| `box` | Viewport rectangle of the target, or null |
| `screenshot` | Metadata `{artifact_id, sha256, bytes, width, height, mime, expires_at, redacted}` or null |

The picture itself never enters a transcript, export, push payload or sync
bundle. It lives at `<app-data>/computer/screenshots/<artifact-id>.png`, mode
0600, for seven days; expired files are removed on read, when the computer
service starts and whenever a new picture is taken. A private run
(`run_id` beginning `private-` or marked private) never reaches capture.

## How the picture is taken

Only when an approval actually parks, the run is not private, and that
assistant already has a live browser session with a page on the run's lease:

1. agent-browser `eval` runs an overlay script: every password, card-number,
   card-security-code, card-expiry and one-time-code field is covered by a
   black box labelled `Password hidden`, and the target element gets a
   blue outline. All page strings (target name, role) are JSON string
   literals, never pasted into script source; U+2028/U+2029 are escaped.
2. agent-browser `screenshot` writes a PNG to the reserved artifact path.
3. agent-browser `eval` removes the overlay again, whether or not the
   screenshot succeeded.
4. Hutch validates the PNG signature, IHDR dimensions (0 < side <= 8192),
   non-empty bytes under 8 MiB, hashes the file, sets mode 0600, and stores
   `expires_at = now + 7 days`.

If any of this fails the approval still parks with the typed target, sentence
and target box, and `screenshot: null`; nothing about the failure is silent in
logs (`hutch computer: approval picture skipped/refused`).

## Routes

| Route | What it does |
| --- | --- |
| `GET /v1/approvals/{id}/screenshot` | The redacted PNG bytes of a computer approval (`image/png`). 404 `screenshot_not_found` when the approval has no picture, the picture expired, or it is a private run; 404 `approval_not_found` when the id is unknown. |
| `GET /v1/computer/grants` | Active run-scoped computer site grants: `{run_id, bot_id, action_class, domain, granted_at}`. |
| `POST /v1/computer/grants/{run_id}/end` | Ends that run's grant early; answers `{ended: true|false}`. |
| `POST /v1/approvals/{id}/decision` | Accepts `allow_run` for a computer approval in addition to `approve_once`, `allow_run` replaces `approve_class`, and `deny`. |

The agent bridge offers none of these routes.

## `allow_run` is a grant, not a rule

For a computer approval of a network action, the options list offers
`allow_run` (`Allow on this site for this run`) instead of `approve_class`
(`Always allow this class`). Choosing it:

- records the client decision and override as usual, with no standing rule
  created (`standing_rule_id` is null);
- creates an in-memory grant keyed to that run, assistant and domain
  (host of the approval's target URL);
- lets later clicks/fills/presses on the same host in the same run pass
  without parking, as `allow` with `allowed_by_allowlist`;
- ends when the run ends (reconciled/withered) or when
  `POST /v1/computer/grants/{run_id}/end` is called; nothing survives a
  daemon restart.

A grant never widens a barred class: Pay, Sign and Delete stay refused at the
tool path. Sends still park: `allow_run` is only offered when the action class
is network. Private runs never get computer payloads or grants.

## Screens

- **Desktop AH02/AH03:** the computer approval card shows the redacted data
  URI picture, the sentence, target role/name/site and the daemon's option
  labels and order. Computer cards are never batched. The Approvals rail
  lists active run grants with an End action and says what is never allowed.
- **Terminal 64:** words only — sentence, target, site, what was on the page
  as text, and keys `a` allow once, `s` this site/this run, `d` deny,
  `v` open picture. `v` fetches the PNG and opens it in the system image
  viewer; the terminal itself never draws it.
- **Phone AJ04/AJ05:** shows the redacted picture, target and sentence; it
  never offers `allow_run` and says "Allow on this site for this run is on
  the computer only."

## Browser downloads and uploads (research result: deferred)

Researched the pinned agent-browser 0.45.1 source (`cli/src/mcp.rs`) and its
real MCP server profile. `agent_browser_screenshot` and `agent_browser_eval`
are in the 36-tool core profile and work in real calls. `agent_browser_upload`,
`agent_browser_download` and `agent_browser_wait_for_download` are only in the
debug/all profile; with the daemon's actual call the MCP server answers:
`Tool agent_browser_upload is not enabled by the active MCP tools profile(s): core`.

Deferred list (not on the same approval path today):

1. **Downloads** — need a download destination policy (per-run folder,
   filename sanitisation, size cap, expiry, sync exclusion) plus model tools
   and a decision on when a download is consequential; not implemented.
2. **Uploads** — need a file-picker target class, workspace-confined source
   path rules, redacted filename/size in the approval, and explicit user
   consent for sending a local file to a site; not implemented.
3. Neither is needed for the computer approval picture path, so both are
   explicitly deferred rather than switched on by widening the profile.

## Tests and verification

- `daemon/src/computer/preview.rs`: hostile target name stays a string
  literal; payload carries target and screenshot metadata.
- `daemon/src/computer/screenshots.rs`: 7-day retention, 0600 mode, PNG
  dimensions, malformed/oversize refusal, sweep.
- `daemon/src/account/tests.rs`: computer screenshots never enter the sync
  bundle.
- `daemon/tests/scheduler/computer.rs`: approval with `kind`, `computer`
  payload, screenshot route bytes, missing picture 404, grants empty and end
  false, malformed grant path refused.
- `daemon/tests/computer_approval_policy.rs`: computer click parks once with
  prepared payload, offers `allow_run` and not `approve_class`, creates a
  run grant, next click is immediate, grant ends with `end_run_grant`.
- Desktop/mobile node tests (`computer-approval.test.js`,
  `approvals.test.mjs`) and Rust unit tests; TUI `t12_computer_approval.rs`.
- Real browser (`computer_backend_real::an_approval_preview...`, ignored):
  pinned agent-browser 0.45.1 + Chrome, page with a password field, real
  redacted preview PNG on disk mode 0600, private run refused.
- Real engine (`computer_approval_real::a_parked_browser_step...`, ignored):
  pinned ZeroClaw 0.9.0 + agent-browser + Chrome; Send parks as kind
  `computer` with target "Send", sentence, box, redacted PNG readable from
  the screenshot route; deciding `approve_once` completes the run; Add to
  cart parks with no picture on auto-allow-off, offers `allow_run`, and after
  completion the grant list is empty and ending it again answers
  `ended: false`.

Verification run on the final tree is recorded in the slice handoff.

Visual inspection was carried out on 2026-12-29:

- **Redacted PNG (pixel level):** a real agent-browser 0.45.1 + Chrome
  capture of the backend test page (Name field, password Secret field, Save
  button) was copied before test cleanup and inspected with PIL and by eye:
  1280×633; the password field is a solid black 156×19 box (x253–408,
  y9–27) with white "Password hidden" text, the Save button has a blue
  #38bdf8 outline (x412–454, y8–28), and the Name field and page text stay
  visible. No overlay residue was present.
- **Desktop AH02/AH03:** the real `approval-view.js`, `views/approvals.js`
  and `hutch-computer-approval-card` were rendered in Chromium 1440×900 with
  the real redacted PNG data URI and an active grant. Card title/tag/since,
  picture, sentence, target, intent and three actions lay out without
  overlaps or clipping; the rail shows the grant with End, Never allowed and
  the batching panel, all aligned and on-scale.
- **Phone AJ04/AJ05:** the real mobile `approval-render.js` and CSS rendered
  at 390×844 with the same fixture: sheet fits the viewport, picture and
  copy are legible, Allow once is the primary action, Deny stays secondary,
  `allow_run` is absent and the computer-only note is shown.
- **Terminal screen 64:** the rendered 120×40 frame was read from the real
  `t12_computer_approval` test: waits on you, sentence, element, page,
  class, asked, the viewer hint and the `a/s/d/v/esc` keys all fit the
  column; no picture bytes or data URI appear.

Remaining NOT VERIFIED: running the packaged Tauri desktop/phone binary
itself (the UI was rendered from the real web components/CSS in Chromium;
Rust/Tauri glue is covered by `cargo test` and `scripts/check.sh`).
