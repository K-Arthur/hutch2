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
| `computer_fill {ref, text}` | `agent_browser_fill` | Network; refused before the gate for a secret field; text is at most 10,000 characters |
| `computer_press {key}` | `agent_browser_press` | Enter, Return, NumpadEnter, Space and Spacebar (also with modifiers, any case) are Send; other allowed navigation/editing/function keys are Network; key at most 64 characters, no control characters. Printable text keys and clipboard chords (`Control+v` etc.) are refused before the gate, so text must use `computer_fill`, which refuses secret fields |
| `computer_back` / `computer_forward` / `computer_reload` | `agent_browser_back` / `_forward` / `_reload` | Network on the current page |
| `computer_scroll {direction?, amount?, ref?}` | `agent_browser_scroll` | Network on the current page; an optional `ref` must be on the last snapshot |
| `computer_select {ref, values, by?}` | `agent_browser_select` | Network on the current page; secret or unchecked fields are refused like fill |
| `computer_wait {for, ...}` | `agent_browser_wait_for_text` / `_selector` / `_load` / `_ms` | Read on the current page; `selector` uses a ref from the last snapshot, `ms` is at most 10 seconds |
| `computer_tabs {action, url?, tab?}` | `agent_browser_tab_list` / `_new` / `_switch` / `_close` | `list` is Read; `new` is Network on the new http/https address; `switch` and `close` are Network on the current page |
| `computer_upload {ref, files}` | `agent_browser_upload` | Send on the current page; only regular files inside the policy workspace, at most 5 files and 25 MB each |
| `computer_download {ref, name?}` | `agent_browser_download` | Write on the new file under `<app-data>/computer/downloads/<assistant>/`; parks like any write outside the workspace |

The browser helper runs with `mcp --tools core,debug` so its typed upload and
download tools are available. Hutch only calls the fixed tool names in this
table; the extra debug tools are never offered to an assistant.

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

### The browser's own traffic is allowlisted too

The tool gate judges actions, not what a page itself asks the browser to
fetch. Each browser session therefore runs behind a loopback HTTP proxy that
Hutch starts with it (`computer/proxy.rs`, `computer/proxy_policy.rs`) and
that every browser request goes through, including subresources, fetch/XHR,
redirects and WebSocket tunnels:

- Only hosts in the same policy domain allowlist are reachable, with the
  same exact/subdomain matching and class/private checks as the gate. A host
  outside the list, a private DNS result without `"private": true`, and a
  policy that cannot be read all fail closed with `403`.
- A host whose allowlist entry has `"auto_allow": false` ("asks you first")
  is reachable only after a tool action for that host was approved in this
  browser session (open, a link click, or a new tab); another page cannot
  fetch it without that approval.
- Non-proxied WebRTC is disabled in Chrome and loopback is not exempt from
  the proxy (`AGENT_BROWSER_PROXY_BYPASS=<-loopback>`), so a page cannot use
  localhost or direct UDP to escape the list. agent-browser's own version
  check is disabled (`AGENT_BROWSER_NO_VERSION_CHECK=1`) so the helper makes
  no outside request of its own.
- The profile stays per-assistant; the proxy is per session and dies with
  it.

### Secret fields

After every snapshot Hutch runs one fixed script of its own (never one a
model wrote) that lists the page's password, card and one-time-code inputs.
The script reads through native `Document`/`DocumentFragment` methods and
prototype getters, walks open shadow roots and same-origin frames, and fails
closed when a page replaced those built-ins, contains a frame it cannot
inspect, or is too large to check safely. `computer_fill` is refused on those
fields, on any field whose name is a secret word (password, passcode, PIN,
verification code, card number, CVV, secret/API/private key, token, recovery
or backup code, seed phrase, SSN, IBAN, routing/account number and the
like), and on every field of a page whose check did not answer. If a
protected input has no label Hutch can match to a snapshot ref (an unlabeled
password box, say), every field on that page is treated as protected rather
than guessing which ref it is. Typing a secret stays the person's step.

### Page text is data

A snapshot reaches the model inside
`<untrusted-page url="...">…</untrusted-page>` with a line saying the text is
the page's own and the task is the person's message; closing tags are
defused case-insensitively, the URL attribute is stripped of quotes, angle
brackets and newlines, and the text is capped at 40 KB. The gate's intent is
the person's message or the routine's instruction, never the page.
A snapshot checks the page address before and after reading; if the address
changed while Hutch read it (a redirect during the call), no page text is
returned and the next snapshot is judged against the new address.

