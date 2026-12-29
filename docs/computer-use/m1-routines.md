# M1: routines on the existing scheduler

A routine is a person-owned definition of work an agent does on a schedule.
It lives in `<app-data>/routines/<id>.json` (schema `1.0.0`), is changed only
through `/v1/routines` (C1 `1.15.0`), and is fired by the same scheduler tick,
records, pause gate and routine conversation as an assistant's own schedule.
There is no second scheduler and no second record store.

## What a routine holds

| Field | Values | Default |
| --- | --- | --- |
| `schedule` | `manual`; `cron` with `expression` and `timezone`; `every` with `seconds` (60 s to 31 days) and `starts_at`; `at` once | required |
| `steps` | exactly one `agent_turn` with an `instruction` (wait and notify steps are milestone M5) | required |
| `enabled` | true or false | false: a new routine is saved off |
| `stagger_seconds` | 0 to 3600; a fixed offset from the routine's id | 0 |
| `overlap` | `queue_one` (one firing waits in the agent's routine conversation) or `skip` (skip while that conversation has a turn open) | `queue_one` |
| `missed` | `run_latest` within `late_limit_seconds` (default 3600), or `skip` (fire only within two minutes) | `run_latest` |
| `retry` | `max_attempts` 1 to 5, `backoff_seconds` 1 to 5 waits | 3 attempts; 30 s, 2 min, 10 min |

Unknown fields are refused (`field_not_supported`), so a body written for a
later milestone (triggers, conditions, delivery) fails loudly instead of being
dropped.

## How it fires

`scheduler/routine_runner.rs` runs inside `scheduler::tick`:

1. Settle earlier firings: a run that has ended is recorded as
   `routine finished` with `completion_status` `succeeded`, `failed` or
   `unknown`.
2. A failure is retried only when it cannot have changed anything: the run
   never started (a 5xx refusal, or a queued turn that expired), or it ended
   with no call Hutch's gate allowed, no approval granted and no tool beyond
   a local read (`scheduler/routine_settle.rs`). Anything else is `unknown`
   and is never retried on its own. A cancelled run is not retried.
3. Fire a retry that has come due, or the latest due occurrence. Too-late
   occurrences are recorded as skipped with `outside_late_limit`.

A routine is armed from the time its schedule was saved. A changed schedule
gets a new fingerprint and starts fresh; a run by hand
(`POST /v1/routines/{id}/run`) never moves the schedule.

Every attempt writes `routine attempt` before it starts anything, so an
attempt cut off by a daemon stop becomes `routine interrupted` on the next
tick, through the same reconciliation as assistant schedules, and is not
retried.

## Assistants' own schedules

An assistant's cron schedule (`BotConfig.schedule`) is listed by
`GET /v1/routines` as `assistant:<agent>` with `editable: false` and fires
from `scheduler/runner.rs` exactly as before, with the same fingerprint,
cursor and firing ids. Its history (`GET /v1/routines/assistant:<agent>/runs`)
is read from the existing `schedule *` records. Moving an assistant schedule
into a routine file is left to the person; nothing is migrated on its own.

## Security

- No agent-bridge tool reaches `/v1/routines`; the routes sit behind the
  daemon's bearer token like every C1 route. ZeroClaw's own `cron_*` and
  `schedule` tools are not offered (M0).
- The agent must exist and not be archived when a routine is saved or turned
  on; at firing time the pause gate applies as for assistant schedules.
- A routine's run is an ordinary run: every tool call goes through the gate.
- Every create, update, enable, disable and delete leaves a
  `routine changed` record with the definition.
- A replayed create, update, enable or run-now request is answered once per
  Idempotency-Key under the scheduler lock, so two simultaneous calls with
  one key cannot start two runs or return a conflict for the same key.
- One routine that fails while being evaluated is logged and skipped for that
  tick; other routines and the rest of the scheduler still run. A routine
  with more than 10,000 missed occurrences (a minute schedule down for days)
  no longer errors: only its latest missed occurrence is found and caught up,
  without walking every missed run.
- A cancelled run is settled as failed with `run_state: cancelled`, has no
  side effects possible according to the record and is never retried.

## Verification

- `cargo test -p hutch-daemon --test scheduler` — routine firing at its
  time, `every` catch-up to the latest time only, late skip, disabled
  routines, run-now and key replay (also two calls at once with one key),
  field errors, read-only assistant schedules, change records, retry after
  backoff, unknown after a tool ran, interrupted after a restart, a
  cancelled run never retried, overlap `skip` leaving a busy agent alone,
  one failing routine not starving another, and the tick/dispatch
  measurement; the existing schedule, trigger and digest tests are
  unchanged.
- `cargo test -p hutch-daemon --lib routines::` — parsing defaults, backoff,
  `every` and cron occurrences, stagger, the missed policy, field names.
- `HUTCH_ZEROCLAW_BIN=... cargo test -p hutch-daemon --test routines_real --
  --ignored` — a routine fires on the real pinned engine, the scripted model
  receives its instruction, and its history shows `succeeded`.

## Not in this milestone

Triggers and conditions on routines (M2), delivery targets and failure
alerts, wait and notify steps (M5), the person-started retry of one firing
(`POST /v1/routines/{id}/runs/{firing}/retry` in the Figma flows), a per-routine in-memory cursor (the tick
still reads the scheduler records once per pass, as it does today), and the
desktop and TUI screens (M4).
