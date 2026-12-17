# S3.4 live device verification (Samsung A36 RZCY22GSJPH)

Date: December 17, 2026 UTC. APK: `app-universal-debug.apk` built from
`agent/S3.4-mobile-shell`; installed with `adb install -r` over the S3.3
install, keeping app data. Transport: `adb reverse tcp:8787 tcp:8787`.

## Paired carry-over

The first launch opened directly into the shell Feed tab (no re-pair). The
shell migrated the S3.1b/S3.2 bridge prefs (`base_url`, `device_id`) and read
the existing `channel_token` secure slot; `launch.png` is the device screen.

## Bot list (real daemon data)

Computer tab showed "Awake", "Hutch is running", and Assistants count 1.
Assistants screen (`assistants.png`) listed the daemon's actual bot from
`GET /v1/bots`: `default` / "Hutch", face capsule, status `Ready`. No fixture
bots were present.

## Message sent from the phone

Composer input in Chat sent through the real Rust `send_message` command:

- Run id: `run-1797505434415-1`
- Prompt: `S3.4 phone message: reply with one short sentence confirming this message arrived.`
- Result: `completed`; `run.started.payload.prompt` carries the text and
  `run.ended.payload.content` is `Your message has arrived.` Reading the same
  `/v1/runs/{id}/detail` route the desktop client uses shows the exchange.
- Screenshot: `chat-after-send.png`.

## Desktop-started run watched live from the phone

Run id: `run-1797505553631-1`, started on the host through the desktop
channel route `POST /v1/runs` with bot `default`. The phone opened the run
from Activity; the SSE watch delivered:

1. `state waiting_approval` with `pending_approval_id`
   `hutch-approval-1797505555351-3`; the job chat rendered the amber Needs you
   card and status (`watch-needs-you.png`, `live-watch-parked.json`).
2. After the parked approval was decided from the host (approve once), the
   phone received live: `state running`, `record routing.decision`,
   `record tool.proposed (shell)`, `record tool.executed (shell)`,
   `record budget.tick`, `record cache.measurement`, `record` entries,
   `record run.ended`, and terminal `state completed`
   (`live-watch-completion.json`).
3. Final job chat showed the tool output `Output: hutch-s34-watch` and the
   Done state (`watch-after-approval.png`).

An earlier live run (`run-1797505472043-2`) also streamed
`state running`, `budget.tick`, `cache.measurement`, records, `run.ended` and
`state completed` to the phone (`live-watch.json`).

The temporary `echo` command allowlist entry used to park the run was restored
to the original policy immediately after the test.

## Push and lock-screen carry-over note

The S3.1b/S3.2 native bridge, signing receiver and notification path were not
modified by this slice. The device was left in flight mode by the preceding
S3.3 proof (no network), so a new FCM delivery could not be repeated in this
pass; the S3.3 lock-screen receipt in the repository stands. This is called
out in the PR handoff.
