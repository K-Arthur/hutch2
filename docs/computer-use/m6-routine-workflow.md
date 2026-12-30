# M6: routine workflow, triggers and results

Routines still live on Hutch's one scheduler and one record store
(`scheduler/routine_runner.rs`, `routine_steps.rs`). Schema `1.1.0` adds
multi-step workflows, typed deterministic conditions, routine webhook and
watcher triggers, delivery settings and failure alerts; `1.0.0` files are
still read with the new defaults. The approved AQ Figma screens are built for
the Routines list, editor and run detail (AQ07, AQ08, AQ09).

## Routine schema 1.1.0

| Field | Values / rules | Default |
| --- | --- | --- |
| `steps` | 1–16 ordered steps: `agent_turn {instruction}`, `wait {seconds 1..604800}`, `notify {text?}` (text ≤ 4000 chars; no text uses the latest Ask answer and needs an earlier Ask), `condition {check: "page_changed", url}` (http/https, no user name, ≤ 2048 chars; never a script) | required |
| `triggers` | up to 8 unique `webhook {path}` (letters, digits, `-_.` and `/`, normalised to one leading slash) or `watcher {source_id}` | `[]` |
| `delivery` | `{conversation: bool, feed: bool, phone: "off", webhook: "off"}`; phone and outbound webhooks are refused with `422 delivery_not_supported` instead of being stored and ignored | conversation on, feed on |
| `failure_alert` | `after_failures` 1–20, `cooldown_seconds` 60–604800 | 3 failures, 6 hours |
| `retry`, `overlap`, `missed`, `stagger_seconds` | unchanged from M1 | unchanged |

Validation field errors carry `details.field`: `invalid_field`,
`invalid_cron`, `unknown_tz`, `unknown_agent`, `agent_archived`,
`field_not_supported`, `steps_not_supported`, `notify_needs_answer`,
`condition_needs_page`, `invalid_condition`, `delivery_not_supported`,
`trigger_not_supported`.

## Running the steps

Each firing advances on the existing 1 Hz tick (`routine_steps::advance`):

- `agent_turn` starts or queues the same run through the routine conversation
  as M1. A run with a pending approval records the step as `waiting_for_you`
  with its `approval_id` and the firing reports `waiting_for_you: true`.
- `wait` records `waiting` with `available_at` and resumes when the time
  passes; a daemon restart continues waiting from wall time.
- `condition` fetches the page (http/https, status 2xx) and compares the
  SHA-256 of its body with the last `page_changed` observation for that
  routine and URL. The first observation counts as changed. Unchanged marks
  later steps `skipped` and finishes the firing as `completion_status:
  skipped`, with no failure alert. A failed fetch is a retryable read
  failure only when no earlier step may have acted.
- `notify` scrubs the text fail-closed through the daemon's `SecretScrubber`,
  caps it, posts it into the routine conversation as a Hutch notice (no agent
  turn) and records a `routine delivery` for the Feed.

Failures keep M1's never-blind-retry rule: a step whose run may have changed
something (a gate-allowed call, an approval, a non-local tool, or a
partially delivered notification) ends `unknown` and is never retried; a
failure with no side effects retries after the existing backoff up to
`retry.max_attempts`, resuming at the first incomplete step. Retried steps
keep previous steps' done/skipped progress. A cancelled run is failed and not
retried. An attempt cut off by a daemon stop is reconciled as `interrupted`.

Failure alerts count consecutive terminal failed/unknown attempts (retry
attempts waiting for another try do not count) and, when the threshold and
cooldown allow, record `routine failure alert` and deliver the alert to the
same conversation/Feed targets. A success or skipped condition resets the
streak; a success after an alerted streak also delivers one "working again"
notice to the same targets (Figma AI07).

## Triggers and hook tokens

`hooks/tokens.json` moves to schema `1.1.0`; `1.0.0` entries read as `bot`
targets and the next write stores `target_kind`/`target_id`. Tokens are still
kept only as SHA-256 digests (`0600`), compared in constant time.

- `POST /v1/hooks/token` accepts `target_kind` (`bot` or `routine`) and
  `target_id` (or legacy `bot_id`), checks the target really has that webhook
  trigger, and returns the token once.
- `DELETE /v1/hooks/token` revokes with the same target query (`bot_id` legacy
  still works). `GET /v1/hooks` lists bot and routine triggers with
  `target_kind`, `target_id`, `routine_id`/`bot_id`, `token_set` and the last
  delivery.
- `POST /hooks/<path>` resolves all matching token targets, keeps the same
  query-token refusal, 30/min limiter, 64 KB cap, private-body refusal and
  24 h idempotency check, then fires matching assistant triggers and enabled
  routine triggers. A disabled routine is recorded as skipped (`disabled`).
