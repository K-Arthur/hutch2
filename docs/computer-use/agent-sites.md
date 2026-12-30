# Per-assistant allowed sites

The Phase 0 assessment says each assistant's capability grant holds its own
allowed domains, changed only by the person. This slice builds that for the
level 0 browser: the global policy's domain allowlist stays the source of
truth, each assistant gets a list in its own capability grant, and the browser
can reach a site only when **both** lists allow it.

## How the two lists combine

- **Narrow, never widen.** The effective set for an assistant is the
  intersection of the global policy's `allowlists.domains` entries and the
  assistant's own `allowed_domains`: a host must match an entry in both lists.
  An assistant's list can never add a site the policy does not already allow.
- **A site on neither list stays refused.** A site in only one list is also
  refused: policy-only sites are refused because the assistant's grant does
  not cover them, and grant-only sites are refused because the policy does not
  cover them. An empty list refuses every site (fail closed).
- **Matching.** Each side matches an exact host, or the host and its
  subdomains when `include_subdomains` is true. Both must cover the exact host
  the browser is trying to reach. A grant with `include_subdomains: true`
  cannot widen an exact-host policy entry, and a policy entry with
  subdomains cannot widen an exact-host grant.
- **The policy keeps its controls.** `auto_allow` (read/network without asking
  vs asking first), `private` (private-host opt-in) and the action class
  remain the global policy's decisions. The assistant's grant has no
  `auto_allow`, `private` or class override. Reading a page still goes ahead
  when both lists cover it; sending still parks; paying, signing and deleting
  remain refused at the tool path.

## Where it is stored

The list lives in the assistant's capability grant, the same person-owned
config file that holds its tool list:

`<app-data>/bots/<id>.json`, schema `1.3.0`:

```json
{
  "schema_version": "1.3.0",
  "id": "research",
  "tools": ["hutch.computer_open"],
  "allowed_domains": [
    { "value": "shop.example.com", "include_subdomains": true, "added_at": "2026-12-20T09:00:00Z" }
  ]
}
```

`allowed_domains` is bounded at 200 entries, normalized to lowercase bare host
names or IP literals (no scheme, path, port, user name, wildcard or control
characters), with no duplicate host. Schema `1.2.0` and older configs still
load and are written at `1.3.0` on their next save. Bot packages do not carry
the list (installing a package never changes policy or grants), while cloning
an agent copies its grant like its tools; both remain person actions.

Only the person can change it: the routes below are behind the daemon bearer
token, and the agent bridge offers none of them. The list is read fresh on
every policy decision and every browser proxy connection, so adding or
removing a site takes effect without restarting a daemon or an open browser.

## How it reaches the gate

1. **PolicyGate.** Each run context loads the assistant's `BotConfig`
   (`bot_scope`/`bot_scope_strict`) and carries its domains as
   `hutch_policy::DomainGrant`s. For a `hutch.computer_*` action, the gate
   passes them as `CheckInput.allowed_domains`; the policy engine's
   `domain_block` refuses a host not covered by the grant before the global
   domain allowlist decides `allow`/`park`/`deny`. A missing grant is treated
   as an empty grant for browser actions, so a browser tool call cannot skip
   the check. Non-browser tools such as `web_fetch` keep the existing global
   policy behaviour.
2. **Browser egress proxy.** `BrowserProxy::start` is given the assistant id.
   Every HTTP/CONNECT request (subresources, redirects, fetch/XHR and
   WebSocket tunnels) reloads `policy.json` and the assistant's `bots/<id>.json`
   and refuses a host unless both cover it, in addition to the existing
   private-address, DNS and asking-first checks.
3. **Routes (C1 `1.21.0`).** `GET /v1/agents/{agent}/computer` returns the
   assistant's `allowed_sites`, each with `allowed_by_policy` and the matching
   policy flags, or `policy_unavailable`. `POST .../computer/sites` adds or
   updates a site and `POST .../computer/sites/remove` removes one; both need
   an `Idempotency-Key` and serialize through the scheduler lock.

## Screens

- **Desktop agent > Computer access (Figma AG04, AG05).** The Allowed sites
  card lists the person's sites with their scope and added date ("and its
  subdomains · added 20 Dec", "exact host · added 18 Dec"), an Add site
  button opening a domain + "Also allow its subdomains" dialog, and an
  ellipsis button per row to remove it. A site not in the policy is stored
  but marked "not in your policy, so stays refused". The card footer says
  any other site is refused and that a site must be on both lists. The add
  and remove controls are absent for archived or read-only agents.
- **Terminal Settings · Computer use (Figma screen 63).** The agent access
  panel shows the assistant's sites and `n` opens an add-site overlay: type
  the host, tab toggles subdomains, enter sends it with the terminal's key,
  and the daemon's refusal stays in the overlay. Esc closes without sending.

## Edge cases covered

