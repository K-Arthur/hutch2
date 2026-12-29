# M5: the desktop computer use screens

Three places in the desktop app read the computer use routes (C1 1.18.0,
[m5-computer-routes.md](m5-computer-routes.md)). All calls go through the
app's narrow daemon bridge (`commands_abc.rs`), which now also lets the page
reach `/v1/computer/...`, `PUT /v1/agents/{id}/computer`,
`POST /v1/agents/{id}/computer/sites` and `.../sites/remove`, and
`GET /v1/runs/{id}/screen`, and nothing else new: no other run route and no
other PUT.

## Settings > Computer use (Figma AG01, AG03, AH06)

- **This computer:** one row each for this computer, desktop control (shown
  as not in this version), the browser helper and Chrome, with Ready, Needs
  you, Checking or Not in this version, and what to do in words.
- **Check again:** asks the daemon to hash Chrome again. While a row reads
  Checking, the tab reads the rows again every 3 seconds until it ends.
- **Browsers open now:** each agent's open browser and what it is on, with
  Stop.

## Agent page > Computer access (Figma AG04, AG05)

- **Browser switch:** turning it on adds the browser tools to the
  agent's tools; turning it off removes them and keeps the rest. Each press
  sends its own Idempotency-Key.
- **Desktop switch:** shown off and disabled, with "Not in this version".
- **Where it works:** levels 0 to 3; only level 0, the Hutch browser, is
  available.
- **Browser profile:** its size, never synced, with Clear after a confirm.
  Clear is disabled while the browser is open.
- **Allowed sites (Figma AG05):** this agent's own list from its capability
  grant, each row with its scope and added date, an Add site button (domain
  plus "Also allow its subdomains") and a remove button. A site must also be
  on the policy's domain allowlist; a site missing from the policy is marked
  "not in your policy, so stays refused". Any other site is refused. When
  the policy can't be read, the tab says so in red, because then every site
  is refused.

## Run page > Browser steps (Figma AH05)

On a run that used the browser, the steps sit under the run's heading: one
row per step with its time, what it was (Open a page, Read the page, Click…),
the class Hutch judged it to be, the sentence, and Done, Failed, Refused,
Waiting for you or Running. The browser starting and closing, and steps
refused before the gate, have rows too. A private run says its steps are not
kept. There are no pictures at level 0.

## Not in this part

Take over and hand back (AH04), the live panel beside a chat (AH01), and
the macOS and Linux desktop-control setup rows (AG01 to AG03 beyond what
level 0 needs). Screen approvals with a picture (AH02, AH03) arrived in M6
([m6-computer-approvals.md](m6-computer-approvals.md)); per-assistant site
lists and Add site are described in [agent-sites.md](agent-sites.md).

## Verification

- `commands_abc` tests: the new routes pass; other run routes, other PUTs and
  odd paths are refused.
- `tests/computer.test.js` (6): the three screens' wording, disabled
  controls, the policy-unavailable message, the AG05 Allowed sites card with
  add/remove, added dates and policy-mismatch wording, and escaping.
- In the real desktop app under Xvfb against a real daemon serving the app
  data of a real-engine browser run: the checks moved from Needs you to
  Checking to Ready after Check again; the agent's browser switch removed
  and added the browser tools (read back from `GET /v1/agents/shopper`); the
  policy-unavailable message showed, then the allowed sites once the policy
  was fixed; the Place order run's Browser steps read Open a page Done, Read
  the page Done, Click (pay) Refused, and the browser closing.
