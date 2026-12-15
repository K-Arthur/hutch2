# Desktop app

S2.1's design-system frontend (C5 tokens regenerated from the finished Figma
file, the reusable Web Components, the gallery, and the design-gate evidence)
and S2.2's Tauri shell around it: the window, hash routing, navigation, screens
and the live daemon status indicator.

## Run the shell

```sh
cargo run -p hutch-desktop --release
# or: HUTCH_APP_DATA=/tmp/hutch-demo cargo run -p hutch-desktop
```

The shell loads `web/shell.html`. Its chats, Activity, Feed, Files, assistants,
routines and memory are fixtures in `src-tauri/fixtures/seed.json`; the daemon
state and spend are live, read from S1.3's `<app-data>/state/supervisor.json`
and the S1.4 transcript store through the S2.3 channel. The design gallery is
reachable from the shell's overflow menu or `#/gallery`, and remains a static
page at `web/index.html`.

Set `HUTCH_FIXTURES=empty` to exercise the designed empty states for Feed,
Activity updates, Files and Routines.

## Run the gallery

```sh
python3 -m http.server 8765 --directory clients/desktop/web
# open http://127.0.0.1:8765/
```

Views: `?view=colors`, `type`, `scales`, `components`, `controls`, `chat`,
`cards`, `avatars`, `accessibility`, `gate`, or the default `all`.
Modes: `?mode=dark`, `light` or `both`. Add `&reduce=1` for reduced motion.

The gallery is a static frontend. It has no npm project, no build step and no
runtime font service; Geist and Geist Mono are bundled under `assets/fonts/`
with the SIL OFL licence and provenance.

## Regenerate the tokens

1. In the Figma desktop app, import
   `clients/desktop/design/figma-plugin/manifest.json` as a development plugin
   (Plugins → Development → Import plugin from manifest). Run it on
   **Hutch — Design Foundation**; run it from **02 Desktop app** if you also want
   the component inventory. Download the JSON and save it as
   `clients/desktop/design/figma-export.json`.
2. Run:

   ```sh
   python3 clients/desktop/tools/generate_tokens.py
   ```

The generator reads the explicit role mapping in `design/token-mapping.json`
and the accessibility requirements in `design/accessibility-spec.json`. It
writes the marked generated files under `web/src/tokens/`, `tokens.json`, and the
C5 diff at `design/evidence/token-diff.md`. Never edit a generated file by hand;
change the Figma file and re-run.

The exporter also includes the avatar and icon SVG maps in the JSON. The runtime
copies are committed under `web/src/assets/avatars/` and `web/src/assets/icons/`;
refresh those files from the export if the Figma art changes.

## Live channel and run view (S2.3)

`hutch-daemon serve` serves the loopback channel: HTTP/JSON for control and
queries, SSE for stored run records. The shell spawns the service as its child;
set `HUTCH_DAEMON_URL` and `HUTCH_CHANNEL_TOKEN` to attach to one started
elsewhere, or `HUTCH_NO_DAEMON_SPAWN=1` to keep S2.2's status-file fallback.
Restart and Stop on the engine screens go through the channel to S1.3's
supervisor. The chat composer starts a real run; the run view renders the store's
`RunDetail` and `tool_calls` join, with partial text from stored chunk records,
tool cards in order, a system event for `turn-cancelled`, and a waiting state for
a parked approval. Approvals never travel on the SSE stream.

Run-view evidence against the real pinned binary:

```sh
python3 clients/desktop/tools/check_run_view.py   # disconnect/reconnect, cancel, tool cards
python3 clients/desktop/tools/check_engine_control.py  # Restart, Stop, interrupted
python3 clients/desktop/tools/measure_chat_first_frame.py
```

The S2.3 evidence lives in `design/evidence/run-view.json`,
`design/evidence/engine-control.json` and `design/evidence/first-frame-s2.3.md`.

## Receipts and replay (S2.5)

`#/runs` lists the store's runs; `#/runs/<id>` renders the after-the-fact
timeline. Every mapped and unmapped record appears in `run_seq` order: tool
calls with their merged arguments, approvals and decisions joined by sequence,
policy decisions as the unmapped records the store still holds, the store's
unified receipt on the action that carries one, and cost records with unknown
cost kept unknown next to the run total. A finished run in a chat links to its
Receipts screen; Activity's Receipts tab reaches the index.

Replay steps through the recorded events at the reader's pace. It never calls
the engine or re-executes anything, and the screen says so.

The honesty check compares the rendered timeline against an independent store
read for the S0.4 replay runs, the S1.5 S0.3 scenario and an interrupted run:

```sh
python3 clients/desktop/tools/check_receipts.py
python3 clients/desktop/tools/measure_receipts_first_frame.py
```

Evidence: `design/evidence/receipts.json` and
`design/evidence/first-frame-s2.5.md`.

## Spend dashboard, caps and reconciliation (S2.6)

`#/spend`, opened from the sidebar's spend entry, renders spend by bot,
provider, day and run from the store's cost records. Provider grouping uses
each cost record's `serving_endpoint` (URL host when it is a URL, otherwise the
recorded endpoint label), falling back to its `provider` field, then `unknown`.
Unknown cost is never zero: totals that include unpriced records say so with the
unpriced count, a day or bot with only unpriced records shows unknown, and an
empty grouping stays empty rather than zero-filled.

The per-run, per-day and per-action-class caps are read and edited in the
screen, beside the current spend each cap governs. Saves go through the
channel's `GET`/`PUT /v1/policy/caps` route in the S2.3 channel module; the
route validates through the policy crate and atomically rewrites only `caps` in
`<app-data>/policy/policy.json`, preserving the rest of the policy document. A
failed save is shown as failed and never as saved. The policy engine reads the
file when a check opens and recomputes spend from the store; S1.5's long-lived
supervisor caches its gate at startup (Lane A wiring, untouched here).

OpenRouter reconciliation and per-bot provisioning key limits are visibly
inactive until S1.7 lands. The comparison logic is proven against fixtures
shaped like S1.7's provider usage observations, exact generation records and
C4 `bot_keys`: a 45-second stable window is required for snapshots (exact
generation records settle immediately), a settled matching pair reads matched,
a settled differing pair reads mismatch with both figures and the difference,
and an unsettled figure reads pending, never mismatch. Every fixture surface is
labelled "Fixture data — not live"; the live areas show no simulated provider
figure and no invented key limit.

```sh
python3 clients/desktop/tools/check_spend.py
python3 clients/desktop/tools/measure_spend_first_frame.py
```

Evidence: `design/evidence/spend.json` and
`design/evidence/first-frame-s2.6.md`.

## Mascot and roster presence (S2.9)

Per-bot presence is derived from the channel's store records, never from a
timer or the fixture states: `GET /v1/runs?limit=200` and
`GET /v1/approvals?state=pending` are read into one snapshot, and the monitor
follows the active run's SSE stream (`state` events and records) plus a
record refresh on timeout. The event-to-state mapping is: `idle` (no active
run, or the newest run ended `cancelled`), `working` (a non-terminal run,
including after a decision), `waiting on you` (a pending approval for a run of
that bot), `done` (newest run terminal `completed`), `failed` (newest run
terminal `failed` or `interrupted`). C5 has no dwell rule for done/failed, so
the record-based rule is: they persist while that run is the bot's newest run
and clear when a newer run for the bot starts (working) or ends cancelled
(idle); there is no countdown.

The assistant roster (`#/assistants`), the assistant page (`#/assistants/<id>`
and the roster preview), the sidebar and chat list rows, the sidebar brand,
chat bubbles/composer, topbar chip and job link all read the same presence
state. C5 avatar mapping: `idle`→`idle`, `working`→`working`,
`waiting`→`waiting`, `done`→`asleep` with the word **Done**, `failed`→`blocked`
with the word **Failed**; every surface carries the state word or accessible
name, never colour alone.

```sh
python3 clients/desktop/tools/check_presence.py
python3 clients/desktop/tools/measure_presence_first_frame.py
```

`check_presence.py` drives a real run through idle, working, a real parked
approval, back to working and done against the pinned engine and store, then
interrupts a second real run to prove failed; fresh shell processes prove the
terminal states on first paint. Evidence: `design/evidence/presence.json` and
`design/evidence/first-frame-s2.9.md`.

## Approvals inbox (S2.4)

`#/approvals` is the parked-action surface. Each card reads its fields from the
transcript store through the channel, never from C1's lossy summary alone:
`GET /v1/approvals` enumerates approvals, and each approval's run detail supplies
`approval.requested` (schema 1.1.0 `policy_reason`, `decision_id`,
`requested_at`, action, target, command, summary, options) joined to
`policy.decision` (the C2 reason code, explanation and matched rule) and the
run's `budget.tick` records (S1.7's Hutch-computed cost). C1's `Approval` object
still omits `policy_reason` and `decision_id`; the inbox reads them from the
store records as the slice card directs and does not alter contracts or daemon.

