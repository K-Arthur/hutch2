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
routines and memory are fixtures in `src-tauri/fixtures/seed.json`; the main
chat's morning brief is live from `GET /v1/brief`, and the daemon state and
spend are live, read from S1.3's `<app-data>/state/supervisor.json` and the S1.4
transcript store through the S2.3 channel. The design gallery is reachable from
the shell's overflow menu or `#/gallery`, and remains a static page at
`web/index.html`.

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

`#/spend`, opened from the sidebar's spend entry, reads `GET /v1/spend` for its
totals, days, bots, providers, action classes and public-run list. The route
includes private cost ticks in the figures (totals, days, bots, providers and
action classes) and its run list carries public run ids only, so the desktop
renders no private run row and no label implying a viewable private record.
Provider grouping uses each cost record's `serving_endpoint` (URL host when it
is a URL, otherwise the recorded endpoint label), falling back to its
`provider` field, then `unknown`. Unknown cost is never zero: a bucket with
unpriced records shows its known priced subtotal with the unpriced count beside
the unknown marker, a day or bot with only unpriced records shows unknown, and
an empty grouping stays empty rather than zero-filled. A stopped daemon or a
failed route shows the unavailable state, never fixture spend figures.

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

`check_spend.py` compares the desktop view with `GET /v1/spend` against the
S0.4 replay store and against a seeded daemon holding priced, unpriced and
private ticks across bots and days. The same seed proves the private figure is
in the totals and absent from the run list, the unpriced bucket renders unknown
with its known subtotal, and a stopped daemon leaves no fixture spend figure on
the surface.

Evidence: `design/evidence/spend.json`,
`design/evidence/spend/seeded.png` and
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

## Morning brief wiring

The main chat reads `GET /v1/brief` through the channel and the `brief_view`
Tauri command. A 200 response renders the daemon's summary, the three line
sections and the standing-rules audit line verbatim; lines link to the
approvals inbox on the real approval id, to the run receipt, or to a source
record view (`#/source?line=<line_id>`) that shows the source record as returned
and offers a verified Open file action for current watched paths. Removed
watched entries show the record's removed state with no file-open action. A 404
`brief_not_ready` renders the designed no-brief-yet empty state; a stopped or
unreachable daemon renders the shell's existing engine state panel. Fixture
brief content is gone from the main chat; the design gallery keeps its static
brief card demo.

```sh
python3 clients/desktop/tools/check_brief.py
```

The check starts the real daemon with scripted ACP, watchers, scheduler, policy
and transcript store, produces a real brief, proves the main chat renders it
line for line against `GET /v1/brief`, opens the waiting-approval line in the
inbox and decides it there, and proves the 404 and daemon-down states.
Evidence: `design/evidence/brief.json`.

## Onboarding and permissions wizard (S2.7)

`#/onboarding` is the first-run path. On a fresh app-data the shell opens on it
instead of the chat. The steps are: connect a provider, choose the workspace,
see the minimum permission set, decide a practice approval, then run a real
first task.

The provider list comes from the daemon (`hutch-daemon setup options`), so the
desktop offers the same fourteen hosted providers as the TUI and the daemon's
own setup routes, plus the subscription plans with what each can do. The
own-key path hands the key to `hutch-daemon setup connect-key` on standard
input, never as an argument. The daemon stores it in the OS keychain under
`keychain:<service>/<provider>` (service `hutch` by default, or
`HUTCH_KEYCHAIN_SERVICE`), exactly the reference S1.7 parses, prices the model
from live metadata, writes the first-run router to `<app-data>/router.json`,
and reports the connection only after a real test call through S1.7's router.
The model field is optional: left empty, the daemon picks the newest model the
key can use that has a live price and calls tools. A failed call stays in the
step, and the keychain goes back to the key it held before. Settings > Providers uses the
same command when a key is added or replaced.

The workspace step writes `<app-data>/policy/policy.json`: the canonical folder
as `workspace` and a path allowlist for read/write with `auto_allow: false`, so
writes still park. The permissions step asks only for the folder and the chosen
provider's network use; screen recording, accessibility, full disk access and
automation are not requested because the first run does not need them.

The practice gate uses a separate practice daemon and store under
`<app-data>/practice/`, with the real supervisor, S1.5 policy, S1.6 queue and
transcript store. Its ACP source is the bundled `hutch-practice-acp` binary (a
scripted practice action, not a model) so the park is deterministic. The card
is marked Practice and is decided in the S2.4 inbox at
`#/approvals?practice=1`. Practice records never enter the real history.

The first run is a real `POST /v1/runs` through the main channel and the
configured provider. The desktop starts the main daemon only after a provider
is configured, installs the pinned ZeroClaw binary from
`HUTCH_ZEROCLAW_BIN` or `~/.cargo/bin/zeroclaw`, and sets a client-side
`ZEROCLAW_providers__models__<family>__<alias>__max_tokens=4096` launch cap.
S1.7's generated ZeroClaw config does not set `max_tokens`; without the cap a
low-credit key asks OpenRouter for 131,072 output tokens and fails with 402.
That omission is Lane A friction.

The local path detects Ollama and LM Studio, and reads an Ollama registry
manifest to state a model's size before any download. The download control is
the Ollama CLI. The subscription path is shown and states plainly that S1.7 has
no subscription sign-in exchange; it is not reported as connected. The check
connects a fixture Ollama-compatible endpoint through the real router; it does
not perform a real model download or run a real local model. The size check
reads the real Ollama registry.

