# policy

The policy layer: the single decision point for proposed actions. It returns
allow, deny, or park-for-approval with the enumerated reason codes defined by
contract C2, and every state change passes through it.

Not here: provider calls, tool execution, daemon internals, or client UI. The
crate is pure decision logic with no third-party dependency; the daemon owns
file I/O, the transcript store and the ACP channel.

## Engine (S1.5, C2)

- `src/engine.rs` runs one check: validate the request, resolve the permission
  profile, evaluate the base policy, apply spend caps, then narrow the result
  through the profile.
- `src/caps.rs` enforces per-run, per-day and per-action-class caps against
  Hutch-computed figures. A missing price is unknown-cost, never zero: an
  unknown figure under a cap parks instead of being admitted for free.
- `src/profile.rs` validates a four-tier permission profile and requires every
  action class to land in exactly one tier. A profile can only narrow policy:
  a barred class or a blocked domain stays blocked even when a manifest marks
  it `reads_freely`. A malformed or missing referenced manifest fails closed.
- `src/standing.rs` applies standing rules with expiry, use counters, scope and
  the C2 send exception; `pay`, `sign` and `delete` are never covered by a
  standing rule.

## Default barred classes

A fresh policy file bars `pay` and `sign` by default, and the fail-closed
config bars the same two. A barred class is denied with
`denied_barred_class`; no approval can authorise it. `sign` is barred for
good: Hutch prepares documents and the person signs. `pay` is barred until
payments can run through a capped, single-purpose credential enforced
outside the model; the caps in `src/caps.rs` still govern the cost-bearing
classes that do run. `delete` is not barred at the gate: it parks for
approval, is never covered by a standing rule, and the daemon's execution
carve-out refuses deletes on tool paths today; the recoverable half of
the split (trash-first, executable after approval, permanent deletes
still refused) is built as its own slice (Dec 28, 2026 decision).
- `src/matching.rs` holds the typed matchers: workspace-confined paths, URL
  parsing, private-host detection, domain allowlists and conservative shell
  command confinement.

## Policy files

The on-disk format is JSON, chosen because C2 is JSON and the daemon already has
a hand-written parser. The policy home is the Hutch app-data directory:

- `<app-data>/policy/policy.json` — `policy_version`, `workspace`, `allowlists`
  (`apps`, `paths`, `domains`, `commands`), `caps`, `barred_classes`,
  `park_ttl_seconds` and `profile_by_bot`.
- `<app-data>/policy/profiles/<profile_id>.json` — one C2 `PermissionProfile`:
  `id`, `bot_id`, the four `tiers`, `narrows_only: true`, `source` and
  `approved_at`.

A missing or malformed policy file fails closed. So does a bot whose
`profile_by_bot` entry points at a missing or malformed manifest.

## Daemon boundary

`daemon/src/policy/` is the boundary. It loads the files, turns an ACP
`session/request_permission` payload into a C2 request (structured `rawInput`
fields first, with the ACP content summary parsed once as a fallback), records
every decision as an explicit `unmapped` C3 record from source `hutch:policy`,
and parks a non-allowed action as an `approval.requested` event. The store assigns the run
sequence; the queue joins decisions by that sequence, never by id. A park waits
for `Supervisor::decide_approval` or the bounded park TTL, then answers ACP
allow or reject. The approval queue is projected from the append-only store, so
it survives a daemon restart.

The CLI exposes the same path for scripted evidence and for S1.6:

```
hutch-daemon policy check --run-id ID --acp-request FILE [--app-data PATH]
hutch-daemon policy decide --approval-id ID --decision approve_once|approve_class|deny
hutch-daemon policy queue [--state pending|approved|denied|expired|withdrawn]
```

## Checks and evidence

- `cargo test -p hutch-policy` — unit and integration tests, including the
  safety pack in `tests/safety_pack.rs` and the widening/malformed-profile
  checks.
- `cargo test -p hutch-daemon --test policy_gate` — park, decision, restart,
  expiry and fail-closed profile behaviour against the real store.
- `cargo test -p hutch-daemon --test policy_caps` — per-run, per-day and
  per-class cap inputs from the store, plus unknown-cost parking from a stored
  unpriced tick.
- `python3 policy/evidence/s0_3_policy.py` — the S0.3 scenario with the real
  pinned ZeroClaw binary and the real engine/queue via the CLI. Artifacts land
  under `~/.cache/hutch-spike/s1.5/`.
