# M4 (terminal, part 1): routine files on the Routines screen

The terminal's Routines screen lists each routine file from
`GET /v1/routines` beside the rows it already built from the assistants
themselves (cron schedules, event triggers and watchers). Figma: TUI
section 12, screens 59 to 61.

## What the screen does

| Key | On a routine-file row | On an assistant's own row |
| --- | --- | --- |
| space or `p` | `PATCH /v1/routines/{id}` with `{"enabled": …}` | pauses or resumes the assistant, as before |
| `r` | `POST /v1/routines/{id}/run`, one run now | says the row runs on the assistant's schedule; nothing is sent |
| `h` | `GET /v1/routines/{id}/runs`, shown as the history overlay | says the last firing is on the row; nothing is sent |
| enter | opens the last firing's run when there is one, otherwise the assistant | as before |

- Only rows the daemon marks `source: "routine"` and `editable: true`
  become routine-file rows. The read-only copy of an assistant's cron that
  `/v1/routines` also returns is skipped, because the assistant's own row
  already shows it.
- Each change carries an `Idempotency-Key`
  (`hutch-tui-routine-enabled-<id>-…`, `hutch-tui-routine-run-<id>-…`), so a
  replayed request answers `replayed: true` and changes nothing.
- A routine id that is not a plain id (lowercase letters, digits, `-`, `_`,
  at most 64 characters) never reaches a URL path; the call fails with
  `invalid_routine_id` before it is sent. The daemon checks again.
- The row changes only after `/v1/routines` is read again. A refused change
  leaves the row as it was and says why.
- A firing that waits on a retry, is queued or is starting reads as
  `pending`, not as `not run yet`.
- When a routine is turned off, a retry that was waiting does not fire: the
  scheduler skips a disabled routine before it looks at retries
  (`scheduler/routine_runner.rs`, `fire_due`). Turning it back on lets that
  retry fire on the next tick. Retries only follow failures that cannot have
  changed anything (see [m1-routines.md](m1-routines.md)).
- The screen reads `/v1/routines` when it opens and after each change; it
  does not poll while it is open.

## History overlay (screen 61)

One line per firing, newest first: scheduled time, whether it was a run
now, run status, completion, and the skip reason or retry time. Under it,
one line per attempt from that attempt's newest record: its status, run,
run state, code, and whether a side effect was possible. Esc closes it;
j/k and page keys scroll. Retrying or running from inside the overlay is
not offered: `r` on the row runs the routine once, and the scheduler decides
retries (M1).

## Not in this slice

- Creating and editing a routine (screen 60, the editor) is the next
  terminal slice.
- The webhook panel (screens 62 and 63) is the slice after that.
- The desktop screens need the GTK and WebKit build libraries, which this
  build machine does not have.

## Checks

- `clients/tui/tests/t10_routine_files.rs`: rows, keys, refused change and
  the pending label, on frames of 120×40.
- `clients/tui/tests/t10_routine_files_live.rs` (ignored by default): the
  same calls against a running `hutch-daemon serve` on the pinned ZeroClaw,
  with `HUTCH_TUI_LIVE_PORT` and `HUTCH_TUI_LIVE_TOKEN` set in the
  environment. It turns `weekly-report` off and on, replays a key, starts one
  run and replays that key, and checks that a bad id is never sent.
