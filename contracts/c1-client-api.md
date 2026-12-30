# C1: Client API contract (v1.23)

Status: v1.4, additive amendment of the Phase 1 v1 pack. Machine shape: [c1-client-api.yaml](./c1-client-api.yaml).
Owner: Lane A. Consumers: desktop client, mobile client, relay, test clients.

## What this contract is

C1 is the only surface a client or the relay uses to talk to the Hutch daemon. It
covers run lifecycle, approvals, budgets, transcripts and settings. Clients never
call a provider, a tool, or a daemon internal directly: every state change goes
through this API, and every user-visible count, cost or status is read from the
transcript store behind it.

The API is versioned from day one under `/v1`. A breaking change takes `/v2`; an
additive change may stay in `/v1` only when an existing client can ignore it and
still be correct.

## Why OpenAPI 3.1

C1 is an HTTP/JSON surface with one stream endpoint. OpenAPI 3.1 gives one
machine-checkable file that generates clients, server stubs and request
validators, and it can describe the SSE endpoint even though the event payload is
defined by C3. C2–C5 are data shapes with no transport, so they use JSON Schema
instead.

## Transport and common rules

- Local HTTP over loopback by default; the relay carries the same payloads over
  its encrypted pipe. TLS terminates at the relay, not at the loopback socket.
- `Authorization: Bearer <local-token>` on every request. The token is minted at
  pairing and lives in the OS keychain; it never appears in a URL, log or
  transcript.
- JSON request and response bodies. Timestamps are RFC 3339 UTC with
  milliseconds. Money is a decimal number of USD, never a float in code.
- Errors use the `Problem` shape in the schema: stable `code`, human `message`,
  `retryable`, and optional `details`. A client must not parse the message.
- Every mutating request carries an `Idempotency-Key`. Replaying the same key
  returns the original result, not a second run, decision or setting change.
- Unknown fields are rejected on requests and ignored on responses, so an older
  client can read a newer daemon without inventing values.

## Run lifecycle

A run is one prompt turn. Hutch mints the run id; no backend is assumed to have a
run object. ACP, for example, has sessions and turns but no run id (S0.2, S0.5).
The daemon binds `run_id` to backend session id plus turn number and returns it
on creation.

| State | Meaning | Terminal |
|---|---|---|
| `queued` | accepted, not started | no |
| `starting` | backend session opening, no prompt sent yet | no |
| `running` | prompt accepted, events may arrive | no |
| `waiting_approval` | parked on a pending approval | no |
| `cancelling` | cancel requested, turn not yet ended | no |
| `completed` | terminal prompt response, `stop_reason: end_turn` | yes |
| `failed` | terminal error or backend failure | yes |
| `cancelled` | terminal prompt response after a cancel | yes |
| `interrupted` | daemon process ended before the prompt response: `stop_reason: error` and `source.ref: supervisor:interrupted` | yes |

`interrupted` is derived from the terminal `run.ended` record, not a new stop
reason: S1.4 stores that pair and S2.3 renders it. An intended stop is
`cancelled`; a crash, failed health check or unexpected exit is `interrupted`.

The prompt response is the run's terminal signal. A cancel acknowledgement is not
completion: `POST /v1/runs/{run_id}/cancel` returns `202` with state `cancelling`
and `terminal: false`, and the run ends only when the original prompt request is
answered and a `run.ended` event is stored. A client that treats the cancel ack
as completion will show a run as finished while the backend is still working
(S0.2).

Backend lifecycles differ. ZeroClaw exposes `session/stop`; OpenCode exposes
`session/close` and does not implement `session/stop` (S0.2, S0.5). C1 never names
either verb: it exposes `create`, `cancel` and the terminal event. The daemon maps
the abstract operation to the backend, and reports a `backend` string for
diagnostics only. No client behaviour may branch on it.

Streaming is bursty and chunk boundaries are arbitrary, including mid-word
(S0.2). `GET /v1/runs/{run_id}/events` is a server-sent event stream with a
monotonic `seq` per run. The client stores the last `seq` it applied and
reconnects with `?after=<seq>`; it must not assume one event per message, one
token per event, or message-sized gaps. Text is assembled from the stream, but
the authoritative content is the `run.ended` payload.

Approvals are not run events. The approval channel is a blocking request in the
source (S0.3, S0.4), so C1 gives approvals their own queue and decision
endpoints. A pending approval changes the run to `waiting_approval`; the run event
stream does not carry `approval.requested` or `approval.decided`. The transcript
endpoint does carry them after the fact, because C3 stores them.

## Daemon control

The desktop shell also drives the engine through four additive control routes.
They are contracted surface now, not daemon internals.

| Route | Meaning | Success |
|---|---|---|
| `GET /v1/daemon/status` | supervisor state, intended state, pid, failure and restart count | `200` `DaemonStatus` |
| `POST /v1/daemon/start` | start the engine; a restart is this route while stopped or crashed | `200` `DaemonStatus`; `409` `already_running`; `502` `start_failed` |
| `POST /v1/daemon/stop` | request an intended stop | `200` `DaemonStatus`; `502` `stop_failed` |
| `POST /v1/daemon/shutdown` | stop and end the channel process, used on shell exit | `200` `{stopped: true}` |

There is no separate `restart` route in v1: the desktop Restart action calls
`POST /v1/daemon/start`, and a running engine answers `already_running`.
`DaemonStatus.state` is one of `running`, `starting`, `unreachable`, `stopping`,
`crashed` or `stopped`; `intended` is `running` or `stopped`. A failed stop is
never hidden: the supervisor records the `stop_failed` failure and the next
status reports it. Every route requires the same bearer token; `status` has no
body. Clients send the `Idempotency-Key` on the mutating control routes as the
common rule requires, but supervisor state is the authority: a repeated `start`
while running returns `already_running`, not a cached first response.

## Approvals

An approval must let a client show the action, the target, the full command or
URL where one exists, the cost so far, and whether the source summary was
truncated. ACP's approval `rawInput` carries only a tool name, and its summary
truncates values at about 80 characters (S0.3). The client therefore never
reconstructs an approval from ACP fields; it reads C1's approval object.

Required approval fields are `id`, `run_id`, `state`, `action`, `target`,
`command`, `summary`, `summary_truncated`, `cost_so_far`, `source`, `options`,
`requested_at` and `expires_at`. The fields that matter to the card are:

- `action`: the class and tool name, e.g. `send` / `http_request`.
- `target`: what the action reaches (path, URL, app, domain, recipient, command
  or another typed target). The policy target vocabulary defines the valid
  kinds; a client displays `value` rather than inventing a missing one.
- `command`: the full command or URL when the source provides one, otherwise
  `null`. This is the field the UI shows in mono, not the truncated summary.
- `summary` and `summary_truncated`: the source text and an explicit flag when it
  was cut. Never silently pad or guess the missing tail.
- `cost_so_far`: the run's Hutch-computed spend at park time, with `known`
  false when the model has no usable price.
- `source`: backend, source approval id, and the correlated tool-call id when
  known. Approval ids never equal tool-call ids (S0.4), so `correlation` is
  `sequence` and both ids are stored.
- `options`: the choices offered (`approve_once`, `approve_class`, `deny`).
- `requested_at` and `expires_at`: park time and fail-closed bounded expiry. The
  source's 3600 s session timeout is not a product approval timeout (S0.3).

`policy_reason` and `decision_id` are optional nullable fields with default
`null`: C2's reason code and decision id that produced the park, matching
`approval.requested` in C3. Existing responses and the pre-policy records remain
valid without them, and S2.4's direct store read keeps working. The daemon's
`Approval` projection already reads both values; emitting them in the C1
response is a named Lane A follow-up in this amendment's PR.

A decision is `approve_once`, `approve_class` or `deny`. `approve_class` creates
a standing rule only through C2's rules: scope, expiry, use counter, and no
standing rule for the barred classes. The decision response returns the approval
with its new state; the run resumes only after the decision is recorded. When
`approve_class` omits `standing_rule`, the shipped daemon defaults to
`action_class` scope on the approved action's class, a 7-day expiry and
`max_uses: 100`; clients should send explicit scope, expiry and max uses.

## Standing rules

The `/v1/standing-rules` surface shipped in S1.6 is contracted surface here. A
rule is a scoped, expiring, counted allowance created by `approve_class` or by
the create route. No rule may authorise `pay`, `sign` or `delete`, and no rule
may authorise a new send; only the thread-bound reply exception described in C2
is accepted.

