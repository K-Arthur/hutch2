# M4: the desktop Routines list, editor, history and webhooks

Figma: desktop section AI, screens AI01 (list), AI03 (editor) and AJ01 (Hutch not running).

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

## The editor (Figma AI03)

`+ New routine` (on the screen and in the title bar) and a routine file's name
open the editor:

| Section | Fields |
| --- | --- |
| Who and what | Name, agent, what to do |
| When | On a schedule (Every day, Weekdays, Weekly with its day, or Custom cron; the time; the time zone, this computer's by default), Every (a number of minutes, hours or days), Once (a date and time), or Only when you run it |
| Next three runs | from `POST /v1/routines/preview`, shown in the routine's own time zone once the name and what to do are filled in; the daemon's refusal is shown in their place |
| Start within 5 minutes | `stagger_seconds` 300 or 0 |

Save keeps a routine on or off as it was; a new routine is saved off. Turn on
is offered while the routine is off and saves it on, because turning a
routine on is the person's own step. A new routine's id comes from its name
(`Weekly report` becomes `weekly-report`, with `-2` and so on when taken). An
edit reads the file again and sends it back whole with the editor's fields
changed, so retries, overlap, missed runs and the created time stay as they
were; the list's derived fields are never sent. The desktop calls
`GET /v1/routines/{id}`, `POST /v1/routines/preview`, `POST /v1/routines`
and `PUT /v1/routines/{id}`, each with an Idempotency-Key, and refuses ids
that are not plain routine ids before any call.

The older New routine dialog, which made a `routine-*` assistant with a cron
schedule, is replaced by this editor. Routines made that way still list and
pause as before.

One limit seen while checking it: the desktop shows times with the web view's
own time-zone data, and the daemon fires them with the system's
(`/usr/share/zoneinfo`). When the two disagree the times read wrong by the
difference. Here, tzdata 2026f has Alberta (`America/Edmonton`) on UTC−6 all
year from November 2026, while the web view still used UTC−7, so a 09:00
Edmonton routine read as 08:00. `America/Cambridge_Bay` agreed in both.

## History (Figma AI06)

A saved routine's editor has an Edit and a History tab. History reads
`GET /v1/routines/{id}/runs?limit=100` and shows one row per firing: when it was
(in this computer's time zone), what started it (Schedule, or You · Run now),
what came of it in the same words as the list's last result, and the newest
attempt as "n of max", the max from the routine's `retry.max_attempts`. A row
also shows the attempt's error code, or why it was skipped. A run whose result
is unknown after an attempt that may have acted says "It may have gone through,
so Hutch will not try it again by itself." Under the table, the last 30 days
are counted: runs, succeeded, failed, result unknown and skipped.

The Figma design has a "Took" column; the daemon records no run length, so it
is left out rather than guessed.

Editing an "every N" routine now keeps its saved start time when the interval
is unchanged, so saving an edit does not move when it fires.

## Webhook triggers (Figma AI05)

An assistant's webhook trigger shows in the list as "When something posts to
/hooks/<path>". Its name opens a side panel built from `GET /v1/hooks` and
`GET /v1/hooks/deliveries?path=…&limit=20`:

- the address to call, with Copy;
- whether the trigger has a token. Without one every call is refused.
  "Make a token" sends `POST /v1/hooks/token` with a new Idempotency-Key for
  each press. The answer's token is shown once in the panel with a Copy
  button and a "Copy the token now" warning; the app keeps it nowhere, and
  it is gone when the panel closes. A replayed press does not show it again.
- "Rotate token" and "Remove token" each need a second press, which says what
  happens: the old token stops working at once, or calls are refused until a
  new token is made. Remove sends `DELETE /v1/hooks/token?bot_id=…&path=…`.
- how to call it (token in the `X-Hutch-Hook-Token` header only, an
  Idempotency-Key makes a repeat a no-op, JSON up to 64 KB);
- that it is local only: the relay does not carry webhooks;
- the last 20 deliveries, newest first: when, whether a key was sent, the
  size, and what came of it (Accepted; Duplicate, ignored; Too large;
  Refused: wrong token or no token; Assistant could not start). Token changes
  made from the app are listed too. Bodies are never shown.

Assistant ids and trigger paths are checked before anything is sent, and are
percent-encoded in queries.

Checked in the real desktop app against a real daemon: a token made from the
panel and copied from it let a real call in (202, and the assistant's run
started); the same Idempotency-Key again was a duplicate; a wrong token and
no token were refused (401); a 70 KB body was refused (413); each showed in
the panel's list. Remove made the daemon report no token.

The design's Idempotency-Key column shows the caller's key; the daemon keeps
only a digest of it, so the panel says "with key" or "no key". The design's
"Remove webhook" removes the trigger from the assistant; this panel removes
only the token, because the trigger itself is part of the assistant's
settings.

## Not in this part

The editor's lower half (AI04: several steps, retries, failure alert, where results go, missed runs) and conditions, the failure alert (AI07), the "Waiting for you" filter (it needs the
approvals a routine run is waiting on), and the computer-use screens (AG, AH).
