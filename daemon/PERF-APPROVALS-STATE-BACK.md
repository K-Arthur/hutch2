# Approval state state-back (PERF-APPROVALS)

Minted December 18, 2026 from the performance review brief: approvals state
that does not re-project the whole history. Built on branch
`agent/perf-approvals-state` cut fresh from `origin/main` at `0079bd0`; the
shared checkout was left untouched.

## Base and freshness

- Branch `agent/perf-approvals-state` from `origin/main` `0079bd0`.
- Write set is `daemon/` only. Dependencies unchanged (`./scripts/check_deps.py`
  reports 7 declared third-party dependencies, none added).
- `./scripts/check.sh` ALL CHECKS PASSED on the final tree (1089 files,
  7 third-party dependencies, none added). Fresh results are in
  [`PERF-APPROVALS-RESULTS.json`](PERF-APPROVALS-RESULTS.json) and
  [`PERF-APPROVALS-RESULTS.md`](PERF-APPROVALS-RESULTS.md), measured against
  `docs/performance/2026-12-18-baseline.json` (PERF-BASELINE).

## Design

1. **Maintained approval projection in the store's append path.** The store
   already maintained `seq`, run start/end and spend totals on every append.
   `ApprovalIndex` (in `src/policy/projection/index.rs`) now does the same for
   approvals: `Store::open` folds the existing transcript once, and
   `write_record` folds every appended record in store order. No operation
   reads the transcript again to list, look up or decide an approval.
2. **One projection semantics, two entry points.** `project_approvals(records,
   now)` keeps its pure-function contract for callers that already hold a
   record slice; it builds an `ApprovalIndex` and snapshots it. The index folds
   the same decisions, policy meta, legacy policy/raw meta, intent flags, run
   backends, expiry-at-read and terminal records. Later-arriving meta, flags,
   backends or decisions refresh the affected entry, so order does not change
   the result.
3. **Lookup is O(1), filtered lists read only the filtered bucket.** Entries
   are keyed by approval id and partitioned into state buckets (pending,
   approved, denied, expired, withdrawn). `get` is one map lookup plus the
   effective expiry check at `now`; `all(Some(Pending))` reads only the pending
   bucket; `all(Some(Expired))` reads pending+expired; long-decided approvals
   are not scanned. Unfiltered `all(None)` returns approvals in request order.
   Reconcile candidates are only pending approvals (including due expiry) plus
   proposals awaiting terminal disposition, so a long-decided backlog does not
   tax the reconcile pass either.
4. **Waits are woken, not polled.** `PolicyQueue` keeps a notification
   generation behind a mutex and a `Condvar`. The store calls append listeners
   after each relevant append (approval records, run end, legacy policy/intent
   records); the queue listener bumps the generation and wakes waiters.
   `wait_for` blocks on the condvar only until the decision, run end, daemon
   stop/withdrawal or the earliest of the wait deadline and `expires_at`, and
   reads the maintained state on wake. `PrivateRuns` gets the same generation
   plus condvar wake for private approvals. The approvals long-poll route
   reads the generation, reads the approval's maintained state, and waits on
   the change condvar instead of sleeping 50 ms and re-projecting.
5. **Supervisor and routes use direct reads.** `PolicyGate::approval` and
   `Supervisor::approval` look up one approval directly (after the scoped
   reconcile), and the routes list/get/decide use the maintained state.
   `Store::run_terminal` answers run-ended checks from the store's maintained
   `started`/`ended` sets instead of re-projecting run records.
6. **Idle scheduler tick.** Research found one more full-history scan behind
   the 60-second parked-wait CPU number: the scheduler runner called
   `Store::records()` every 250 ms. The store now maintains the small
   scheduler/watcher/digest/brief unmapped record subset on the same append
   path, and the idle tick reads that subset; daily digest/brief composition
   still loads the full transcript only when actually due. This was required
   to meet the brief's near-zero idle CPU bar (post-fix soak CPU is 0.6%).

## Semantics, edge cases and failure paths