| Route | Meaning | Success |
|---|---|---|
| `GET /v1/standing-rules` | list rules in id order; `state` is the effective state at response time | `200` `[StandingRule]` |
| `POST /v1/standing-rules` | create from `StandingRuleCreateRequest` | `201` `StandingRule`; replayed key `200` |
| `PATCH /v1/standing-rules/{rule_id}` | edit scope, expiry or `max_uses` from a non-empty `StandingRulePatch` | `200` `StandingRule` |
| `POST /v1/standing-rules/{rule_id}/revoke` | revoke a rule; repeating returns the same revoked view without a second event | `200` `StandingRule` |

Every mutating route requires `Idempotency-Key` (at least 8 characters) and
replaying a key returns the existing rule with `200`; a missing or short key is
`400 idempotency_key_required`. Malformed JSON, unknown fields and an empty
patch are `400` (`invalid_json`, `unknown_field`, `empty_patch`); parse-time
missing or malformed rule fields are `400 invalid_standing_rule`; an unknown
rule is `404 unknown_standing_rule`; method mismatches return `405
method_not_allowed`. `GET /v1/standing-rules/{rule_id}` is not provided. Rule
semantic failures are `409`: barred classes return `denied_barred_class`; new
sends, changed recipients, bulk sends and scope mismatches return
`denied_send_not_reply`; an attachment returns `denied_attachment_in_reply`;
other invalid rule values return `invalid_standing_rule`; editing a revoked
rule returns `denied_standing_rule_revoked`.

Create requires `action_class`. In `approve_class`, `action_class` is optional;
omitted or empty means the approved action's class, and a present value must
match it. `send_exception` carries `thread_id`, `user_participated`,
`same_recipients`, `attachment_count` and optional `recipients`; it is accepted
only for a `send` rule scoped to the single existing thread recipient, with
`user_participated: true`, `same_recipients: true`, no attachment and exactly one
recipient. A rule edit keeps a send rule bound to its sender scope.

`StandingRule` is the shipped response shape: `id`, `action_class`, `scope`
(`kind`, `value`), `state` (`active`, `revoked`, `expired`, `exhausted`),
`expires_at`, `max_uses`, `uses_used`, `send_exception` (the four validated
thread fields, or `null`), `created_at`, `updated_at` and `revoked_at`. It omits
C2's policy-side `created_from_approval_id`, `created_by` and `revoke_reason`;
C2's `StandingRule` remains the policy-layer shape and C1 does not invent fields
the daemon does not ship.

## Budgets and cost

`GET /v1/budgets` and the budget fields on a run expose costs Hutch computes
itself. ZeroClaw's own ledger priced a real run at `$0.00` with every token
unpriced (S0.4), so a provider's `cost_usd` is never treated as a price.

Each budget entry carries the generation id, serving endpoint, model, input,
output, cached-input and (optional, v1.4) cache-write token counts, the unit
prices used, the computed USD figure and the provider figure when one is
available. `priced_tokens` and
`unpriced_tokens` are separate; `pricing_available: false` means the cost is
unknown, never zero. Reconciliation is a state (`pending`, `matched`, `mismatch`,
`unavailable`), not a silent correction. A client shows the difference when the
state is `mismatch`.

## Transcripts

`GET /v1/runs/{run_id}/transcript` returns the C1 projection of the append-only
C3 records for the run: mapped events as `TranscriptEvent` (`seq` is the store
sequence) and explicit `unmapped` entries, in store sequence. `TranscriptEvent.type`
mirrors C3's event-type enum, including the v1.2 additions (`standing_rule`,
`routing.decision`, `routing.fallback`, `routing.fallback_served`,
`cache.measurement`); store-scoped standing-rule events have no run transcript
entry. The live event
stream is a convenience view of the same records minus approval events; the
transcript endpoint is the audit view. An event that cannot be mapped is never
dropped (S0.4), and a client must render the unmapped count rather than hide it.

`GET /v1/runs/{run_id}/detail` returns the joined shape S1.4 exposes and S2.3
and S2.5 consume: `run`, the full `events` and `unmapped` C3 records,
`tool_calls` joined to their approvals and receipts by sequence, and
`next_cursor`. The join is `run_id` + sequence + tool name; `correlation` is
`sequence`, and approval ids are never compared to tool-call ids (S0.4). The
receipt on the join is an association summary: its `run_seq` points at the full
unified receipt in the events array, where command, target, output and recorded
time are read. `run_cap_usd` is the per-run cap snapshot recorded on `run.started.run_cap_usd`
at run start, falling back to the read-time policy cap for runs recorded before
v1.4; it is `null` when no cap was set.

## Settings

`GET/PATCH /v1/settings` covers budgets, the approval timeout, transcript
retention, private-run defaults and routing references. It does not carry
provider keys: those live in the OS keychain and are referenced by C4's key ids.
A settings patch is validated against C2 and C4 before it is accepted; a client
never writes a policy or provider shape directly.

## v1.3 contracted surface

The v1.3 amendment contracts the extension routes and records shipped since
v1.2. These routes are additive surface under `/v1`; every existing consumer
can ignore them.

### Bots and memory

`GET /v1/bots` lists configured bots plus the implicit main bot, in id order.
`POST /v1/bots` creates a bot (201, or 200 on a replayed Idempotency-Key);
`GET /v1/bots/{bot_id}` and `PATCH /v1/bots/{bot_id}` read and edit one. Every
bot view carries `id`, `configured`, `name`, `face`, `job_description`,
`persona`, `tools`, `workspace`, `schedule`, `triggers`, `memory`, `model`,
`paused` and `paused_since`.
The implicit main bot has `configured: false` and null fields for unset config.
Bot config carries no identity colour field today (T3 recorded the absence); C5
remains the source of avatar identity colours. Requests reject unknown fields;
a mutated `model` null removes the router pin.
Memory is local Markdown; a run's memory write is contracted in C3 as
`memory.write` and a job-chat hand-off as `handoff`, matching the records the
daemon writes. Shipped writes still ride `tool.proposed`/`tool.executed` and
`hutch:handoff` unmapped records; the C3 writer is a named follow-up.

### Skills and gate

`GET /v1/skills` returns summaries, `GET /v1/skills/{skill_id}` returns the
full folder contents and `POST /v1/skills/{skill_id}/gate` accepts
`{digest}` and returns `{skill_id, digest, gate}`. `gate` carries `passed`,
`accepted_digest` and `accepted_at`; a digest mismatch is `409
gate_digest_mismatch`, an unknown skill is `404 unknown_skill`, and a missing
digest is `400 digest_required`.

### Coding lane and diffs

`POST /v1/coding/runs` requires `Idempotency-Key` and takes
`{prompt, bot_id, chat_id}`; `private: true` is refused `400
private_not_supported`. It returns a `Run` with `backend: "opencode"`, the
managed coding selector. `GET /v1/coding/runs/{run_id}/diff` returns the
current `DiffArtifact`; `POST .../diff/apply` and `POST .../diff/discard`
return the updated artifact. An artifact carries `artifact_kind: "coding_diff"`,
ids, workspace, summary, structured `files`, `patch`, `blocked_commands` and a
`state` (`pending_approval`, `applied`, `partially_applied`, `rejected`,
`aborted`, `empty` or `discarded`). Coding records are contracted in C3 as
`diff.artifact`; the shipped writer still uses unmapped `hutch:coding` records.
v1.4 adds optional `checks` and `self_review` fields to `DiffArtifact` and the
matching `coding_checks` C3 payload variant, covering the shipped lint/test gate
and self-review records.


### Coding workspace engines, workspaces and sessions

C1 1.18.0 adds the coding workspace routes beside the legacy `/v1/coding/runs`
compatibility surface. Engines (`opencode`, `command_code`) are operator-installed
ACP binaries, never C4 providers. `GET /v1/coding/engines` reports install,
authentication mode availability, cached real handshake capabilities and active
pool processes; `POST /v1/coding/engines/{engine}/probe` runs a real
`initialize` + `session/new` handshake in an isolated probe directory without a
model call.

`POST /v1/coding/workspaces` registers an existing writable directory, returns
Git branch/status and trust state, and adds a policy path allowlist plus a
conservative development-command allowlist (all consequential commands still
park through PolicyGate). Trust is explicit per workspace and defaults false;
`POST .../trust` toggles it. `POST .../worktrees` creates a local worktree with
argv `git worktree add` on a validated branch name and never resets, cleans or
switches the user's checkout. `GET .../changes` returns bounded real `git diff`
output with untracked files rendered as additions; `POST .../commit` starts a
policy-gated commit run and never pushes.

