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

## Webhook tokens (screens 62 and 63)

Each webhook trigger row has a `token:` line from `GET /v1/hooks`: `set`
with the header and inbound path, or `none` (callers still use the old
bearer route, deprecated since M2).

| Key | What it does |
| --- | --- |
| `w` | no token yet: `POST /v1/hooks/token` at once. A token already set: the first press says the old one will stop working, the second replaces it |
| `x` | the first press says callers using the token will be refused, the second sends `DELETE /v1/hooks/token` |

Any other key cancels a pending second press. The new token appears once, in
an overlay with the header and the inbound path; Esc closes it and the
terminal keeps no copy (not in the notice line, state or a log). A replayed
request answers without the token and the screen says it is not shown
again. The Figma screens use `o` for rotate and `c` for copy inside a
separate panel; on this list `o` already opens a row, and the terminal has
no clipboard access, so the row uses `w` and `x` and the person copies the
token from the overlay.

## Routine editor (screen 60)

`n` opens a new routine for the selected row's assistant; `e` on a
routine-file row opens it prefilled (an assistant's own schedule is edited
on the assistant). Fields: id (new routines only), name, assistant (←/→ or
space among set-up assistants), schedule kind (manual, cron, every, at),
the kind's one or two values, and the instruction.

- ctrl+o sends the form to `POST /v1/routines/preview` and shows the next
  times; ctrl+s saves with `POST /v1/routines` (new) or
  `PUT /v1/routines/{id}` (existing), each with an Idempotency-Key.
- A new routine is saved off. It fires only after space on its row.
- An edit starts from the file's own fields (retry, overlap, missed-time
  settings, stagger, created time, on or off) and replaces only name,
  assistant, schedule and instruction. The list's derived fields
  (`source`, `next_fire_at`, `last_firing` …) are never sent back.
- The daemon checks every field. A refusal (for example `invalid_cron`)
  stays in the editor with the daemon's message; nothing is saved.
- Only one agent turn per routine, as in M1.

## Not in this slice
- The desktop screens need the GTK and WebKit build libraries, which this
  build machine does not have.

## Checks

- `clients/tui/tests/t10_routine_files.rs`: rows, keys, refused change and
  the pending label, on frames of 120×40.
- `clients/tui/tests/t10_routine_editor.rs`: a new routine's body (saved
  off, for the selected row's assistant), an edit that keeps the hidden
  fields and drops the derived ones, preview, a refused save, `e` on an
  assistant's row.
- `clients/tui/tests/t10_routine_editor_live.rs` (ignored by default):
  preview, create (listed off), edit (retry and created time kept) and an
  invalid cron refused, against a running daemon.
- `clients/tui/tests/t10_hooks.rs`: token line, `w` once, second presses,
  cancel on another key, replay and error notices, overlay closing.
- `clients/tui/tests/t10_hooks_live.rs` (ignored by default): a token made
  with the terminal's call lets `POST /hooks/deploy` in (202), a replay
  never shows it again, and after removal the same call is refused (401).
- `clients/tui/tests/t10_routine_files_live.rs` (ignored by default): the
  same calls against a running `hutch-daemon serve` on the pinned ZeroClaw,
  with `HUTCH_TUI_LIVE_PORT` and `HUTCH_TUI_LIVE_TOKEN` set in the
  environment. It turns `weekly-report` off and on, replays a key, starts one
  run and replays that key, and checks that a bad id is never sent.