- Decision behaviour is unchanged: `PolicyQueue::decide_with_rule` still holds
  the transition lock, refuses unknown/expired/already-resolved approvals with
  the same messages, appends one `approval.decided`, and returns the updated
  approval. Concurrent decisions still produce one waiter success and one
  refusal; idempotency and phone-origin checks are untouched.
- `approval.requested` records for the same id keep first-wins lookup (a
  duplicate request does not rewrite the existing approval).
- Malformed or legacy records are folded with the same guards as the previous
  projection: missing payload/id/decision fields are ignored, legacy
  `hutch:policy` raw state/decision meta and `hutch:intent` flags are
  honoured, and invalid expiry timestamps fail closed as expired.
- Expiry is derived at read time and still recorded by reconcile/wait when due;
  `resolved` tracks whether a terminal record exists so write-once terminal
  records are not duplicated.
- Failed appends do not update the index or notify listeners. Appends notify
  after the store lock is released; listeners never call back into the store.
- A daemon restart rebuilds the maintained state from the transcript once at
  `Store::open`; there is no separate cache file or migration.
- Private approvals never reach the transcript store; their generation and
  wait path stay in memory and produce no records.

## Call-site research

Converted: `PolicyQueue::get/all/decide/wait_for/resolved/run_ended`,
`PolicyGate::approvals/approval/wait_for/reconcile` (reconcile now pending and
unsettled proposals only), `Supervisor::approvals/approval`, approvals list,
single lookup, decision route and long-poll, private approval wait/change
notification, and the idle scheduler tick.

Not converted (named, intentionally left):

- `daemon/src/brief/approval.rs` and `daemon/src/scheduler/digest.rs` /
  `digest_run.rs` still call `project_approvals` because they run inside the
  daily brief/digest composition that already loads the transcript for the
  window.
- `daemon/src/channels/records.rs::pending_approvals` and
  `daemon/src/channel/ingest/tools.rs::take_approval` scan records for channel
  job rendering and run-ingest correlation, not the approvals routes.
- `daemon/src/store/read.rs::scan_run` derives `pending_approval_id` per run
  view for run list/detail; that is the PERF-STORE read-model ground.
- Proposal-only helpers in `daemon/src/proposals/records.rs`
  (`find_proposed`, `dispose_for_approval`, `is_disposed`) still scan store
  records when a skill/memory proposal is submitted, decided or disposed.
  Ordinary approval decision/list/lookup paths do not touch them; they remain
  a candidate for a proposals index.

## Tests named

- `daemon/tests/approval_state.rs`:
  `parked_run_wakes_on_decision_and_long_poll_returns_when_it_lands`,
  `concurrent_decisions_land_exactly_once_and_a_wait_wakes`,
  `a_parked_wait_wakes_on_run_end`.
- `daemon/src/policy/projection/index/tests.rs`:
  `later_meta_flag_backend_and_decision_refresh_the_request`,
  `expiry_is_effective_without_recording_and_legacy_state_wins_as_terminal`,
  `pending_bucket_does_not_scan_decided_backlog`.
- Existing `cargo test -p hutch-daemon --test approvals --test policy_gate
  --test policy_records --test skill_proposals --test scheduler` all pass,
  including decision-once, expiry, withdrawal and proposal disposition tests.

## Results

Fresh 60-second parked-approval soak: 0.35 s daemon CPU (0.6%) versus baseline
10.81 s over 10.7 s (101.0%). `GET /v1/approvals` medians 24.864 / 24.785 /
24.703 ms across 1,000 / 2,000 / 4,000 fixture records (baseline 49.459 /
56.419 / 79.838 ms; log-log slope -0.005 versus 0.345).
`GET /v1/approvals/{id}` medians 25.131 / 25.214 / 25.057 ms (baseline 30.226 /
49.706 / 78.164 ms; slope -0.002 versus 0.685). Decision medians 25.603 /
25.514 / 25.413 ms (slope -0.005). Pending-list polling during the soak:
median 3.562 ms, p95 7.209 ms (baseline 434.248 / 1065.925 ms). Full numbers
and samples are in `PERF-APPROVALS-RESULTS.json`.
