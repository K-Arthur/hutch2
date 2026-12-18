# ARDEN-OUTBOX state-back: durable phone outbox

Adopted from the Arden research brief on December 17, 2026 and dispatched
December 18, 2026. The brief did not name a mechanism; this records the design
chosen after reading the shipped S3.1b through S3.6 mobile code, the tests that
prove it, and two places where the shipped code differs from the brief's
assumptions.

## Base, freshness and write set

- Branch `agent/arden-outbox`, cut from `origin/main` at
  `0079bd023aa761fb36202ed5a9a9a93457073f6a`. Local HEAD before the cut was
  `bbbecb87ade8` on `agent/desktop-design-completion` (10 commits behind
  `origin/main`); nothing was built on the stale tree.
- Write set: `clients/mobile/` only. No daemon, desktop, TUI, contract or root
  document changed; no new third-party dependency was added.
- The daemon already enforces idempotency and replay for decisions through C1's
  `Idempotency-Key` (`approval_keys`), the signed-decision nonce cache and the
  persisted approval state, so no new daemon acknowledgement or dedupe field was
  needed. Decisions still use the shipped signed `POST
  /v1/approvals/{id}/decision` shape.

## Design chosen

### One durable model, two runtimes that need it

The phone has two real decision runtimes: the Tauri Rust commands (in-app sheet,
chat send, run cancel, stream watch) and the cold Android `BroadcastReceiver`
(lock-screen Approve/Deny, which runs without the Tauri Rust runtime). Both use
the same contract; each has a small app-private durable store because the cold
receiver cannot call Rust.

**Store and ordering.** The Rust store is
`<app data>/mobile/outbox.json`, written by temp file + `fsync` + atomic rename
before any send attempt. It holds `pending` items in submission sequence order,
an `answered` map keyed by approval id, and a monotonic `next_seq`. Each item
carries a stable `Idempotency-Key` generated at enqueue time; it never carries
the channel token or base URL. `send_message` and `cancel_run` also pass input
validation before enqueue, so malformed ids/prompts never enter disk.

**Flush and exactly-once.** `flush` walks pending items strictly FIFO. A
delivered or terminal-refused item is removed and the file saved before the next
item; for decisions the answered map records the outcome atomically in the same
save. A retryable result (`status 0`, 408, 429, or 5xx) keeps that item at the
head and stops the pass, so later items wait in order. A second decision for an
already-answered approval is refused locally (`AlreadyAnswered` →
`decision_replayed`) and never reaches the transport; a duplicate pending
decision is reused rather than appended. The stable key is resent on every
retry, so a lost acknowledgement reaches the daemon's existing idempotency
replay instead of applying twice. A background worker started in `lib.rs` polls
every two seconds while paired and flushes pending items when the daemon
answers again; commands also flush inline when submitted.

**Signing is unchanged.** The Rust outbox stores only the decision intent
(approval id, decision, standing-rule fields). At delivery it calls the shipped
`hutch_push::decide_signed` bridge; Kotlin `DecisionClient` still signs the
canonical `hutch-approval-v1` message with the device key and a fresh timestamp
and nonce. The only wire addition is `idempotencyKey` on `DecideRequest` /
`DecideArgs`, which supplies the persisted key instead of generating a new one
per attempt.

**Offline in-app decisions.** S3.5 re-reads `GET /v1/approvals/{id}` before
confirming. `get_approval` and `decide_in_app` now cache the last public
approval record atomically in `<app data>/mobile/approvals/<id>.json` (never
private records). When the daemon is unreachable, the cached pending record is
used to keep the offered-option/private checks, and confirmation is forced
regardless of the local confirmation mode. A queued decision returns
`state: "queued"` and the receipt sheet says it is saved and will send once;
the daemon still fails closed on expiry or an already-decided approval.

**Cold lock-screen decisions.** `DecisionOutbox.kt` persists pending decisions
and the answered set in app-private SharedPreferences using synchronous
`commit()` before any network call, flushes FIFO with one stable key per item,
and records delivered/refused answers so a second tap cannot resend. It
schedules a platform `JobScheduler` job with `NETWORK_TYPE_ANY`
(`DecisionOutboxJobService`) when items remain, so delivery resumes when
connectivity returns even when the app is not open; the Rust worker also calls
the native `flushOutbox` command while the app lives. Unpair clears both
outboxes, the approval cache and stream cursors.

**Stream cursors.** The S3.4 watch already reconnected with the last `run_seq`
in memory. The gap was durability across an app kill and replay filtering. Each
run now persists its cursor atomically in
`<app data>/mobile/streams/<run_id>.json`, resumes from
`max(requested, stored)`, saves each accepted record before emitting it, and
drops any record whose `run_seq <= last` even if a server replays it. The
request still uses the existing C1 `?after=<run_seq>` cursor.