- A routine triggered by webhook or watcher appends the event inside the
  `<untrusted-event>` wrapper to its first Ask step. The policy gate's stated
  intent for `routine:<id>` (and `routine:<id>:step:<n>`) is the person's
  instruction from the routine file, never the event text.
- Watcher triggers fire when a configured watcher source produces a wake for
  a matching `source_id`; they use the same untrusted wrapper.

Trigger firings never move the schedule cursor and retries preserve the
firing's trigger context (including its event) across attempts.

## Routes and records

C1 moves to `1.20.0` additively:

- `GET /v1/routines/{id}/runs` adds `trigger_kind`, `run_id`, `attempt`,
  `max_attempts`, `waiting_for_you`, `approval_id` and `steps` (each with
  `index`, `kind`, `label`, `status`, times, `run_id`, `approval_id`,
  `outcome`, `code`, `detail`, `changed`, `url`). `completion_status` adds
  `skipped`.
- `GET /v1/routines/deliveries` (`target`, `kind`, `routine_id`, `limit`)
  lists `routine delivery` records newest first; `target=feed` carries the
  scrubbed text the desktop Feed shows as cards.
- New scheduler record reasons: `routine trigger`, `routine step`,
  `routine delivery`, `routine failure alert`.

## Desktop, Feed and terminal

- Desktop Routines (AQ08): work heading with counts, All/On/Running/Failing/
  Waiting for you/Paused filters, search, steps count, trigger words, and a
  last-result link that opens the run detail.
- Desktop editor (AQ09 / AI04 lower half): ordered Ask/Wait/Condition/Notify
  step cards with add/remove, typed condition URL validation ("Fix one thing
  first" with "Go to condition"), schedule plus webhook/watcher triggers,
  execution limits (tries/backoff, alert threshold/cooldown, overlap, missed
  runs) and a summary rail; delivery has Conversation and Feed checkboxes;
  Phone and outbound Webhook state "Not in this version" because this version
  does not deliver them.
- Desktop run detail (AQ07): firing banner, steps with Done/Running/Waiting/
  Waiting for you/Failed/Skipped/Queued shapes, scrubbed selectable log from
  run events, pending approval panel with Review approval, run facts, Pause/
  Resume routine and Cancel run through the existing routes.
- Feed reads `GET /v1/routines/deliveries?target=feed` and adds routine cards
  (alerts under NEEDS YOU, results under NEW FOR YOU) with Open run.
- Terminal: Routines has `f` filters All → On → Failing → Needs you → Paused
  with counts from the full list (the TUI design's word for Waiting for you);
  the editor shows and saves the lower half (webhook/watcher triggers, wait
  seconds, condition URL, notify text, alert threshold/cooldown,
  tries/backoff, overlap, missed runs, conversation and Feed delivery) while
  preserving untouched multi-step files and a delivery target left off;
  history shows every step's status and run id, and each delivery/alert;
  cadences include webhook/watcher words.

## Checks

- `daemon/src/routines/tests.rs`: `1.0.0` read, `1.1.0` parse/round-trip,
  step/trigger/delivery/failure-alert field errors.
- `daemon/src/hooks/tests.rs`: `1.0.0` token file migration and routine
  tokens.
- `daemon/tests/scheduler/routines_steps.rs`: wait → notify delivery to
  conversation and Feed; page-change condition skips until changed; repeated
  failures alert once per cooldown; a success after an alert delivers one
  working-again notice.
- `daemon/tests/scheduler/routines_workflow.rs`: a three-step routine runs,
  fails at step 2, alerts once and its history shows each step; a run that
  may have acted is never retried after a later step fails.
- `daemon/tests/routines_real.rs` (ignored, real pinned ZeroClaw 0.9.0): the
  same three-step failure runs on the real engine, step 1's run is in history,
  the condition makes no model call, and the alert is delivered once.
- `daemon/tests/scheduler/routines_triggers.rs`: routine webhook token,
  untrusted event wrapper, idempotent replay, wrong path, revoke.
- `daemon/src/policy/intent.rs` test: event text never becomes stated intent.
- Desktop Rust tests (`real_routine_edit`, `real_routine_files`,
  `real_routine_history`) and web tests (`routines`, `routine-editor`,
  `routine-run`, `routine-history`, `routine-webhook`).

## Limitations recorded, not disguised

- Phone push alerts and outbound delivery webhooks are not implemented; the
  schema and editor refuse/disable them honestly.
- Live watch/take-over and native desktop control remain "not in this
  version" per the approved AQ screens and the daemon's desktop diagnostics.
- Idempotency-key memory for routine routes and hook token issues is still
  process-local as in M2; deliveries and firing records are durable.
- A page-change condition fetch shares the existing `SystemHttp` transport
  limits (no per-request configurable timeout in this version), caps a page
  response at 2 MB and stores only its SHA-256; routine definitions are
  person-owned, never agent-written.