- Empty, whitespace-only, scheme/path/port/user/wildcard, leading/trailing
  dot, empty label, overlong label or host, non-ASCII and control-character
  hosts are refused (`422 invalid_domain`).
- Duplicate host updates the existing entry's scope rather than adding a
  second; >200 entries refused (`422 too_many_sites`); unknown body fields
  refused (`400 invalid_body`); missing or short Idempotency-Key refused; an
  unknown agent is `404 unknown_agent`.
- A private host still needs a global `private: true` entry; a grant-only
  private host stays refused.
- Policy unavailable (`policy.json` missing or malformed) refuses every site
  in the gate and proxy and shows the reason in the screens; editing a grant
  cannot work around an unreadable policy.
- Replay of an add/remove key changes nothing. Concurrent browser requests
  and policy decisions read the current files, so removal applies to the next
  request; already-open pages still go through the proxy for new traffic.
- Subdomain suffix lookalikes (`shop.example.com.evil.test`) never match.

## Tests

- `policy/tests/agent_domains.rs`: intersection/narrowing matrix, empty
  grant, grant-only and policy-only sites, subdomain and exact-host
  combinations, lookalike suffix, and a read action needing both lists.
- `daemon/tests/bot_domains.rs`: host validation, grant matching, legacy
  schema refusal of the new field, round-trip at `1.3.0`, duplicate and
  oversized lists.
- `daemon/src/computer/proxy_tests.rs`: the egress proxy refuses a host
  missing from either list, refuses a missing assistant grant, and allows a
  host on both lists.
- `daemon/tests/scheduler/computer.rs`: add/replay/remove through a real
  daemon process, policy mismatch stored but `allowed_by_policy: false`,
  validation and key refusals, unknown agent, and the schema file check.
- `clients/desktop/web/tests/computer.test.js`: the AG05 card, add/remove
  attributes, added dates, policy-blocked wording, read-only controls and
  escaping.
- `clients/tui/tests/t11_computer.rs`: `n` opens the add-site overlay, tab
  toggles subdomains, enter sends the keyed command, the daemon refusal stays
  in the overlay and success closes it.
- Ignored real-browser/engine suites (`computer_backend_real`,
  `computer_perf_real`, `computer_real`) create the assistant's grant for
  their loopback host; `computer_real` also proves a host on neither list is
  denied before the browser opens.

## Verification

- **Figma inspected (file `lqUxHTLyVIWyqEMw2Fwo1G`):** AG04 `1038:59849`
  (browser off), AG05 `1039:59969` and its Allowed sites card `1039:60287`
  (rows, scope, added date, Add site button), Spec AG05 `1039:60355`, and
  terminal screen 63 `1054:11356`.
- **Real engine and real browser** (2026-12-29, pinned ZeroClaw
  `zeroclaw-6c78ba59bce6`, `agent-browser-0.45.1`, `/usr/bin/chromium`):
  `computer_real -- --ignored --test-threads=1` passed all 3 tests:
  - `a_host_that_is_not_allowlisted_is_never_opened` (a host on neither list
    is denied and no request reaches the page server);
  - `a_policy_host_missing_from_the_agents_grant_is_never_opened` (a host
    the policy allows but the assistant's grant does not is denied and never
    fetched);
  - `a_save_click_on_an_allowed_host_runs_and_place_order_is_refused_as_paying`
    (a host on both lists opens, snapshots and clicks Save through the real
    engine and browser, and Place order is refused as paying).
- **Real daemon process:** `scheduler::computer_sites` (4) and
  `scheduler::computer` (8) passed against a live daemon; `computer_sites_gate`
  (2) passed against the real `PolicyGate` and store; `hutch-policy` and
  `hutch-daemon --lib proxy` passed, including the new grant intersection and
  egress proxy tests; 496 desktop web tests passed, including 6 computer
  screen tests.
- **Gate:** `./scripts/check.sh` (with `HUTCH_VAULT_MASTER_KEY` and
  `HUTCH_CREDENTIAL_STORE=file`, required by the vault tests in this headless
  environment) passes format, clippy, typecheck, size limits, dependencies,
  contract versions and performance harness. The unit-test step reaches two
  pre-existing stale credential test helpers on `origin/main` (`40bcd25`:
  `tests/setup_routes/provider_keys.rs` and
  `tests/telegram_approvals_support/mod.rs` still write plaintext
  `secrets/credentials.json`, which the merged Vault slice replaced with the
  encrypted fallback); that is outside this slice and unchanged. Every test
  this slice adds or touches passes, and the scheduler run had 43 passed.
- **Not verified:** no Tauri desktop visual review of the changed Agent >
  Computer access tab under a live display against AG04/AG05 (only the web
  render tests and the real daemon routes were run), and no interactive
  terminal session against a live daemon for the new `n` overlay (its frame,
  key dispatch and daemon refusal/success paths are unit tested, and the
  daemon route is exercised by the scheduler tests). No macOS or Windows
  host was available.