**Offline commands in the shell.** Chat send and Stop are no longer disabled
when the cached view is offline; they submit through the outbox and show a
saved-to-send notice. This makes the Activity offline vocabulary ("actions
wait") literal instead of only disabling the controls.

## Edge cases and failure analysis

- Empty/missing outbox file: loads as an empty versioned file; `pending_count`
  is 0; clear is idempotent.
- Malformed/foreign version outbox, cursor or cache: rejected with an error,
  never guessed over; tests cover corrupt outbox, corrupt/mismatched cursor and
  corrupt/private cache records.
- Duplicate enqueue while pending: same approval + same decision reuses the
  existing item/key; a conflicting decision for the same approval is refused
  locally. Duplicate after answered returns `AlreadyAnswered` without transport.
- Crash between daemon apply and local save: retry sends the same persisted
  idempotency key; decisions replay from daemon approval state, and the test
  server asserts one applied effect despite two attempts.
- Terminal 4xx refusals (expired, already decided, invalid, gone): removed from
  pending and recorded answered so the phone stops retrying; 408/429/5xx/0
  stop the head and keep it for the next connection.
- Private runs: refused before cache/outbox; cache and Kotlin stores reject
  private prefixes. Prompts in `Send` items are user content stored app-private
  on the phone, never in logs or surfaces; no token or signing key is stored in
  the outbox.
- App restart: outbox, cache, answered set and stream cursors are all read back
  from disk; background flush drains without user action.
- Unpair: clears session, outbox, approval cache, stream cursors and the native
  cold-decision outbox. Re-pair starts clean.

## Tests and evidence

Rust host tests (real files under temp dirs, real loopback TCP server, real
process-style reload from disk) in `cargo test -p hutch-mobile-proof -p
hutch-push -p hutch-secure-storage`:

- `outbox::tests::decision_persisted_before_send_survives_restart_and_delivers_once`
  — writes the decision before the transport runs, kills connectivity (server
  drops the loopback request), reloads from disk, reconnects, asserts one
  accepted delivery and the persisted key, then proves replay flush and a
  second submit send nothing.
- `outbox::tests::lost_ack_retries_the_same_key_without_a_second_apply` — the
  mock daemon applies the decision and drops the response; the retry reuses the
  key and the applied set stays at one.
- `outbox::tests::commands_resend_in_submission_order_and_keep_head_on_retry`
  — send, send and cancel stay in order, head-of-line retry stops the pass, and
  every attempt reuses the persisted key.
- `outbox::tests::permanent_refusal_removes_only_that_item_and_continues`;
  `outbox::tests::duplicate_pending_decisions_and_malformed_files_are_refused`;
  `outbox::tests::retryable_statuses_keep_items_pending`.
- `watch::tests::resume_skips_replayed_sequences_across_restart` and
  `cursors::tests::cursor_survives_reload_and_rejects_tampering` — seeded cursor
  is loaded after restart, request uses `?after=7`, replayed seq 7 is not
  emitted, seq 8 is persisted and the next request resumes at `?after=8`.
- Approval cache round-trip/private refusal and the shipped approval tests.

JS tests (`node --test clients/mobile/tests/*.mjs`, 25 tests): queued receipt
copy in `approvals.test.mjs` and static guards in `tests/outbox.test.mjs` for
the Rust store/answered/ordering/cursor invariants and the Kotlin cold outbox,
receiver and job service. The Kotlin module compiled with Gradle
(`:tauri-plugin-hutch-push:compileDebugKotlin`) against the generated Android
project; the generated tree was moved out before the gate. No live A36 retest
was run in this session.

Gate: `./scripts/check.sh` passed with `ALL CHECKS PASSED` on this head
(format, clippy, typecheck, workspace unit tests, size limits, dependency
manifest).

## What the brief got wrong or left implicit

- **No daemon field was needed.** The brief allowed a small daemon ack/dedupe
  field under contracts if needed. C1 already has idempotent decision replay and
  the daemon already records decided approvals; the missing piece was the phone
  persisting one stable key and an answered set, not a new daemon field. No
  contract change was made.
- **Stream resume already existed in-process.** S3.4's watch already reconnected
  with the in-memory last `run_seq`; the real gaps were persistence across an
  app restart and client-side filtering of replayed sequences, both added here.
- **Cold lock-screen decisions cannot use the Rust outbox.** The broadcast
  receiver runs cold without the Tauri runtime; a native Kotlin outbox with the
  same contract and a `JobScheduler` retry was required.
- **Offline in-app decisions needed the approval cache.** S3.5 re-reads the
  approval before confirmation; without a cached public record an offline tap
  could not pass that check. The cache is used only on `unreachable`, forces
  confirmation, and the daemon remains authoritative on expiry/state.
- **Friction left open:** the daemon's C1 run-create/cancel idempotency maps are
  in-memory. A phone retry after a daemon restart can duplicate a new run even
  though decisions are protected by persisted approval state; persistent daemon
  idempotency is a daemon follow-up, not a phone fix. Lock-screen Kotlin outbox
  behaviour is covered by compilation and static invariants here, not a live
  device run.