## Refs, tabs and revalidation

- Every action that changes the page (click, press, back, forward, reload,
  scroll, select, wait, tab switch/close, upload, download) drops the refs
  from the last snapshot. The model reads the page again before its next
  ref action, so a ref never points at a page that has moved on.
- `computer_tabs list` returns tab titles and addresses wrapped as
  `<untrusted-page>`: they are page data, not instructions.
- An approved action is revalidated against the page before it runs. Element
  actions read a fresh snapshot first and compare role, name, destination
  and the whole judged action; other actions refresh the address. If the page
  now shows a different action, the call is refused as stale
  (`denied_invalid_request`) and its refs are dropped. It never runs against
  the new page.
- An upload reads only canonical regular files inside the policy workspace
  (no symlink escape, at most 5 files and 25 MB each) and always classifies
  as Send, so a person approves it and no standing rule can.
- A download writes one new file under
  `<app-data>/computer/downloads/<assistant>/`, mode 0600, with a plain file
  name only (no path separators or leading dot). A name that already exists
  as a file or symbolic link is refused; after the browser writes, the path
  must be a regular file (not a symlink). Files over 50 MB are removed and
  the call fails. The result carries the name, size and SHA-256 and says the
  file is untrusted data; Hutch never opens or runs it.
- Profile, home, socket, log and download folders must be plain directories;
  a symbolic link planted where a private folder belongs is refused.
- Stopping an assistant's browser while a step is in progress marks it as
  closing until its process really exits: a new browser for that assistant
  gets `409 browser_busy`, profile clearing gets `409 browser_open`, and the
  session list/profile reads keep the browser open until cleanup finishes.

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

- `computer::classify_tests`, `computer::observe`, `computer::reap`,
  `computer::backend`, `computer::security_tests` and `computer::proxy`
  unit tests, and `json::tests` for the large integer: secret-field
  matching, bounded fill/press, download symlink refusal, private-folder
  symlink refusal, proxy allowlist/private/DNS/asking-host checks.
- `computer_backend_real` (ignored; needs `HUTCH_AGENT_BROWSER_BIN` and
  `HUTCH_CHROME_BIN`): the real agent-browser and Chrome read a page, refuse
  its password field, allow its name field, select, scroll, wait, switch and
  close tabs, upload a workspace file, download into the assistant's folder,
  prove a page script can fetch its own allowed host while a fetch to an
  unlisted `localhost` is blocked by the proxy, run two assistants in
  separate browsers and stop each, and leave no Chrome behind; a browser left
  by a daemon that stopped without closing is stopped when the next one
  starts.
- `computer_perf_real` (ignored; same binaries): cold open, first snapshot,
  snapshot/fill/scroll/click latency, browser tree RSS, idle CPU and cleanup
  time from the real browser.
- `computer_real` (ignored; also needs `HUTCH_ZEROCLAW_BIN`) covers the real
  engine with the same policy and proxy.
- `daemon/tests/qa_adversarial` (ignored; same binaries): printable characters
  and clipboard chords refused on `press`, Space parks a focused destructive
  button as Send, card fields in open shadow roots, same-origin iframes and
  pages that replace `querySelectorAll` are refused, and two assistants do not
  share cookies.
- `daemon/tests/scrub_carveouts` checks that a parked call whose target
  changed while it waited is refused before its executor runs.
- `daemon/tests/computer_real.rs` (ignored; also needs `HUTCH_ZEROCLAW_BIN`): on the pinned
  ZeroClaw, a run opens an allowlisted page, reads it wrapped as untrusted,
  and clicks Save draft (the page server receives `POST /save`); a second run
  asked to click Place order is classed Pay and refused at the tool path
  (no `POST /order` reaches the server, though the page itself asks for it);
  a host outside the allowlist is denied and never fetched; no browser
  outlives the daemon.

## Not in this milestone

- Pins for macOS and Windows agent-browser builds (only `linux-x64-gnu`).
- The person's own browser or desktop (levels 1 and 2).
- Screenshots (level 0 still takes no pictures).
