# M4: the desktop Routines list

Figma: desktop section AI, screen AI01 (list) and AJ01 (Hutch not running).

## What it shows

The desktop's Routines screen now lists routine files (`<app-data>/routines/`,
M1) beside each assistant's own schedule and triggers, as a table:

| Column | From |
| --- | --- |
| Routine | the routine's name and its assistant; "Last run failed" when the last firing failed |
| When | the schedule in words: "Every day at 08:00", "Weekdays at 09:30", "Fridays at 16:00", "Every hour", "Every 15 minutes", "Once, at …", "Only when you run it"; any other cron stays as the expression |
| Next run | `next_fire_at`, in this computer's time zone: "Today 15:00", "Tomorrow 08:00", or a date |
| Last result | the last firing: Ran and Succeeded, Ran and Result unknown, Failed, Interrupted, Skipped (with the reason), Retrying (with the attempt and when it tries again), Queued or Starting; when it was, and whether it was a Run now |
| On | Run now and the on/off switch |

Filters above the table (All, On, Failing, Paused) show their counts and hide
the other rows. The time zone the times are in is named beside them.

Assistants' own schedule and trigger rows stay as they were: their switch
pauses the whole assistant.

## What it changes

| Action | Daemon call |
| --- | --- |
| The switch on a routine file | `PATCH /v1/routines/{id}` with `{enabled}` |
| Run now | `POST /v1/routines/{id}/run` |

Both send an Idempotency-Key. A row's id is `file:<routine id>`; an id that is
not a plain routine id (lower-case letters, digits, `-` and `_`, at most 64)
never becomes a row and never reaches a URL. The daemon checks everything
again.

## When Hutch is not running

The list is read from disk (the assistants and `<app-data>/routines/*.json`)
instead of failing to load. Every row says Read only, no switch or Run now is
shown, and a line says that nothing can change until Hutch starts and that
routines catch up as their missed-run setting says. Next runs and last
results are not known while Hutch is stopped, and the rows say so.

## Verification

- `real_routine_files` and `real_routines` tests (Rust): rows from
  `GET /v1/routines` with assistant copies left out, odd ids dropped,
  schedule words, last-result wording, the PATCH and POST each action sends,
  and the disk read with nothing changeable.
- `web/tests/routines.test.js`: the table, filters and counts, the
  read-only state, escaping, and next-run and retry wording.
- In the real desktop app (Xvfb, 1440 × 900) against `hutch-daemon serve` on
  the pinned ZeroClaw 0.9.0: three routine files listed with their schedule
  words, next runs and last results; the switch turned one off and on
  (checked with `GET /v1/routines/{id}`); Run now started a firing; the
  Paused filter hid the rest; with the daemon stopped the same three rows
  read from disk as Read only.

## Not in this part

The routine editor (AI03, AI04), webhook trigger tokens (AI05), history
(AI06), the failure alert (AI07), the "Waiting for you" filter (it needs the
approvals a routine run is waiting on), and the computer-use screens (AG, AH).