`POST /v1/coding/sessions` creates an engine session after capability
negotiation (`session/new`, model/effort/mode validated against advertised
options). Sessions persist metadata in `coding/sessions.json` and mirror each
change as a session-scoped `hutch:coding` unmapped C3 record; status, title,
counts and cost are computed from the transcript store. `POST .../resume`
restores the engine session via `session/load` (replay notifications dropped),
`POST .../messages` starts a run and streams real engine events on the ordinary
`/v1/runs/{run_id}/events` route, `POST .../cancel` sends `session/cancel`,
`POST .../mode` switches build/plan, `GET .../changes` adds a conflict guard
against outside edits, and `GET/POST .../checks` runs `.hutch/checks.json`
commands as argv arrays gated command by command through PolicyGate on a trusted
workspace. Every engine `session/request_permission` is normalised by the
engine adapter, fails closed on unknown shapes, enforces workspace/secret/
destructive-command blocks, and parks through `/v1/approvals`.

### Scheduler, triggers, digest, brief and watchers

`GET /v1/digest` returns the latest morning digest (`404 digest_not_ready`
before production) and `POST /v1/triggers/webhook/{path}` returns a
`WebhookResult` (`kind: "webhook"`, `path`, `matched`, `results` of
`SchedulerReport`). The digest is built from public `run.started` records in
its window: its `spend` section is the public-run total, while `GET /v1/spend`
carries the private-inclusive total used by caps; the public subset agrees.
`GET /v1/brief` returns the latest morning brief (`404 brief_not_ready`).
Brief lines carry `line_id`, `kind`, `text` and `source`, and the brief carries
priorities, overnight changes, waiting approvals, the standing-rule audit and
cited record sequences. C3 contracts `schedule`, `trigger`, `digest`, `brief`
and `watcher` event types matching these records; session-scoped writes remain
valid history until the writer follow-up lands.

### Channel job chats and origin

The channel message shape is `ChannelMessage`: `channel`, `conversation_key`,
`job_chat_id`, `title`, `message`, `message_id`, `sender`, `action`
(`start`/`steer`) and `target` (`chat_id`, `message_id`, `subject`,
`references`). `RunOrigin` documents the `run.started.source.ref` forms:
`supervisor`, `router`, `channel:<channel>`, `schedule:<bot_id>`,
`trigger:<bot_id>:<index>` and (v1.4) `client:<platform>`; v1.4 also carries the
client `platform` field on the projection. C3 contracts the same message as the
`channel.message` event type; the shipped writes still use `hutch:channel`
unmapped records.

### Private runs

`GET /v1/private/model` takes optional `bot_id`, `model` and `provider` query
parameters and returns `PrivateModelPreview`: chosen `model`, `provider`,
`provider_name`, `provider_kind`, `local`, `fully_private`, a plain-language
`warning` naming the provider for a cloud model (null for a local model) and
the `local_option` note. `private: true` on `POST /v1/runs` stays the private
switch; the private run returns no transcript records, omits memory and leaves
only cost-only `budget.tick` records with `bot_id`. `approve_class` is refused
for private approvals, and redacted private approvals carry empty content
fields. C3 adds the `bot_id` budget-tick field and optional `private` approval
markers without content fields.

### Spend, housekeeping and context accounting

`GET /v1/spend` returns the `SpendRollup` over every `budget.tick`, including
private ticks: `available: true`, `source: "transcript_store"`,
`provider_grouping`, `totals`, `runs` (public run ids only), `days`, `bots`,
`providers` (with `provider_fields`) and `action_classes`. Buckets carry
`spent_usd` and `amount_usd` null when unpriced, `known_subtotal_usd`,
`priced_tokens`, `unpriced_tokens`, `cost_records`, `unpriced_records`,
`known`, `pricing_available` and `basis`. No content fields exist.

`GET /v1/housekeeping/routes` returns `HousekeepingRoutes`: `available`,
`source: "housekeeping_effective_routes"`,
`selection: "cheapest_available_tier"`, `budget_policy: "one_per_run"`, the
shared `budget` caps, one `step` entry per housekeeping step and the
`private_runs` rule. An available step names provider, model, tier, rule id
and reason; an unavailable step says why.

`RunDetail.context_accounting` is the additive, optional accounting object for
the run's outbound context (`original_tokens`, `layer_one_tokens`,
`after_tokens`, `context_length`, `threshold_tokens`, `condense_count`,
`blocked`). v1.4 makes every numeric field nullable and optional with default
`null`, so a blocked-only run can carry `blocked: true` without inventing
numbers; a fired condense still fills them. Shipped PR #53 records condense data as adjacent `hutch:context`
records; the C1 projection is a follow-up.

### Push and pairing

`GET /v1/push/devices` lists redacted `PushDevice` records; `POST
/v1/push/devices` registers `{platform, token}` and returns the view. `POST
/v1/push/test` requires `Idempotency-Key`, takes optional `{summary}` (up to
200 characters), parks a proof approval (`201`, replay `200`) and never echoes
the token. `POST /v1/pairing/sessions` returns a single-use `PairingSession`
(`session_id`, `code`, `expires_at`, `qr`, nullable `qr_svg`); `POST
/v1/pairing/complete` consumes `{session_id, code, platform, token, public_key,
device_name}` and returns the paired `PushDevice`; `GET /v1/pairing/devices`
lists paired devices and `DELETE /v1/pairing/devices/{device_id}` returns
`{id, removed: true}`. C3 contracts a `pairing` event; pairing currently writes
only a daemon audit line and the event writer is a follow-up.

### Voice sessions (Phase 1 extension routes)

Bearer-gated loopback extension routes under `/v1/voice/*` (no WebSocket, no
binary audio in Phase 1; audio stays in the daemon-supervised `hutch-voice`
host):

- `GET /v1/voice/status` — `{available, engine_running, engine_version,
  synthetic, models, active_session, devices}`; cheap preflight, never spawns
  the host.
- `GET /v1/voice/models` — catalog + installed flags + install job status.
- `POST /v1/voice/models/{id}/install` (`202` job; optional `{source}` local
  archive path; explicit opt-in) and `DELETE /v1/voice/models/{id}` (`204`;
  `409 voice_model_in_use` while a session is active or installing).
- `GET /v1/voice/events?after=N` — SSE `voice.model` progress events
  (`downloading`, `verifying`, `extracting`, `installed`, `failed`).
- `GET /v1/voice/devices` and `POST /v1/voice/devices` (`{input?, output?}`)
  — enumerate/select audio devices (persisted in
  `<app-data>/voice/preferences.json`).
- `POST /v1/voice/sessions` — `{mode?: "local"|"cloud", session_mode?:
  "hands_free"|"push_to_talk", bot_id?, private?, voice?, asr_model?,
  tts_model?, device_in?, device_out?, barge_in?, provider?, model?,
  idempotency_key?}` (optional `Idempotency-Key` header). `barge_in`
  (boolean, default `true`; anything else is `400 invalid_field`) lets the
  microphone cut in while Hutch speaks; `false` gates the microphone during
  playback and leaves only the explicit `/interrupt`. Omitting it keeps the
  earlier behaviour, so older clients and daemons stay compatible. `201` snapshot; `409
  voice_session_active`; `403 voice_cloud_not_available` (cloud realtime is
  deferred to Phase 2); `409 voice_model_missing`; `503 voice_engine_missing`,
  `voice_device_unavailable`, `voice_host_io`, `voice_start_timeout`.
- `GET /v1/voice/sessions/{id}` — snapshot `{session_id, state, detail, epoch,
  utterance_id, run_id, partial, error, mode, session_mode, bot_id, private,
  muted, device_in, device_out, created_at}`.
- `GET /v1/voice/sessions/{id}/events?after=N` — SSE `voice.state`,
  `voice.partial`, `voice.final`, `voice.error`, `voice.level` with envelope
  `{seq, session_id, epoch, state, detail, partial, run_id, error, at, ...}`;
  `Last-Event-ID` is also accepted and the stream closes with the session.
- `POST /v1/voice/sessions/{id}/interrupt` (`202`; manual barge-in),
  `/mute` (`{muted}`), `/mode` (`{mode}`), `/talk` (`{held}` for
  push-to-talk).
- `DELETE /v1/voice/sessions/{id}` (`202`) — cancels the active run, releases
  audio devices and stops the host.

Final user transcripts start normal C1 runs (prompt, C3 records, approvals,
private path); partial transcripts stay in memory only and no audio is stored.
Voice never approves actions. These routes are extension candidates pending a
C1 versioned amendment; additive fields may land later without breaking older
clients.

### Setup and subscriptions

