# M5: the terminal computer use screen

Settings · Computer use is tab 6 of the terminal's settings (Figma terminal
screen 63, and the open browsers from screen 65). It reads the computer use
routes (C1 1.17.0, [m5-computer-routes.md](m5-computer-routes.md)) and draws
everything in words. Open it with `6` from any settings tab, or with
`hutch-tui --screen computer`.

## What it shows

- **This computer:** one line each for this computer, desktop control (not
  in this version), the browser helper and Chrome, with ready, needs you,
  checking or not in this version, and the daemon's own sentence. While a
  line reads checking, the screen reads the checks again every 3 seconds
  until it ends.
- **Agent access · NAME:** for one agent at a time: the browser as `[x] on`
  or `[ ] off` (level 0, the Hutch browser, its own profile), desktop shown
  off as level 1 not in this version, the agent's own allowed sites from its
  capability grant ("others are refused"), and what is never done (pay, sign,
  delete, secret fields). Sites not in the policy are marked `(not in your
  policy)`. When the policy can't be read it says so in red, because then
  every site is refused.
- **Browsers open now:** each agent's open browser and the page it is on.

## Keys

| Key | What it does |
| --- | --- |
| `k` | Check again: `POST /v1/computer/diagnostics/refresh` |
| `a` | Show the next configured agent |
| space | Turn the shown agent's browser on or off: `PUT /v1/agents/{id}/computer` with its own `Idempotency-Key` (`hutch-tui-computer-<id>-...`); nothing is sent until that agent's access has loaded |
| `n` | Add a site for the shown agent: opens an overlay; type the host, tab toggles subdomains, enter sends `POST /v1/agents/{id}/computer/sites` with its own Idempotency-Key, esc closes without sending |
| `s` | Stop the first browser open now: `POST /v1/computer/sessions/{agent}/stop` |
| `1`-`6`, tab | Other settings tabs |
| esc | Back |

Agent ids are checked before they go into a path; an id that is not a plain
agent id is never sent.

## Not in this part

Terminal screen 64 arrived in M6 ([m6-computer-approvals.md](m6-computer-approvals.md));
the rest of 65 (take over and hand back) needs daemon parts that do not exist
yet, and the profile size and Clear are on the desktop only.

## Verification

- `tests/t11_computer.rs` (8): opening reads the checks, the browsers and
  the first agent's access; the frame at 120x40 in words; `k`, space, `s`
  and `a` send the right commands; `n` opens the add-site overlay, tab
  toggles subdomains, enter sends the keyed command, a refusal stays in the
  overlay and success closes it; space waits for the access to load; a
  policy that can't be read is said plainly; agents that arrive after the
  screen opened are read; a running check is read again after 3 seconds and
  not after it ends.
- Against a real daemon serving the app data of a real-engine browser run:
  the screen showed the four checks, the shopper agent's access with
  `127.0.0.1, docs.python.org · others are refused`; space turned the
  browser off (the daemon's `GET /v1/agents/shopper/computer` then read
  `"browser": false`) and on again; `s` with no browser open said so and
  changed nothing; `k` moved Chrome to checking and back to ready without
  another key.
