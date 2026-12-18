# Store read state state-back (PERF-STORE)

Minted December 18, 2026 from the performance review brief "daemon store reads
that do not scale with total history". Built on branch `agent/perf-store` cut
from `agent/perf-approvals-state` (`4be64ff`, which carries the PERF-APPROVALS
maintained approval index and wakeups); proof numbers use the PERF-BASELINE
harness at `d68750c` and its `docs/performance/2026-12-18-baseline.json`.

## Base and freshness

- Write set is `daemon/` only. Dependencies unchanged (`docs/dependencies.md`
  untouched; workspace third-party list remains 7).
- Full local gate: `./scripts/check.sh` passes on this tree.
- Fresh results are in [`PERF-STORE-RESULTS.json`](PERF-STORE-RESULTS.json)
  and [`PERF-STORE-RESULTS.md`](PERF-STORE-RESULTS.md), measured against the
  PERF-BASELINE fixtures at 1,000 / 2,000 / 4,000 records with its load gate.

## Design

1. **The store keeps its own append-only record log in memory, chunked for
   snapshot reads.** `Store::open` still parses and validates the transcript
   once; every record is kept as a shared `Arc` in `store/log.rs`, with an
   index of the Arc's belonging to each run. A read clones only the chunk
   header (or one run's list) under the append lock and materializes its own
   `Json` copy after releasing the lock. Doc-level reads therefore never hold
   the store mutex for history-sized work. Appends copy at most one 64-record
   chunk of `Arc` pointers.
2. **Run views are maintained incrementally (`store/run_index.rs`).** Each run
   has a summary updated by every appended record: event cursor, requested /
   decided / resolved approvals, terminal tuple, cost total, channel job chat
   id and start fields. `Store::runs()` and the new `Store::runs_page()`
   project only the requested runs (the C1 route stops at its `limit` before
   building views), instead of re-scanning all records per run. `Store::run()`
   projects only that run's records with the same pure `read::project_run`.
3. **Spend is maintained incrementally (`store/spend.rs::SpendIndex`).** The
   store folds run starts, approval classes and budget ticks into the same
   bucket structure `aggregate_spend` uses, so `GET /v1/spend` clones the
   answer-sized buckets rather than re-aggregating all history. The pure
   `aggregate_spend` function keeps its contract for callers already holding a
   record slice.
4. **Second store handles are seen by syncing the tail
   (`store/reads.rs::sync_tail`).** The transcript stays the append-only
   source of truth; a store that did not write a record reads only the
   complete new lines from its last byte offset and folds them through the
   same index path. That preserves the existing behaviour where one handle
   (for example a CLI or test harness) appends while the daemon holds another
   handle, without re-reading or re-parsing the whole file. Append methods sync
   first so sequence allocation cannot collide with another handle.
5. **Run transcript reads do not touch all history.** `Hub::catch_up` reads the
   one run's snapshot; `Store::run` and transcript/detail/events routes project
   one run; `Store::spend` reads maintained buckets; the route's `run_cap_usd`
   reads the shared policy snapshot.
6. **Config snapshots replace per-request reloads on hot paths.**
   - `policy/snapshot.rs` holds the immutable `PolicyFiles` snapshot behind one
     `PolicySnapshot`, shared by `PolicyGate`, its checker `Router`, the
     channel state and the provider proxy `Router`. A policy file metadata stamp
     also catches direct edits; `PolicyGate::reload` / `PUT /v1/policy/caps`
     and the setup workspace route still swap the snapshot explicitly, keeping
     the existing reload seam.
   - `provider/config_cache.rs::ConfigCache` caches `LoadedConfig`, provider
     maps and `RouterConfig` by generation plus metadata stamp. The router
     config write functions bump the generation, and raw file rewrites move the
     stamp, so config changes apply once on the next read instead of parsing
     files per request.
   - `ChannelState` carries the store, policy snapshot and config cache
     directly; `GET /v1/bots`, `/v1/providers/keys`, `/v1/private/model`,
     `/v1/housekeeping/routes` and router provider paths use those snapshots.

## Judgement calls (named explicitly)

- **Startup transcript validation: kept in full.** `Store::open` still checks
  the trailing-newline invariant and validates every event and unmapped record,
  failing closed on a corrupt transcript before the daemon serves. This means
  startup remains linear in total history (fresh startup medians 24.3 / 40.4 /
  69.0 ms at 1,000 / 2,000 / 4,000 records in the results file, versus
  baseline 33.0 / 59.5 / 110.5 ms), but it is a one-time cost and avoids
  trusting unchecked history in the maintained read model.
- **Public contract: unchanged.** No C1 response shape changed; the two new
  store methods (`spend`, `runs_page`) are additive Rust APIs, and the existing
  `Store::run`, `Store::runs`, `Store::records` signatures are preserved.
- **Durability window: none introduced.** `write_record` still writes the
  record line and calls `flush` + `sync_data` per record before observing it
  in the read state; failed writes update nothing. Appends stay flat under
  concurrent reads because the maintained updates are per-record and reads
  snapshot outside the lock, not by relaxing fsync.

## Edge cases and failure paths

- Empty store returns empty records, runs and spend aggregation; a missing
  transcript is created empty at open.
- Partial trailing record on open is refused; a partial line appended by
  another handle is left unconsumed until its newline arrives, then parsed
  once.
- Unknown/unpriced cost ticks keep `Total`'s known-vs-unknown semantics in both
  the run summary and the maintained spend buckets; zero ticks remain a known
  zero.
- Malformed record from another handle fails the read with the store's JSON or
  validation error instead of silently serving partial state.
- Failed append sets `inner.failed`, does not add the record to the log or
  indices, and leaves existing reads intact.
- Store-scoped records without a `run_id` are kept in the all-records log and
  ignored by the per-run index.
- Config cache miss, malformed config, or missing router/provider file returns
  the same errors as the previous on-demand loaders; raw edits and explicit
  reloads both invalidate the snapshot.

## Tests named

- `daemon/tests/read_scaling.rs`:
  `second_handle_appends_reach_maintained_reads_and_reopen_agrees` (tail sync
  and reopen equivalence across runs, detail, spend and records),
  `appends_complete_while_heavy_reads_run_concurrently` (four concurrent
  readers over runs/detail/spend/records while 40 appends land); and the
  ignored manual measurement `measure_append_latency_with_concurrent_reads`
  in `daemon/tests/read_scaling_measure.rs`.
- Existing daemon suites pass, including `transcript_store`,
  `transcript_read`, `transcript_rollups`, `spend_route`, `approval_state`,
  `approvals`, `intent_checker`, `context_management`, `setup_routes`,
  `provider_router`, `private_run` and `scheduler`.
