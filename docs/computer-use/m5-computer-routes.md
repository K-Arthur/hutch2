# M5: computer use routes for the person's screens

The desktop and terminal computer use screens (Figma AG, AH; terminal 64
and 65) read and change browser use through these routes. They were introduced
in C1 `1.17.0`; take-over, live view and input are C1 `1.22.0`
([browser-takeover.md](browser-takeover.md)); the assistant's own allowed
sites and the routine hooks are C1 `1.21.0` and `1.20.0`. All are behind the
daemon's bearer token like every C1 route. The agent bridge offers none of
them, so an assistant can neither grant itself a browser, edit its allowed
sites, nor stop or clear a browser.

| Route | What it does |
| --- | --- |
| `GET /v1/computer/diagnostics` | One row per thing browser use needs here: this computer, desktop control, the browser helper (agent-browser), Chrome. `state` is `ok`, `needs`, `checking` or `unavailable`, with a `detail` in words. |
| `POST /v1/computer/diagnostics/refresh` | Checks Chrome's full hash again in the background and answers the rows as they stand. |
| `GET /v1/computer/sessions` | The assistants' browsers open now: the assistant, the run holding it, whether a step is running, its controller `state` (`agent_controlled`, `paused`, `take_over`), idle time and page address. |
| `POST /v1/computer/sessions/{agent}/stop` | Closes that assistant's browser. A run that acts again gets a fresh browser. |
| `POST /v1/computer/sessions/{agent}/{takeover,handback,pause,resume}` | Moves control to the person, returns it with a refreshed address and cleared refs, or pauses/resumes the agent. See [browser-takeover.md](browser-takeover.md). |
| `POST /v1/computer/sessions/{agent}/input` | One validated mouse, keyboard or text event only while the person has control. |
| `GET /v1/computer/sessions/{agent}/live` | SSE state and loopback frames while the live panel is open; nothing is stored. |
| `GET /v1/agents/{agent}/computer` | The assistant's computer access: browser on or off, desktop (always off here), level 0, its profile folder (exists, size, open), its own allowed sites from the capability grant with whether the policy allows each, or why the policy cannot be read (then every site is refused). |
| `PUT /v1/agents/{agent}/computer` | `{browser: bool}` (required) adds or removes the `hutch.computer_*` browser tools in the assistant's tools and keeps the others. `{desktop: true}` answers `422 desktop_not_available`; a non-boolean browser or desktop is refused. Needs an Idempotency-Key; the replay check and patch are serialized. |
| `POST /v1/agents/{agent}/computer/sites` | `{value, include_subdomains?}` adds or updates one site in the assistant's grant; it only narrows the global policy allowlist. A site not in the policy is stored with `allowed_by_policy: false` and stays refused. Needs an Idempotency-Key. |
| `POST /v1/agents/{agent}/computer/sites/remove` | `{value}` removes one site from the assistant's grant. Needs an Idempotency-Key. |
| `POST /v1/agents/{agent}/computer/profile/clear` | Deletes the profile and home folders, which signs the assistant's browser out of every site. Refused with `409 browser_open` while the browser is open or still stopping; a start cannot race the delete. Needs an Idempotency-Key. |
| `GET /v1/runs/{run}/screen` | The run's browser rows in order: each step with what Hutch judged it to be and what came of it (`done`, `failed`, `refused`, `waiting`, `running`), steps refused before the gate (a secret field, a ref Hutch never saw), the browser starting and closing, and computer session state changes. A private run answers no rows. Every row is text; approval pictures are separate redacted artifacts (M6). |

## What the routes do not do

- **Desktop control (level 1) and private desktops (level 2):** not in this
  version. The diagnostics row says so, and turning it on is refused.
- **Sites:** the assistant's allowed sites live in its capability grant and
  narrow the global policy's domain allowlist; a site must be on both lists
  (a site on neither, or on only one, is refused, not asked about). See
  [agent-sites.md](agent-sites.md). The global policy file remains the source
  of truth for what any browser may ever reach.
- **Take over and hand back** are described in
  [browser-takeover.md](browser-takeover.md): the person controls the loopback
  live panel and the agent waits without a stalled step. **Approvals of kind
  `computer` with a redacted picture** and `allow_run` grants arrived in M6
  ([m6-computer-approvals.md](m6-computer-approvals.md)); a Send step still
  parks, and Pay, Sign and Delete are refused at the tool path.
- **Pictures:** Screen rows have no thumbnails. Approval pictures are redacted,
  kept seven days by hash in `computer/screenshots/` (M6), and never taken for a
  private run; live panel frames are relayed only while a panel is open and are
  never stored.

## Tests

- `tests/scheduler/computer.rs` (8, against a real daemon process) and
  `tests/scheduler/computer_sessions.rs` (1): diagnostics with nothing
  installed; access on and off keeps the other tools; desktop and unknown
  fields refused; malformed browser/desktop bodies refused; a change needs a
  key; clearing a profile deletes it once; no sessions and a bad id; no screen
  for a run that is not there; a computer approval picture and its expiry;
  session controls with no browser answer `no_browser`. `computer_sites.rs`
  (4) covers adding and replaying a site, a policy mismatch stored but
  refused, invalid bodies and keys refused, and removing a site.
- `tests/computer_takeover_real.rs` and `tests/computer_takeover_real_engine.rs` (ignored, real browser/engine): take-over wait, loopback frame and input, hand-back changed page; see [browser-takeover.md](browser-takeover.md).
- `tests/computer_real.rs` (3, on the real ZeroClaw engine with the real
  browser, ignored by default): after the Save run the Screen rows are
  open, snapshot and click, all done, with the browser starting; the browser
  shows in sessions and the profile reads as open, so clearing it is
  refused; after the Place order run the click reads refused; stopping the
  browser empties sessions and clearing the profile then succeeds; a host on
  neither list, and a host the policy allows but the assistant's grant does
  not, are denied and never fetched.