`GET /v1/setup` returns `SetupState` (`setup_complete`, provider view,
workspace, default_workspace, bot and engine status). `POST
/v1/setup/provider/key` (`provider`, `key`, optional `model`) and `POST
/v1/setup/provider/local` (`provider`, optional `api_base`, `model`) return
`ConnectOutcome`; `POST /v1/setup/workspace` (`path`) returns
`WorkspaceOutcome`; `POST /v1/setup/bot` (optional `name`) returns the main
`BotView` (201 created, 200 existing). Setup mutations are state-idempotent and
do not require an Idempotency-Key. The subscription surface serves `GET
/v1/setup/subscriptions` and `GET /v1/setup/subscriptions/{id}` (`oauth`,
`plan_key` and `prohibited` entries with their status and optional sign-in
attempt), `POST/DELETE .../sign-in`, `POST .../key`, `POST .../check` and
`DELETE /v1/setup/subscriptions/{id}`. `GET /v1/providers/keys` returns
`ProviderKeyLimits` (`active`, key records with references and limits, and ZDR
flags). Keys are keychain references only, never raw secrets in a response.

### Approval origin and context fields

`Approval` gains optional nullable `decided_by` (`client`, `phone` or
`telegram`, default null) and `intent_flag`. Phone origin is earned only by a
verified signature from a live paired device; the unsigned
`X-Hutch-Client: android` claim is refused. Telegram origin is recorded only
when an authorized callback from the paired user in the configured private chat
matched the exact prompt and offered action. `Approval::to_json` serializes
`decided_by`.

## v1.4 amendment (December 18, 2026)

C1 moves to `1.4.0` additively. `Run` references `RunOrigin` through optional
`origin` (the field the daemon already projects); `RunCreate` accepts optional
`ClientOrigin` (`{platform: "desktop" | "phone"}`); `RunOrigin` adds kind
`client` and the nullable `client` field, with `ref` accepting `client:<platform>`.
`RunDetail` references the run response unmapped shape and its `run_cap_usd`
reports the `run.started.run_cap_usd` snapshot with the read-time policy cap as
the legacy fallback. `BudgetEntry` gains optional `cache_write_input_tokens`;
`DiffArtifact` gains optional `checks` and `self_review` fields matching the C3
`coding_checks` records; and `ContextAccounting` numeric fields become nullable
and optional for blocked-only runs. `ChannelMessage` is referenced by run
transcript/detail unmapped entries when `source` is `hutch:channel` and `reason`
is `channel message`. Existing clients that ignore the new fields remain
correct; writer projections for the new fields are follow-ups.

## v1.5 amendment (December 23, 2026)

C1 moves to `1.5.0` additively with the Feed instructions surface. `GET
/v1/feed/instructions` returns `FeedInstructions` (`exists`, `content`,
`updated_at`, and `versions` newest first as `FeedVersion` `id`, `label`,
`saved_at`); before the first save `exists` is false, `content` is empty and
`updated_at` is null. `PUT /v1/feed/instructions` (`content`, optional `label`)
saves the text and `POST /v1/feed/instructions/restore` (`version_id`) saves an
earlier version's text as a new version labelled `Restored: <label>`; both
return `FeedInstructions` plus `changed`. Identical text adds no version and
returns `changed: false`, so these writes are state-idempotent and take no
Idempotency-Key. `content` is at most 16384 UTF-8 bytes with no NUL and may be
empty; `label` is one line of at most 80 characters and defaults to `Saved`.
Problems: `invalid_instructions` and `unknown_field` (400), `version_not_found`
(404), `feed_store_error` (500). The daemon only stores and serves the text:
nothing reads it on a schedule yet, so clients must not describe it as acted on.
Existing clients that ignore the new routes remain correct.

## v1.6 amendment (December 23, 2026)

C1 moves to `1.6.0` additively with assistant pause. Every bot view carries
`paused` (boolean) and `paused_since` (RFC 3339 time, null while running). A
1.6 daemon always sends both; a view without them comes from an older daemon,
which has no pause, so the assistant is running. `PATCH /v1/bots/{bot_id}`
accepts `paused: true|false`, alone or with other edits; it is refused on `POST /v1/bots`, a non-boolean is `400 invalid_bot`,
and the implicit main bot (no config file) cannot be paused (`404
unknown_bot`). Pause is runtime state kept beside the bot config, not part of
it. A change that sets only `paused` does not validate or rewrite the config
file; sent with other edits, the edits are saved first and a failure to write
the pause answers `500 internal_error` saying the other changes were saved.

A paused assistant starts nothing on its own: scheduled runs and event
triggers (file, URL, email, webhook, watcher) record a skipped firing with
reason `paused` instead of a run. Skipped firings advance the schedule and the
trigger baseline, so resuming never replays what was skipped. Runs the user
starts themselves are not blocked. If an assistant's pause state cannot be read
the firing is skipped with reason `pause_state_unreadable`. `GET /v1/bots/{id}`
answers `500 internal_error` naming the file, and `GET /v1/bots` lists that
assistant as paused with `paused_since` null (it will not run on its own), so
one bad file does not hide the other assistants; setting `paused` either way
repairs the file. Files for assistants that do not exist are ignored. Clients must not
show an assistant as paused from anything other than this field. Existing
clients that ignore the new fields remain correct, except that a client which
validates bot views strictly against 1.5 must accept the two new properties.

## v1.8 amendment (December 24, 2026)

