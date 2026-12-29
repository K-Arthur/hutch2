# M3: browser use at level 0

An assistant can use a browser of its own, owned by Hutch: a headless Chrome
with a profile folder for that assistant alone, driven through Hutch's agent
bridge. It is not the person's own browser and has none of their sign-ins.
This is isolation level 0, the safer default for open question 3. ZeroClaw's
own `browser` and `screenshot` tools stay unoffered (M0).

## What runs

| Part | Version | Where |
| --- | --- | --- |
| agent-browser (`vercel-labs/agent-browser`), MCP mode | 0.45.1, pinned by SHA-256 per platform in `computer/backend.rs`; `AGENT_BROWSER_VERSION` in `versions.rs` | copied into `<app-data>/computer/bin/agent-browser-0.45.1` at install |
| Chrome for Testing | any build; its SHA-256, size and modification time are recorded at install | stays where it is installed |

Install once:

```
hutch-daemon computer install --source <agent-browser binary> --chrome <chrome binary> [--app-data <dir>]
hutch-daemon computer status [--app-data <dir>]
```

`install` refuses an agent-browser that is not the pinned build for this
platform, and writes `<app-data>/computer/backend.json` (schema
`COMPUTER_BACKEND_VERSION` 1.0.0). Today one platform is pinned,
`linux-x64-gnu`; elsewhere `install` says there is no pinned build.

Before each browser starts, Hutch re-hashes agent-browser and checks Chrome's
size and modification time. Chrome's full SHA-256 is checked once per daemon,
in the background from the moment the daemon starts; the first browser call
waits for that check rather than running without it.

## The tools

An assistant gets a tool only when `bot.tools` grants it as
`hutch.computer_<name>`. The tools reach the model as `hutch__computer_<name>`.

| Tool | agent-browser tool | Class sent to the gate |
| --- | --- | --- |
| `computer_open {url}` | `agent_browser_open` | Network on that address (http and https only, no user name or password in it) |
| `computer_snapshot` | `agent_browser_snapshot` | Read on the page shown now |
| `computer_click {ref}` | `agent_browser_click` | a link: Network on the link's address; anything else: the class of its label (below), Network otherwise |
| `computer_fill {ref, text}` | `agent_browser_fill` | Network; refused before the gate for a secret field |
| `computer_press {key}` | `agent_browser_press` | Enter is Send; other keys Network |
| `computer_back` | `agent_browser_back` | Network |

`ref` must be one of the refs on the last snapshot Hutch read; anything else
is refused before the gate. Hutch builds the selector itself, so a model
cannot pass agent-browser a selector or a script.

Labels are matched as whole words (`classify.rs`):

- **Pay:** pay, buy, purchase, checkout, check out, place order, order now, subscribe, donate, confirm payment, complete purchase
- **Sign:** sign, e-sign, esign, signature, agree and sign
- **Delete:** delete, remove, erase, deactivate, close account, cancel account
- **Send:** send, post, publish, submit, reply, comment, share, invite, tweet

Pay, Sign and Delete are then refused at the tool path whatever the policy
says (`policy/carve_out.rs`). Send parks for approval, and always parks in
unattended runs (open question 2). Network on a host in the policy's domain
allowlist with `auto_allow` runs; without `auto_allow` it parks; a host not
in the allowlist is denied before any request leaves. A private address such
as `127.0.0.1` needs `"private": true` on its allowlist entry.

### Secret fields

After every snapshot Hutch runs one fixed script of its own (never one a
model wrote) that lists the page's password, card and one-time-code inputs.
`computer_fill` is refused on those fields, on any field whose name is a
secret word (password, passcode, PIN, verification code, card number, CVV
and the like), and on every field of a page whose check did not answer.
Typing a secret stays the person's step.

### Page text is data

A snapshot reaches the model inside
`<untrusted-page url="...">…</untrusted-page>` with a line saying the text is
the page's own and the task is the person's message; a closing tag inside the
page is defused and the text is capped at 40 KB. The gate's intent is the
person's message or the routine's instruction, never the page.

## One browser per assistant

- The browser belongs to one run at a time. Another live run of the same
  assistant gets `409 browser_busy`; once the holding run has ended, the next
  run takes it over.
- Its files live under `<app-data>/computer/`: `profiles/<bot>` (mode 0700),
  `homes/<bot>`, `run/` (agent-browser's socket and pid files), `logs/<bot>.log`.
- The child runs with a cleared environment (no provider keys, no proxy
  settings), `PATH=/usr/bin:/bin`, and Chrome's sandbox on. Hutch passes
  `--no-sandbox` only when it runs as root, where Chrome refuses its sandbox.
- Each step has a limit: agent-browser is asked to give up after 40 seconds
  and Hutch waits at most 45. A step that does not answer ends the browser.
- A browser idle for 5 minutes is closed, and agent-browser's own idle limit
  is set to the same 5 minutes. The profile stays.
- Closing asks agent-browser to close; whatever is still running after that
  (a stalled step, or a browser left by a Hutch daemon that stopped without
  closing it) is stopped with its whole process session. agent-browser's
  background process starts its own session and Chrome stays in it, so the
  session holds that browser and nothing else. Hutch stops it only when the
  pid file still names the installed agent-browser binary.
- Chrome listens for DevTools on a random loopback port, never a pipe
  (open question 7: agent-browser 0.45.1 has no pipe mode). The port is
  reachable only from this computer, and the profile folder is private.
- Session start and close are recorded on the run (`computer session
  started`, `computer session closed` with the reason). No screenshots are
  taken at level 0.

## A bug this found

agent-browser reports a 64-bit unsigned `launchHash`. Hutch's JSON parser
refused integers past `i64`, so about half of all browser starts produced an
answer Hutch could not read, and the call waited until it ran out of time.
The parser now keeps such an integer as a float, as `Json::from(u64)` already
did, and the browser client fails a call on a line it cannot read instead of
skipping it.

## Tests

- `computer::classify_tests`, `computer::observe`, `computer::reap` and
  `computer::backend` unit tests, and `json::tests` for the large integer.
- `computer_backend_real` (ignored; needs `HUTCH_AGENT_BROWSER_BIN` and
  `HUTCH_CHROME_BIN`): the real agent-browser and Chrome read a page, refuse
  its password field, allow its name field, and leave no Chrome behind; a
  browser left by a daemon that stopped without closing is stopped when the
  next one starts.
- `computer_real` (ignored; also needs `HUTCH_ZEROCLAW_BIN`): on the pinned
  ZeroClaw, a run opens an allowlisted page, reads it wrapped as untrusted,
  and clicks Save draft (the page server receives `POST /save`); a second run
  asked to click Place order is classed Pay and refused at the tool path
  (no `POST /order` reaches the server, though the page itself asks for it);
  a host outside the allowlist is denied and never fetched; no browser
  outlives the daemon.

## Not in this milestone

- Pins for macOS and Windows agent-browser builds (only `linux-x64-gnu`).
- The person's own browser or desktop (levels 1 and 2).
- Downloads, uploads, tabs and screenshots.
- The desktop and terminal screens for browser use (M4).