Skipping writes only the skip marker. The shell opens with a persistent,
non-modal banner saying runs cannot start, and one Finish setup action. No
provider, policy or practice files are written.

```sh
python3 clients/desktop/tools/check_onboarding.py   # own key, practice, first run, skip, local size
python3 clients/desktop/tools/measure_onboarding_first_frame.py
```

Evidence: `design/evidence/onboarding.json` and
`design/evidence/first-frame-s2.7.md`. The first-frame numbers on this machine
are over the 1,000 ms tracking budget in both modes, reported under S0.8
obligation 3 rather than waived.

## Tasks, action log, deliverables and Files (S2.10)

Tasks is a derived view of the job chats, never a separate task record. The
Tasks tab under `#/activity?tab=tasks` groups fixture job chats together with
live task chats derived from `/v1/runs/{id}/detail`: channel jobs keep their
`job_chat_id`, and scheduled/triggered runs group by `run.started.source.ref`
as `task-schedule-<bot>` or `task-trigger-<bot>-<index>`. Opening a row opens
`#/chat/<id>`. A task is **Needs you** when any run is `waiting_approval` (an
`approval.requested` without a decision, expiry or withdrawal), otherwise
**Running** while any run is `starting`/`running`, **Failed** when the latest
run is `failed`/`interrupted`, and **Finished** otherwise. Deciding an approval
or stopping a run inside the chat changes the daemon store and Tasks re-derives
on its next read.

Every live task chat carries its complete local action log: all `events` and
`unmapped` records from the run detail, sorted and rendered in full, with the
standing permission a scheduled run operated under in plain language from the
records — the schedule from the `hutch:scheduler` `schedule run` record, the
bot's tool set from `/v1/bots/{id}`, its posture from `<app-data>/policy/` and
any standing rule that allowed an action from `policy.decision` plus the run's
`standing_rule` `used` record. Rule ids and policy codes stay in data
attributes, not in the sentence.

Drafts live in `<app-data>/drafts/`. A completed run materialises one markdown
draft plus a metadata sidecar carrying the prompt, the sources traced to its
tool execution records (receipt seq, label and target/command) and the
producing run and chat. Files merges fixture files, drafts and user attachments;
opening a deliverable shows its prompt, openable sources, versions, made-in
chat and producing run. Export is explicit only: `Export` writes the file and
its `.hutch.json` prompt/sources sidecar to `HUTCH_EXPORT_ROOT` or
`~/Hutch exports`; the workspace and drafts stay untouched until then. Share is
rendered honestly as unavailable until S4.7; no link leaves the machine.

Attaching a file outside the chosen Hutch workspace asks first every time
(`Allow this file` / `Not this one`), with no remembered grant; only after
Allow is it recorded in Files under `From you`.

```sh
python3 clients/desktop/tools/check_tasks_deliverables.py
python3 clients/desktop/tools/measure_tasks_first_frame.py
```

Evidence: `design/evidence/tasks-deliverables.json` and
`design/evidence/first-frame-s2.10.md`. The first-frame numbers are reported
under S0.8 obligation 3, never waived.

## Private chat surface (S2.11)

New chat carries a Private switch under its button, and the new-chat options
menu also has a Private chat entry. Turning the switch on makes the next New
chat open `#/private`, which is a live-only screen framed with a dashed outline
and a "Private, not saved" label that stays visible in empty, streaming, parked
approval, finished and compact-window states. Closing it, navigating away or
reloading discards the view; nothing is written to the chat list, history,
search, Activity, the morning brief or Feed.

The model panel reads `GET /v1/private/model?bot_id=...&provider=...&model=...`
for every model choice. A cloud model shows the daemon's warning naming the
provider before anything can be sent; a local model shows "A model on this
computer is the only fully private option" and no cloud warning. No send is
possible until the preview for the current provider and model is shown, and a
preview failure blocks sending with its reason shown. Changing the model
mid-chat (when no run is active) re-runs the preview and shows the appropriate
warning again. When the daemon answers `private_model_required`, the screen
says a model must be chosen first and offers the configured provider/model
picker; it never picks a default or falls back to a saved run. The pin guard
also rejects empty provider/model values before calling the channel.

A parked private action renders through the existing S2.4 approval card and
decision lifecycle. The card states that approve class is refused in a private
chat (`private_approval_class_not_supported`, because a standing rule would
outlive the run) instead of offering a control that cannot work; approve once
and deny work normally. Private approvals never enter the global approvals
inbox, brief, Feed or presence snapshot. The run header shows cost so far from
the daemon's run view (unknown is shown as unknown, never zero); the desktop
spend dashboard reads `GET /v1/spend`, so the private run's cost tick is
included in the totals and groupings while no private run row is listed. The
daemon-side proof is the single `budget.tick` record with no content that a
closed private run leaves in the transcript store.

A reload mid-chat starts the private screen empty and says that nothing is
restored, because private live events are memory-only. Reconnect notices say
the same while the stream retries. The close notice tells the user the
conversation was discarded, only the cost record remains as budget ticks with
no content, the spend totals include it, and no private run is listed.

```sh
python3 clients/desktop/tools/check_private_chat.py
python3 clients/desktop/tools/measure_private_first_frame.py
```

Evidence: `design/evidence/private-chat.json`,
`design/evidence/private-chat/*.png` (empty, cloud warning, compact window,
local model, streaming, parked approval, refused approve class, finished,
reload empty, preview unavailable) and
`design/evidence/first-frame-s2.11.md`.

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