C1 moves to `1.8.0` additively with session transcript export.
`POST /v1/exports/transcript` is a read-only formatting route (no `Idempotency-Key`
and no transcript records written) taking `TranscriptExportRequest`:
`format` (`markdown` or `json`), `run_ids` (1..=200 unique ids matching
`[A-Za-z0-9._:-]{1,128}`), optional `session` (`id`, `title`, `kind`
`main|chat|job|task`, `assistant_id`, `assistant_name`; UTF-8 byte bounds and no
control characters other than space) and optional `allow_live_private` (default
`false`). Unknown fields are rejected. It returns `TranscriptExportResponse`:
`schema_version` (`1.0.0`), `export_schema` (`hutch.transcript.export`),
`format`, `content_type`, `filename`, `content`, `run_ids`, `record_count`
(mapped events plus explicit unmapped records) and `exported_at`. The JSON
document is deterministic for a fixed `exported_at`: fixed field order, runs in
request order, records ascending by `run_seq` then `store_seq`, C3 records and
unmapped records verbatim, totals with honest unknown cost and an empty
`warnings` list unless a truthful note is required. The Markdown document has
YAML frontmatter, a session header and metadata table, ordered user/assistant
turns, preserve-by-fence code blocks, structured collapsible tool, approval and
record sections (budget table, policy/routing/cache/context/standing-rule
records), an `Other records` appendix and an `Unmapped records` appendix; it
escapes raw HTML control tags and uses fences longer than any backtick run in
the payload. Every string is re-scrubbed through the fail-closed secret scrub;
a scrub failure answers `503 scrub_unavailable` with no content. Private run
ids are refused with `403 private_run_not_exportable` (including tick-only
runs); with `allow_live_private: true` a currently live private run is exported
from the daemon's in-memory state with a warning, `filters.private_excluded:
false`, and no persistence, while an ended private run still refuses. The
convenience route `GET /v1/runs/{run_id}/export?format=markdown|json` (format
defaults to `markdown`) returns the same response shape. Problems:
`invalid_json`, `invalid_request`, `invalid_format`, `run_ids_required`,
`too_many_runs`, `invalid_run_id`, `invalid_session` (400), `private_run_not_exportable`
(403), `run_not_found` with `details.run_id` (404), `method_not_allowed` (405),
`export_too_large` over 32 MiB (422) and `scrub_unavailable` (503). Existing
clients that ignore the new routes remain correct.

## v1.9 amendment (December 27, 2026)

C1 moves to `1.9.0` additively with agents, the first stage of the agents,
bots and conversations blueprint. An agent is what `/v1/bots` serves: the same
config files and memory, now rendered as one ZeroClaw agent each, so a run
opens its session with the agent's alias and its workspace as the file and
shell boundary.

- `GET /v1/agents` lists agents, the main agent first then by id. Each
  `AgentView` is the bot view plus `state` (`active` or `archived`),
  `archived_at` and `origin` (`kind` `user|template|clone|package`, `source`,
  `version`). `?state=` filters by lifecycle.
- `POST /v1/agents` takes a `BotCreateRequest`, or `{"template_id": ...}` to
  add a ready-made template, whose origin records the template version.
- `PATCH /v1/agents/{agent_id}` with `{"state": "archived"|"active"}` alone
  archives or restores; any other body edits as `PATCH /v1/bots` does.
  Archiving withdraws the agent's proxy token and cancels its live turn at
  once, refuses new runs (`409 agent_archived`), and skips its scheduled and
  triggered firings (reason `archived`); its config, memory and history stay.
  The main agent cannot be archived (`409 main_agent_not_archivable`).
- `POST /v1/agents/{agent_id}/clone` copies the spec under a new `id` with an
  empty memory file, no memory grants, a new workspace under
  `agent-workspaces/<id>` unless one is named, and the source's model choice.
  A clone with a schedule or triggers starts paused.
- `GET /v1/agent-templates` lists the ready-made catalog with each template's
  `version`.

`/v1/bots` keeps serving bot views unchanged and now answers with
`Deprecation: true` and `Link: </v1/agents>; rel="successor-version"`.
`POST /v1/runs` now refuses an agent id with no config (`404 unknown_bot`), an
agent whose workspace folder is missing (`409 workspace_missing`) and an agent
that already has a live run (`409 agent_busy`), instead of running it on the
main agent's session with no tool scoping. The implicit main agent before
setup still runs. All mutating agent routes take `Idempotency-Key`.

### Conversations (same amendment)

A conversation is a persistent thread stored as C3 1.6 records. Each agent in
it keeps its own ZeroClaw session, reused while live, reopened with
`session/load` after an idle close or a restart, and replaced (with the last
six messages sent ahead of the next prompt) when it cannot reload.

- `GET /v1/conversations` lists conversations, newest activity first, with
  `kind`, `agent_id`, `archived` (`false` by default, `true` or `all`),
  `limit` and an opaque `cursor`.
- `POST /v1/conversations` creates a direct conversation (`kind: dm`) with
  `agent_id` (the main agent when omitted) and an optional `title`. Routine
  and channel conversations are made by Hutch; `group` answered
  `400 unsupported_kind` in 1.9 and is accepted from 1.10.
- `GET` and `PATCH /v1/conversations/{id}`: `{title}` renames, `{archived}`
  archives or restores. Archiving cancels running turns, drops waiting ones and
  closes the conversation's engine sessions; posting into an archived
  conversation answers `409 conversation_archived`.
- `GET /v1/conversations/{id}/messages?after=<conv_seq>&limit=` pages
  messages oldest first; `next_after` resumes.
- `POST /v1/conversations/{id}/messages {text, in_reply_to?}` answers `202`
  with the message id and one queued turn per answering agent. An agent
  answers one turn at a time across all conversations; a message for a busy
  agent waits (up to 20 per agent per conversation, then `429 queue_full`).
  Text is at most 32 KiB (`413 message_too_large`). The agent's answer is a
  `message.posted` record authored by the agent.
- `POST /v1/conversations/{id}/cancel` answers `202` with the runs being
  cancelled and the waiting turns dropped; `turn.ended` is terminal.
- `POST /v1/conversations/import {source, chats}` imports the desktop's
  `chats.json` or the TUI's run-derived chats once: each chat becomes a direct
  conversation keyed `import:<source>:<id>`, and its runs become the user's
  prompt and the agent's final text with the runs' own times. Importing again
  answers `already_imported`. An imported conversation's next turn opens a new
  engine session with its last six messages sent ahead.
- `GET /v1/conversations/{id}/events?after=<conv_seq>` streams the
  conversation's C3 records as server-sent events; streamed text and tool
  calls stay on `/v1/runs/{run_id}/events` for the `run_id` in `turn.started`.

Hutch keeps two kinds of conversation itself. A Telegram or email peer posts
into its own `channel` conversation (author `peer`), keyed by channel, sender
and chat; a message that arrives while the main agent is answering something
else is queued and answered, and the peer is told it was queued. Schedules,
watchers and triggers post into the agent's `routine` conversation (author
`hutch`); a firing that comes due while the agent is busy waits up to 30
minutes and runs after the turn, and the scheduler records `queued` with the
turn id. A further firing while one is still waiting is skipped with reason
`already_queued`.

Every mutating conversation route except cancel takes `Idempotency-Key`; a
replayed key answers with the first response. `POST /v1/runs` no longer
answers `409 run_active` because another agent is running; runs for different
agents proceed together, and the engine keeps at most four sessions open by
default (`409 session_pool_full` when all are answering).

## v1.10 amendment (December 27, 2026)

C1 moves to `1.10.0` additively with group conversations, hand-off and
delegation, stored as C3 1.7 records.

- `POST /v1/conversations {kind: "group", lead_agent_id, member_ids,
  mention_rule?, title?}` creates a group of 2 to 8 agents, the lead included
  (`400 invalid_roster` otherwise). `mention_rule` is `lead` (default) or
  `mentions_only`.
- A message in a group goes to the agents it mentions (`@id` or `@name`, not
  inside a word or an address); with no mention it goes to the lead, or, under
  `mentions_only`, to nobody and is shown to each agent on its next turn. The
  `202` lists the turns it queued, possibly none.
- An agent's reply that mentions other agents in the group queues a turn for
  each, in its own engine session, for at most three rounds per person's
  message; a reply that mentions nobody settles the round. Past the third
  round Hutch posts a `hutch` message instead. Each group turn's prompt names
  the group's agents and carries what was said since that agent last spoke.
- Every group turn is checked by policy against the person's message that
  started it. An agent's message never stands as intent and never approves an
  action; approvals stay with the approval routes and the person.
- `PATCH /v1/conversations/{id}` also takes `{lead_agent_id}` (an agent in
  the group) or `{mention_rule}`; on a direct conversation they answer
  `409 not_a_group`.
- `POST /v1/conversations/{id}/participants {agent_id}` adds an agent (at most
  8; `409 roster_full`); adding a member again changes nothing.
  `DELETE /v1/conversations/{id}/participants/{agent_id}` removes one: its
  waiting turns there are dropped and its running one cancelled. The lead
  cannot leave (`409 lead_cannot_leave`).
- A participant's `role` follows the current lead.
- `POST /v1/conversations/{id}/handoff {agent_id, task, item_ids?}` answers
  `202` with a new `job` conversation (`parent_id` the source), the task
  message and its turn, and the hand-off view (`from_chat`, `to_bot`, `task`,
  `items`). Only the declared messages of the source travel, appended to the
  agent's prompt; an unknown or repeated item answers `400 invalid_handoff`,
  more than 20 items `400 too_many_items`, items over 64 KiB together
  `413 handoff_too_large`. The job's turn runs through the engine, the agent's
  tools and policy like any turn, and policy reads the task as its intent. The
  source conversation gets a `hutch` message naming the job. `hutch-daemon
  handoff` now calls this route; its `--chat FILE` form, which called the
  provider with no tools or policy, is removed.

Delegation lets an agent hand a sub-task to another agent inside its own
turn, with ZeroClaw's `delegate` tool:

- `delegates` on `POST`/`PATCH /v1/agents` (and `/v1/bots`) lists up to 3
  agents this one may delegate to; the `AgentView` shows it. Each must exist
  (`400 unknown_delegate`), be active (`409 delegate_archived`) and use no tool
  the delegating agent cannot (`409 delegate_wider`). A clone starts with none.
- Every `delegate` call is decided by Hutch's delegation gate, recorded as a
  `policy.decision` matched to `bot-delegates:<agent>`. It is refused with
  `denied_barred_class` when the target is not on the list, is archived, is
  answering another turn, has become wider than the delegating agent since the
  list was saved, when the call reaches more than 3 agents or more than 3 are
  already working in the turn, when it asks for background or task-management
  actions, in a private run, and when the call cannot be read in full.
- An allowed call runs in ZeroClaw's bounded mode, capped by the delegating
  agent's own tools and workspace, and its model calls bill the delegating run.
  It shows as `delegation.started` and `delegation.ended` under that run, not
  as a new participant. Cancelling the turn cancels the delegate. ZeroClaw caps
  chains at depth 2; a bounded delegate cannot itself delegate under Hutch's
  supervised profiles, so in practice a chain stops at one level.

Channel peers still post only into their own `channel` conversation; a
Telegram or email group chat with several peers is not a group conversation
yet.

## v1.11 amendment (December 27, 2026)

C1 moves to `1.11.0` additively with bot packages, stored as C3 1.8 records.
A bot package is a signed `hutch.bot-package` file holding up to 8 agent
templates, an entry conversation preset (`dm` or `group`, lead, members,
mention rule, opening message), the permission profile those templates imply
and skill references. Sharing means passing the file on; there is no hosted
catalog.

- `POST /v1/bot-packages/export {id, name, version, agent_ids, entry,
  skills?}` signs the named agents and preset with the user's Ed25519
  publisher key, made in the OS keychain on first use, and answers the file
  and its `digest`. Only the spec travels: name, face, job, persona, tools,
  schedule, and delegates within the export. Memory, memory grants,
  workspace paths, triggers, model choice, credentials, transcripts and rules
  never do. An agent whose text holds a saved secret answers
  `422 package_contains_secret`.
- `POST /v1/bot-packages/review {package}` verifies the signature and the
  file and answers what installing it would do, with nothing created: the
  `action` (`install`, `update`, `already_installed`, `older_version`,
  `publisher_changed`), the publisher key, its fingerprint and whether it is
  the user's own, each agent with the id it would get, the entry preset, the
  permission profile, `permission_words` (the same in plain sentences),
  `missing_skills` and `conflicts`. A file whose signature fails answers
  `422 invalid_signature`; one with an unknown key, a repeated key, a
  permission profile its agents do not imply, a delegate wider than its
  parent or an entry naming an agent it does not hold answers
  `422 invalid_package`; one over 256 KiB answers `413 package_too_large`.
- `POST /v1/bot-packages {package, digest}` installs the file the review
  showed. A digest that no longer matches answers `409 digest_mismatch`.
  Each template becomes agent `<package id>-<template id>` with a new empty
  workspace under app data, empty memory, no triggers, the default model and
  origin `package`; a scheduled agent is added paused. The entry conversation
  is created and the opening message posted as a `hutch` message, never as a
  person's turn. Installing never changes policy: every agent's actions go
  through the person's own rules and approvals. The first install trusts the
  publisher key for that package id; another key answers
  `409 publisher_changed`.
- A newer version from the same key answers `202 update_offered` and changes
  no agent. `POST /v1/bot-packages/{id}/update` accepts it: existing agents
  take the new spec and keep their workspace, memory, triggers and model, new
  templates become agents, and agents whose template is gone are archived and
  stopped. `GET /v1/bot-packages` lists installed packages with
  `update_available`.
- `DELETE /v1/bot-packages/{id}` archives and stops the package's agents and
  archives its entry conversation.
- Mutating routes take `Idempotency-Key`; a replayed key answers the first
  response. `/v1/bot-packages/review` changes nothing and takes none.

## v1.12 amendment (December 27, 2026)

C1 moves to `1.12.0` additively with MCP server management. It also contracts
`GET /v1/mcp/servers`, which shipped before without a C1 entry. No existing
route changes shape, except that `POST /v1/mcp/servers/{name}/cancel` now
closes that server only instead of every server.

- A server has a lifecycle `state`: `configured`, `needs_consent`,
  `needs_sign_in`, `verifying`, `ready`, `degraded`, `failed` or `disabled`.
  Saving a config never makes a server `ready`; only
  `POST /v1/mcp/servers/{name}/verify`, which starts it fresh and runs
  `initialize` and `tools/list`, does. A config file that does not load is
  listed as `failed` with `config_error`, and the others still list.
- `POST /v1/mcp/servers/inspect {config}` answers the preview a person
  consents to and starts nothing. `POST /v1/mcp/servers {config,
  consent_digest, replace?}` saves it only when the digest matches the
  current preview (`409 consent_mismatch` carries the fresh preview in
  `details.preview`), the preview has no refusals (`422 refused`) and the name
  is free (`409 mcp_server_exists`).
- A tool whose name, description or input schema changed since review, or
  that is new, is parked: not offered and refused on call until
  `POST /v1/mcp/servers/{name}/tools/{tool}/review {decision}` accepts it,
  keeps it parked or switches it off. A server with parked tools is
  `degraded`.
- `POST /v1/mcp/servers/{name}/oauth/start` begins an OAuth 2.1 sign-in
  (PKCE S256, `resource`, `iss` check) and answers the browser address and a
  flow; `GET /v1/mcp/oauth/{flow}` reads it and
  `POST /v1/mcp/oauth/{flow}/cancel` stops it.
  `POST /v1/mcp/servers/{name}/disconnect` revokes where offered and removes
  the tokens.
- `POST /v1/mcp/import {document, dry_run?}` imports `mcpServers` or VS Code
  `servers` all or nothing; imported servers start `needs_consent` with an
  empty allowlist, and `GET /v1/mcp/servers/{name}/preview`,
  `POST /v1/mcp/servers/{name}/consent` and
  `PUT /v1/mcp/servers/{name}/grants` finish the review.
- `POST /v1/mcp/servers/{name}/enable|disable` and
  `DELETE /v1/mcp/servers/{name}?forget_credentials=` complete the set.

## v1.13 amendment (December 27, 2026)

C1 moves to `1.13.0` additively with managed skill installs. Existing skill
routes keep their shape; the new routes match before the per-skill ones, so
`catalog`, `install`, `managed` and `recovery` are not read as skill ids.

- `POST /v1/skills/catalog {repo, reference?}` lists the folders holding a
  `SKILL.md` in an `https` git repository at one commit, each marked
  `unverified`. Nothing is installed or run.
- `POST /v1/skills/install/stage {repo, reference?, folder}` fetches that
  folder without a checkout, checks it without running anything and stages
  it. `422 refused` lists every reason. The `201` review shows the commit,
  digest, scripts with interpreter and class (every script is at least
  `execute`), declared tools (offered only if the assistant already has them),
  `requested_permissions` (granting nothing), `missing_connectors` (never
  installed), `shadowed_by`, `flags` for text that tries to change the rules,
  and for an update a file and line `diff`.
- `POST /v1/skills/install/{stage}/commit {digest}` installs exactly the
  reviewed files (`409 digest_mismatch` otherwise); a new install starts
  switched off. A folder Hutch did not install answers `409 not_managed` and
  is never written or deleted. `DELETE /v1/skills/install/{stage}` drops it.
- `POST /v1/skills/{skill_id}/update`, `POST /v1/skills/{skill_id}/rollback`
  and `DELETE /v1/skills/{skill_id}` act only on skills Hutch installed
  (`GET /v1/skills/managed`). An interrupted change answers
  `409 recovery_needed` until `GET /v1/skills/recovery` and
  `POST /v1/skills/recovery/{op} {action: finish|undo}` settle it.

## v1.14 amendment (December 28, 2026)

C1 moves to `1.14.0` additively with plugins, signed sources and the source
list. ZeroClaw is the plugin host; Hutch does not load plugins itself.

- `GET /v1/plugins/host` says whether the engine Hutch runs has ZeroClaw's
  plugin host: `available`, `reason` (`built_without_plugins`,
  `engine_not_verified`, `engine_missing`, `probe_failed`), the engine's
  version and commit, and `required_feature` (`plugins-wasm-cranelift`). The
  binary is checked against its pin before it is run. The official v0.9.0
  release binary has the host; the S0.1 source build does not.
- `POST /v1/plugins/catalog {registry}` lists a ZeroClaw `registry.json` at an
  `https` URL the person names. Each package shows `trust` (`unverified`:
  the signature is checked by ZeroClaw at install), the policy classes it
  needs (`install` always), `unsupported_capabilities`, `installable`,
  `blocked_by` and the `digest` to approve it with. Entries that do not parse
  are left out and listed in `issues`.
- `POST /v1/plugins/install {registry, name, version, digest}` installs the
  entry through ZeroClaw if it still matches `digest` (`409 digest_mismatch`).
  ZeroClaw refuses an unsigned, untrusted or altered package
  (`422 plugin_refused` with its reason). `GET /v1/plugins`,
  `POST /v1/plugins/{name}/verify` and `DELETE /v1/plugins/{name}` list,
  load-check and remove. Installed plugins stay off for the agent
  (`enabled_for_agent: false`). All of these answer `409
  plugin_host_unavailable` without a host and `409 plugin_config_not_ready`
  until ZeroClaw's config holds Hutch's closed plugin settings.
  `POST /v1/plugins/{name}/update` answers `501 plugin_update_not_built`.
- `GET`, `POST {publisher_key, label}` and `DELETE /v1/plugins/trust/{key}`
  keep the Ed25519 public keys written into ZeroClaw's
  `trusted_publisher_keys` under `signature_mode = "strict"`.
- `GET`, `POST {principal, public_key}` and
  `DELETE /v1/skills/trust/{principal}` keep the `ssh-ed25519` public keys
  whose signed commits make a skill source `trust: signed` with `signed_by`
  in the catalog and the review.
- `GET /v1/extensions/sources` lists known sources; only the signed Hutch
  catalog is `default_on`.

## v1.15 amendment (December 28, 2026)

C1 moves to `1.15.0` additively with routines. A routine is a person-owned
definition under `<app-data>/routines/<id>.json` (schema `1.0.0`) that
Hutch's one scheduler fires, with the same records, pause gate and routine
conversation as an assistant's own schedule. No agent-bridge tool reaches
these routes, and ZeroClaw's own scheduler tools are not offered to agents.

- `GET /v1/routines` lists routine files, then each assistant's cron schedule
  as a read-only routine (`id` `assistant:<agent>`, `source`
  `assistant_schedule`, `editable: false`). That schedule still fires from
  the assistant and is changed there; `PUT`, `PATCH` and `DELETE` on it answer
  `409 not_editable`.
- `POST /v1/routines`, `PUT /v1/routines/{id}`, `PATCH /v1/routines/{id}
  {enabled}` and `DELETE /v1/routines/{id}` take an `Idempotency-Key`. A new
  routine is off unless the body says `enabled: true`. Validation failures
  answer `422` with `details.field`: `invalid_field`, `invalid_cron`,
  `unknown_tz`, `unknown_agent`, `agent_archived`, `field_not_supported`,
  `steps_not_supported` (one `agent_turn` step for now).
- Schedules are `manual`, `cron` (expression and time zone), `every`
  (`seconds` from `starts_at`) or `at` (once). `stagger_seconds` spreads a
  routine by a fixed offset from its id. A routine is armed from the time its
  schedule was saved. Missed occurrences fire once, the latest, when they are
  within `missed.late_limit_seconds` (policy `run_latest`) or within two
  minutes (policy `skip`); otherwise the firing is recorded as skipped with
  `outside_late_limit`.
- `overlap: queue_one` (the default) lets one firing wait in the agent's
  routine conversation, as assistant schedules do; `skip` skips the firing
  while that conversation has a turn open.
- Retries: a firing whose run never started (a 5xx refusal, or a queue that
  expired) or whose run failed with no call the gate allowed, no approval
  granted and no tool beyond a local read goes back after
  `retry.backoff_seconds`, up to `retry.max_attempts`. Anything else ends
  `completion_status: unknown` and is never retried on its own; an attempt
  cut off by a daemon stop reads `interrupted`.
- `POST /v1/routines/{id}/run` fires the routine now under the same rules; a
  run by hand does not move the schedule.
- `GET /v1/routines/{id}/runs` projects firings from the scheduler records:
  `run_status`, `completion_status`, `skip_reason`, `retry_at` and each
  attempt. `POST /v1/routines/preview` validates a body and lists its next
  five fire times.
- New scheduler record reasons (C3 `unmapped`, source `hutch:scheduler`):
  `routine armed`, `routine attempt`, `routine fired`, `routine queued`,
  `routine skipped`, `routine failed`, `routine interrupted`,
  `routine retry scheduled`, `routine finished`, `routine changed`, and
  `routine run` on the run itself.

## v1.16 amendment (December 28, 2026)

C1 moves to `1.16.0` additively with webhook tokens of their own.

- `POST /hooks/{path}` is the one route reached without the daemon's bearer
  token. The caller sends the trigger's own token in `X-Hutch-Hook-Token`;
  it fires only the triggers that token was issued for. Checks, in order: a
  token anywhere in the query (`400 token_in_query`); 30 calls a minute per
  path (`429 rate_limited`, `details.retry_after_seconds`); a body of at most
  64 KB (`413 payload_too_large`); the token (`401 hook_token_required` or
  `invalid_hook_token`, the same answer for a path no trigger uses); a
  `private: true` body (`400`). An `Idempotency-Key` seen on an accepted
  delivery to the same path in the last 24 hours answers
  `200 {duplicate: true}` and starts nothing. A delivery that fires answers
  `202`.
- The event reaches the agent inside an `<untrusted-event>` wrapper that
  tells it not to follow instructions in it; the run's stated intent for the
  gate stays the agent's job description.
- `POST /v1/hooks/token {bot_id, path}` issues or replaces a trigger's token
  and returns it once; Hutch keeps only its SHA-256 digest
  (`<app-data>/hooks/tokens.json`, mode 0600). `DELETE
  /v1/hooks/token?bot_id=&path=` revokes it. `GET /v1/hooks` lists webhook
  triggers with `token_set` and their last delivery; `GET
  /v1/hooks/deliveries` lists deliveries. Neither ever shows a token.
- `POST /v1/triggers/webhook/{path}` with the bearer token still works for
  one release and answers `deprecated: true`; each use is recorded as a
  delivery with `route: bearer`.
- New scheduler record reason (C3 `unmapped`, source `hutch:scheduler`):
  `webhook delivery`.

## v1.17 amendment (December 28, 2026)

C1 moves to `1.17.0` additively with the computer use routes the person's
screens read. All are behind the daemon's bearer token; the agent bridge
offers none of them.

- `GET /v1/computer/diagnostics` lists what browser use needs here, one row
  each (`this_computer`, `desktop`, `browser_helper`, `chrome`) with
  `state` `ok`, `needs`, `checking` or `unavailable` and a `detail` in words.
  `POST /v1/computer/diagnostics/refresh` checks Chrome's hash again.
- `GET /v1/computer/sessions` lists the browsers open now;
  `POST /v1/computer/sessions/{agent_id}/stop` closes one.
- `GET /v1/agents/{agent_id}/computer` reads an assistant's computer access:
  `browser`, `desktop` (always false in this version), `level` 0, its
  profile folder, and the sites in its capability grant, or
  `policy_unavailable` with the reason when the policy cannot be read (then
  every site is refused). `PUT` with
  `{browser: bool}` grants or removes the six `hutch.computer_*` tools;
  `{desktop: true}` answers `422 desktop_not_available`.
  `POST .../computer/profile/clear` deletes the profile (`409 browser_open`
  while it is open).
- `GET /v1/runs/{run_id}/screen` lists a run's browser steps with what
  each was judged to be and what came of it, refusals before the gate, and
  the browser starting and closing. A private run answers no rows.

## Carried-in spike lessons

| Lesson | Where C1 answers it |
|---|---|
| Hutch mints its own run id; ACP has no run object | Run lifecycle, `run_id` minted and bound to session + turn |
| Prompt response is terminal; cancel ack is not | State table and cancel endpoint return `cancelling` |
| Backend lifecycles differ (`session/stop` vs `session/close`) | Abstract `create`/`cancel`; `backend` is diagnostic only |
| Approval is a blocking request, not an event | Separate approval queue and decision endpoints |
| ACP `rawInput` is thin; summary truncates at ~80 chars | Approval `command`, `summary`, `summary_truncated` |
| Approval ids never equal tool-call ids | `source` carries both ids; `correlation: sequence` |
| Streaming is bursty with arbitrary boundaries | SSE with per-run `seq`, `after` cursor, terminal content |
| Cost is Hutch-computed, with generation id and endpoint | Budget entries carry both plus token counts and pricing state |

## v1.19 amendment (December 29, 2026)

C1 moves to `1.19.0` additively for computer use approvals with a page picture
(on top of the 1.18.0 coding workspace routes).

- `Approval` gains optional nullable `kind` (`"computer"`) and optional
  nullable `computer`: `sentence`, `class`, `actor`, the person's `intent`, a
  typed `target` `{role, name, url}`, optional element `box` and optional
  `screenshot` metadata (`artifact_id`, `sha256`, `bytes`, `width`, `height`,
  `mime: "image/png"`, `expires_at`, `redacted: true`). Ordinary approvals keep
  `kind: null` and `computer: null`.
- `GET /v1/approvals/{approval_id}/screenshot` returns the redacted PNG bytes
  for a computer approval from this computer's `computer/screenshots/` store.
  The picture is kept seven days, never synced or exported, never taken in a
  private run, and answers `404 screenshot_not_found` when absent or expired.
- `approval` options and `ApprovalDecisionRequest` accept `allow_run` for a
  computer approval: the person allows click and type steps on that one site
  for that run only. It creates no standing rule, ends with the run, and is
  never offered for send, pay, sign or delete.
- `GET /v1/computer/grants` lists active run-scoped site grants and
  `POST /v1/computer/grants/{run_id}/end` ends one. None of the new routes is
  offered to an assistant.

## v1.20 amendment (December 29, 2026)

C1 moves to `1.20.0` additively with routine workflows. Routine files move
to schema `1.1.0` and `1.0.0` files are still read with the new defaults.

- A routine may carry `triggers` (`webhook` with a path, or `watcher` with a
  configured `source_id`), up to eight; `steps` of 1 to 16 items in order:
  `agent_turn`, `wait {seconds}`, `notify {text?}` and a typed deterministic
  `condition {check: "page_changed", url}` (never a script);
  `delivery {conversation, feed, phone: "off", webhook: "off"}` (phone and
  outbound webhooks are refused with `422 delivery_not_supported`); and
  `failure_alert {after_failures, cooldown_seconds}`. Validation codes added:
  `notify_needs_answer`, `condition_needs_page`, `invalid_condition`,
  `delivery_not_supported`, `trigger_not_supported`.
- A firing runs its steps in order on the same scheduler tick and records:
  `routine step` progress (`running`, `waiting`, `waiting_for_you`, `done`,
  `failed`, `skipped`), `routine trigger`, `routine delivery`, and
  `routine failure alert`. A step that may have acted is never retried;
  `completion_status` adds `skipped` for a false condition.
- `GET /v1/routines/{id}/runs` adds `trigger_kind`, `run_id`, `attempt`,
  `max_attempts`, `waiting_for_you`, `approval_id`, `steps` and `deliveries`.
- `GET /v1/routines/deliveries` lists notification and failure-alert
  deliveries (`target` `conversation` or `feed`, `kind` `notify` or `alert`);
  the Feed reads the scrubbed `feed` texts.
- `POST /v1/hooks/token` accepts `target_kind` (`bot` or `routine`) and
  `target_id` (or legacy `bot_id`), issues tokens for routine webhook
  triggers, and `DELETE /v1/hooks/token` revokes them by the same target
  query. `GET /v1/hooks` adds `target_kind`, `target_id` and `routine_id`
  alongside the existing `bot_id` rows. The token file moves to schema
  `1.1.0`; `1.0.0` entries read as `bot` targets. `/hooks/<path>` fires
  matching routine triggers under the same token, rate, size, idempotency
  and untrusted-event rules as assistant triggers.

## v1.21 amendment (December 29, 2026)

C1 moves to `1.21.0` additively with per-assistant allowed sites. The global
policy's domain allowlist still decides what any browser may reach; an
assistant's own list only narrows it, never widens it. A site must match both
lists, and a site on neither list stays refused.

- `GET /v1/agents/{agent_id}/computer` now returns `allowed_sites` as the
  sites in the assistant's capability grant, each `{value,
  include_subdomains, added_at, allowed_by_policy, auto_allow, private,
  policy_include_subdomains}`. `allowed_by_policy` is false when the global
  policy does not cover the site; the site is stored but stays refused.
  `allowed_sites` is empty until the person adds a site.
- `POST /v1/agents/{agent_id}/computer/sites` with
  `{value, include_subdomains?}` and an `Idempotency-Key` adds or updates one
  site in the assistant's grant (`422 invalid_domain` for anything but a
  normalized host name or IP literal, `422 too_many_sites` above 200). A
  replayed key changes nothing and returns the current access view.
- `POST /v1/agents/{agent_id}/computer/sites/remove` with `{value}` and an
  `Idempotency-Key` removes one site from the grant; a site not listed leaves
  the view unchanged.
- The agent's capability grant (`<app-data>/bots/<id>.json`, schema `1.3.0`)
  carries `allowed_domains`; the agent bridge offers no route to edit it, so
  only the person can change the list.

## v1.22 amendment (December 29, 2026)

C1 moves to `1.22.0` additively with browser take-over and the live panel.
Every route is behind the daemon's bearer token; the agent bridge offers
none of them.

- `GET /v1/computer/sessions` items gain `state`: `agent_controlled`,
  `paused` or `take_over`.
- `POST /v1/computer/sessions/{agent_id}/takeover` moves the browser to the
  person; the agent's waiting calls pause in the daemon without a browser
  step (not stalled). `.../handback` refreshes the address, clears refs and
  marks the next snapshot untrusted. `.../pause` and `.../resume` pause or
  resume the agent. Repeating the current state returns the same view;
  invalid controller moves answer 409; a missing browser answers 404
  `no_browser`.
- `POST .../input` forwards one validated `input_mouse`, `input_keyboard` or
  `input_insert_text` event only while `state` is `take_over` (409
  `not_taken_over` otherwise, 400 `invalid_input` for stream control messages
  or out-of-range values).
- `GET .../live` is an SSE stream while a panel is open: initial `state`,
  then state changes, loopback `frame`, `status`, `url` and `tabs` messages.
  Frames are never stored and the browser helper's screencast stops when the
  last viewer leaves unless the person has control.
- Controller changes are appended to the leased run as unmapped records
  (`source: hutch:computer`, `reason: computer.session.state`); the panel
  opens from the run's event stream without polling.

## v1.23 amendment (December 29, 2026)

C1 moves to `1.23.0` additively for the model, media and search provider
ecosystem. The provider catalog read model adds `GET /v1/providers` (optional
`category`, `capability` and `group` filters plus counts), `GET
/v1/providers/{id}` and `GET /v1/providers/{id}/models`; entries include
protocol, auth routes, runtimes, model identities, `metadata_freshness`
(`live|stale|pinned|unverified` — only `live` is verified live metadata),
integration status, billing and route-level capabilities, so restricted,
unverified, prohibited and third-party routes stay explicit. Account profiles
add `GET /v1/providers/{id}/accounts`, `POST
/v1/providers/{id}/accounts/select` and `DELETE
/v1/providers/{id}/accounts/{account_id}`; only references and non-secret
metadata are returned, never key values. Runtime selection adds `GET
/v1/runtimes` and `POST /v1/runtimes/selection`, independent of model and
authentication. `POST /v1/setup/provider/key` and `POST
/v1/setup/subscriptions/{id}/key` accept optional `account_id` and `label` for
account-scoped credentials.

Media, speech and music providers add `GET /v1/media/providers` (category,
capability and search filters), detail/key/check/endpoint/account routes,
independent role selection (`POST /v1/media/selection`) and asynchronous
generation jobs (`POST /v1/media/generation`, job list/detail/cancel with
`Idempotency-Key`, durable states and validated artifact output). Search
providers add configuration and key routes (`GET /v1/websearch`, `GET
/v1/websearch/providers`, `PUT|POST /v1/websearch/config`, `POST|DELETE
/v1/websearch/providers/{id}/key`; `credential_ref` must be the dedicated search
slot). `POST /v1/media/generate` is accepted as an alias of `POST
/v1/media/generation`. All additions use the existing bearer auth, Problem
shapes, credential-store references (secrets never returned) and policy/spend
enforcement; existing clients that ignore these routes and fields remain
correct. Unknown capabilities are never advertised as supported.

## Change rules

C1 is `/v1` from day one; the contract document is version `1.23.0`. The v1.1
amendment added the `interrupted` state, the joined run-detail route and the
daemon control routes. The v1.2 amendment is additive: optional `policy_reason`
and `decision_id` on `Approval`, and the ratified `/v1/standing-rules` routes
and schemas (list, create, edit, revoke, refusals and response shape), plus
reconciliation of prose with the schema and the C3 event enum. The v1.3
amendment contracts the bot, skills, coding, scheduler, brief, channel,
private, spend, housekeeping, push, pairing, setup and provider-list routes
and the v1.3 fields (`Approval.decided_by`, `Approval.intent_flag`,
`RunDetail.context_accounting`, `RunCreate.provider`) and C3 event enum.
After Phase 1 starts, a change needs a note in the PR, a version bump where the
version is visible to clients, and the board told so every client and relay lane knows.
The v1.4 amendment added the run-start cap snapshot reference, client origin
shape, cache-write budget/measurement fields, coding check/self-review fields
and nullable blocked-only context accounting. The v1.5 amendment added the Feed instructions routes. The v1.6 amendment added
assistant pause (`paused`, `paused_since` and the PATCH field). The v1.7 amendment
adds optional `persistent` and `verification` on `RunCreate`, `persistent` on
`BotChoiceModel`, optional `execution_mode`, `verification` and `persistent_state`
on `Run`, the `VerificationPlan` network-free check contract, and the
`persistent.step`/`verification.check` transcript event types. The v1.8 amendment
adds the read-only session transcript export routes (`POST /v1/exports/transcript`,
`GET /v1/runs/{run_id}/export`), the `TranscriptExportRequest`,
`TranscriptExportSession` and `TranscriptExportResponse` schemas, the
`hutch.transcript.export` 1.0.0 document, and the `private_run_not_exportable`,
`export_too_large` and `scrub_unavailable` problems. The v1.9 amendment adds the
agent routes and direct, routine and channel conversations; the v1.10 amendment
adds group conversations, their participant routes, the hand-off route and
agent delegation. The v1.11 amendment adds bot packages; the v1.12 amendment
adds MCP server management; the v1.13 amendment adds managed skill installs; the v1.14 amendment adds the plugin adapter. The v1.23 amendment adds the model/media/search provider catalog, account, runtime, generation-job and search-config routes along with integration-matrix fields. Additive fields may land in `/v1`
only when an old client can ignore them and remain correct; anything else takes
`/v2` and a migration note. The approval
field set is not additive-by-accident: dropping `command`, `summary_truncated`
or `cost_so_far` is a breaking change.