Every card shows what the proposal is, why it parked, the cost so far (known
sum, unknown for unpriced records, or missing when no cost record exists —
never zero), what happens if approved including the barred and new-send
refusals, and Hutch's recommendation with its reason derived from the policy
record. Approve once and deny go through S1.6's decision route; approve class
creates its standing rule through the same route. A refusal comes back as its
Problem code (`denied_barred_class`, `denied_send_not_reply`, ...) and leaves
the approval pending. Expired and withdrawn approvals render their settled
state with no decision actions.

Low-risk batching: read, write and network actions that policy parked without a
cost-unknown, policy-unavailable or intent-mismatch reason batch into the
morning brief instead of interrupting. The `batch_low_risk` setting is stored at
`<app-data>/desktop/approvals-settings.json`, shown and changeable in plain
language in the inbox, and affects the next parked item. Batched items appear
in the main-chat brief and Feed with their full card one tap away; an item that
expires while batched shows as expired in both. The regret rate is computed from
the store: approved decisions in the last 30 days whose standing rule was later
revoked (the only recorded undo signal in C3 v1.1 today), with its definition on
the surface and never derived from prompt count.

```sh
python3 clients/desktop/tools/check_approvals.py
python3 clients/desktop/tools/measure_approvals_first_frame.py
```

`check_approvals.py` drives a scripted ACP source (the same shape as S1.6's
full-loop harness) through the real supervisor, policy gate, channel, transcript
store and desktop shell: a delete parks, shows its card, refuses approve class
with `denied_barred_class` while staying pending, then approves once with
exactly one execution in an independent store read; a send refuses approve class
with `denied_send_not_reply` and is denied; a low-risk write batches into the
brief and Feed, opens from the brief in one tap, and approves as a class; the
setting is switched off, a network read interrupts, then the setting is
restored; a batched network read expires and reads as expired in the brief and
card; the standing rule is revoked and a fresh shell reads the regret rate
`1 of 2 approved decisions later undone (50%)`.

Evidence: `design/evidence/approvals.json` and
`design/evidence/first-frame-s2.4.md`.

## Checks

```sh
./clients/desktop/check.sh
```

This re-runs the generator and confirms the generated files are byte-identical,
then fails if a component contains a raw colour or a raw visual pixel size
(outside the reviewed `web/src/tokens/metrics.css`). It then writes and prints the
WCAG contrast table. The repository gate is separate:

```sh
./scripts/check.sh
```

S2.2's scripted evidence, against the real pinned ZeroClaw binary:

```sh
python3 clients/desktop/tools/check_daemon_states.py  # running, crashed, stopped, unreachable
python3 clients/desktop/tools/check_shell.py          # job-chat four routes + search exclusion
python3 clients/desktop/tools/measure_shell_first_frame.py
```

The checks leave no probe or daemon process running; they kill every pid they
recorded and report whether any survived.

## Design gate evidence

- `design/evidence/design-gate.md` — the checklist with exact numbers.
- `design/evidence/design-gate.html` — gallery screenshots beside the Figma frames.
- `design/evidence/contrast.md` — the computed contrast table.
- `design/evidence/token-diff.md` — every value that differs from the C5 snapshot.
- `design/evidence/gallery/` — the gallery screenshots, dark and light.
- `design/evidence/figma/` — the exported Figma frames.

The gate passes 11/11 contrast pairs, 31/31 desktop targets, the Figma keyboard
order, 4/4 approval action labels, 40/40 avatar cells and reduced motion. See the
checklist for the exact numbers and the deliberate differences.

## Evidence

- `design/evidence/daemon-states.json` — the real-binary running, crashed,
  stopped and unreachable cases, with the mapped state and the UI selftest.
- `design/evidence/job-chat.json` — the job-chat pass and its four routes.
- `design/evidence/search-exclusion.json` — the private-chat exclusion and the
  four search flows.
- `design/evidence/first-frame-s2.2.md` — the shell's cold and warm first frame.

## First frame

`design/evidence/first-frame.md` records the S2.1 gallery measurement on this
machine. `design/evidence/first-frame-s2.2.md` records the shell's main-chat
route. Both are over the 1,000 ms tracking budget; that is the S0.8 obligation 3
risk, reported rather than waived. The launch gate is measured on reference
hardware later in Phase 1.

The shell harness is `tools/measure_shell_first_frame.py`; it builds the release
binary, records the spawn epoch, and parses the shell's first-frame log hook.

## Dependencies

The shell adds `tauri`, `tauri-build`, `serde` and `serde_json`, named in
`docs/dependencies.md` with what they replace. There is no npm project. Fonts
are assets under the SIL OFL; the reusable components are native custom
elements; the gallery is plain ES modules and CSS.
