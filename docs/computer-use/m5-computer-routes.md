# M5: computer use routes for the person's screens

The desktop and terminal computer use screens (Figma AG, AH; terminal 64
and 65) read and change browser use through these routes. They are C1
`1.17.0`, behind the daemon's bearer token like every C1 route. The agent
bridge offers none of them, so an assistant can neither grant itself a
browser nor stop or clear one.

| Route | What it does |
| --- | --- |
| `GET /v1/computer/diagnostics` | One row per thing browser use needs here: this computer, desktop control, the browser helper (agent-browser), Chrome. `state` is `ok`, `needs`, `checking` or `unavailable`, with a `detail` in words. |
| `POST /v1/computer/diagnostics/refresh` | Checks Chrome's full hash again in the background and answers the rows as they stand. |
| `GET /v1/computer/sessions` | The assistants' browsers open now: the assistant, the run holding it, whether a step is running, idle time and page address. |
| `POST /v1/computer/sessions/{agent}/stop` | Closes that assistant's browser. A run that acts again gets a fresh browser. |
| `GET /v1/agents/{agent}/computer` | The assistant's computer access: browser on or off, desktop (always off here), level 0, its profile folder (exists, size, open) and the sites the policy allows, or why the policy cannot be read (then every site is refused). |
| `PUT /v1/agents/{agent}/computer` | `{browser: bool}` (required) adds or removes the `hutch.computer_*` browser tools in the assistant's tools and keeps the others. `{desktop: true}` answers `422 desktop_not_available`; a non-boolean browser or desktop is refused. Needs an Idempotency-Key; the replay check and patch are serialized. |
| `POST /v1/agents/{agent}/computer/profile/clear` | Deletes the profile and home folders, which signs the assistant's browser out of every site. Refused with `409 browser_open` while the browser is open or still stopping; a start cannot race the delete. Needs an Idempotency-Key. |
| `GET /v1/runs/{run}/screen` | The run's browser rows in order: each step with what Hutch judged it to be and what came of it (`done`, `failed`, `refused`, `waiting`, `running`), steps refused before the gate (a secret field, a ref Hutch never saw), and the browser starting and closing. A private run answers no rows. Level 0 takes no pictures, so every row is text. |

## What the routes do not do

- **Desktop control (level 1) and private desktops (level 2):** not in this
  version. The diagnostics row says so, and turning it on is refused.
- **Sites:** the allowed sites are the policy's domain allowlist, the same
  list for every assistant, and a site not on it is refused (not asked
  about). Editing that list stays where it is today, in the policy file.
- **Take over and hand back:** not built. Computer approvals with a redacted
  picture, `allow_run` grants and the desktop/terminal/phone screens arrived
  in M6 ([m6-computer-approvals.md](m6-computer-approvals.md)); a Send step
  still parks, and Pay, Sign and Delete are refused at the tool path.
- **Pictures:** none are taken at level 0, so the Screen rows have no
  thumbnails and there is nothing to delete.

## Tests

- `tests/scheduler/computer.rs` (7, against a real daemon process):
  diagnostics with nothing installed; access on and off keeps the other
  tools; desktop and unknown fields refused; malformed browser/desktop
  bodies refused; a change needs a key; clearing a profile deletes it once;
  no sessions and a bad id; no screen for a run that is not there.
- `tests/computer_real.rs` (2, on the real ZeroClaw engine with the real
  browser, ignored by default): after the Save run the Screen rows are
  open, snapshot and click, all done, with the browser starting; the browser
  shows in sessions and the profile reads as open, so clearing it is
  refused; after the Place order run the click reads refused; stopping the
  browser empties sessions and clearing the profile then succeeds.
