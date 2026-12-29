# C3: Transcript event contract (v1.7)

Status: v1.7, additive amendment of the Phase 1 v1 pack. Machine shape: [c3-transcript-events.json](./c3-transcript-events.json).
Owner: Lane A. Consumers: transcript store (S1.4), policy engine, approvals
service, clients, spend rollups.

## What this contract is

C3 is the shape of every record the transcript store can hold. The store is
append-only: records are written once, never updated or deleted. Every event type
has required fields; a record that cannot be mapped is written as an explicit
`unmapped` record, never dropped.

The event types are fixed: `run.started`, `tool.proposed`, `approval.requested`,
`approval.decided`, `tool.executed`, `receipt.stored`, `budget.tick`,
`run.ended`, the v1.1 additions `run.interrupted`, `policy.decision`,
`approval.expired` and `approval.withdrawn`, the v1.2 additions
`standing_rule`, `routing.decision`, `routing.fallback`,
`routing.fallback_served` and `cache.measurement`, and the v1.3 additions
`memory.write`, `handoff`, `skill.gate`, `mcp.refusal`, `channel.message`,
`schedule`, `trigger`, `digest`, `brief`, `watcher`, `diff.artifact`,
`context.condense` and `pairing`, the v1.5 additions `persistent.step` and
`verification.check`, and the v1.6 agent and conversation records listed under
v1.6 additions. Adding an event type, or a required field to
one, is a contract change. Migrations are additive: a new field is optional
with a documented default, and a reader must ignore fields it does not know.
`1.0.0` through `1.7.0` records remain valid; new writers write
`schema_version: 1.9.0`.

## Why JSON Schema

C3 is a data shape, not a transport. JSON Schema 2020-12 gives the Rust store and
the TypeScript clients one validator, keeps the event-type set closed, and lets
the reconciliation test in S1.4 assert that every raw source entry becomes one
event or one explicit unmapped record.

## The envelope

Every run-scoped event carries:

- `event_id`: unique in the store.
- `schema_version`: `1.0.0` through `1.8.0` on earlier records and `1.9.0` on
  new records; a reader accepts all nine.
- `store_seq`: monotonic across the store; the audit order.
- `run_id` and `run_seq`: Hutch-minted run id and the run-local sequence.
- `session_id`: the backend session, when one exists.
- `type`: one of the thirty-four run-scoped event types.
- `occurred_at` and `recorded_at`: source time and store time.
- `source`: `kind` (`acp`, `zeroclaw_ledger`, `hutch`, `client`, `provider`),
  a source `ref`, and the source sequence or direction when known.
- `payload`: the type-specific shape below.

Store-scoped `standing_rule` events carry the same fields except `run_id`,
`run_seq` and `session_id`, which are present only when the rule change belongs
to a run; a `used` record always carries `run_id` and `run_seq`.

Hutch mints the run id. ACP has no run object, so the daemon binds the run to the
backend session id plus turn number (S0.2, S0.5). The store never invents a
backend run id, and no event names a backend lifecycle verb. `run.started`
carries the backend name for diagnostics; lifecycle differences (`session/stop`
vs `session/close`) are mapped by the daemon, not encoded in C3.

## Event types and required fields

| Type | Required payload fields |
|---|---|
| `run.started` | prompt, bot_id, backend, provider, model, routing (fallback chain and index), request_id, turn; optional run_cap_usd (v1.4 cap snapshot) and origin (v1.4 client platform) |
| `tool.proposed` | tool_call_id, tool_name, raw_input (full arguments), status, approval_id, proposed_at; optional args_source, args_source_seq when the source split the proposal |
| `approval.requested` | approval_id, source_approval_id, correlated_tool_call_id, action, target, command, summary, summary_truncated, cost_so_far, options, expires_at; optional policy_reason, decision_id, requested_at, kind, computer |
| `approval.decided` | approval_id, decision, option_id, decided_by, decided_at, standing_rule_id |
| `tool.executed` | tool_call_id, tool_name, status, started_at, ended_at, result, embedded receipt |
| `receipt.stored` | receipt (standalone denial receipt) |
| `budget.tick` | cost record, run total, session total |
| `run.ended` | stop_reason, content, chunk_count, content_matches, ended_at, cost summary, terminal |
| `run.interrupted` | detail, ended_at |
| `policy.decision` | decision (the C2 `PolicyDecision`, embedded verbatim), approval_id |
| `approval.expired` | approval_id, state (`expired`), reason |
| `approval.withdrawn` | approval_id, state (`withdrawn`), reason |
| `standing_rule` | event (`created`, `edited`, `used`, `revoked`, `refused`), rule_id, uses_delta; created/edited carry action_class, scope, expires_at, max_uses and send_exception, used carries decision_id, edited carries patch, revoked carries actor, refused carries reason_code and message |
| `routing.decision` | decision (`routed`), rule_id, reason, difficulty, tier, sticky, provider, provider_kind, model, variant, zdr, zdr_scope, zdr_excludes, zdr_note, fallback_chain, fallback_triggers, fallback_skipped, routing_object, needs, price_source, metadata_source, model_fetched_at, pinned_note, assembly (stable layers, volatile context count), reasoning_effort |
| `routing.fallback` | reason, trigger, fallback_index, first_choice, from_model, to_model |
| `routing.fallback_served` | fallback_index, first_choice, model, served_model, serving_endpoint, generation_id |
| `cache.measurement` | provider, model, generation_id, serving_endpoint, mechanism, prefix_layers, prefix_bytes, prefix_sha256, cache_read_state, cache_read_tokens, cache_read_field, cache_rate_per_token, unpriced_cache_tokens; optional v1.4 cache_write_state, cache_write_tokens, cache_write_field, cache_write_rate_per_token, cache_write_rate_source, unpriced_cache_write_tokens, cache_write_cost_usd, cost_id |
| `memory.write` | event (`proposed`, `executed`), tool_call_id, bot_id, file, diff, approval_id |
| `handoff` | from_chat, to_bot, task, items (id, label, content) |
| `skill.gate` | event: `gate_passed` with skill_id, name, digest, instructions_sha256, web_search, accepted_at, files; or `refused` with skill_id, script, reason |
| `mcp.refusal` | event (`tool_refused`), server, tool, allowlist, stage (`tools/list`, `tools/call`), reason |
| `channel.message` | channel, conversation_key, job_chat_id, title, message, message_id, sender, action (`start`, `steer`), target (`chat_id`, `message_id`, `subject`, `references`) |
| `schedule` | armed or a status record: bot_id, schedule_key, fingerprint, expression, timezone and the scheduled/fired fields |
| `trigger` | armed or a status record: bot_id, trigger_key, trigger_fingerprint, trigger_kind, firing_id and the trigger/event fields |
| `digest` | armed, or produced digest_id, scheduled_for, scheduled_for_local, timezone, generated_at, skipped_occurrences, window_start, window_end, runs, spend, parked, failed_or_interrupted, records |
| `brief` | armed, or produced brief_id, kind, scheduled_for, scheduled_for_local, timezone, prepared_at, window_start, window_end, skipped_occurrences, no_changes, summary, priorities, overnight_changes, waiting_approvals, standing_rules, approval_ids, records |
| `watcher` | source_id, status (`armed`, `checked`, `diff`, `error`, `wake_failed`) with watcher_kind, source_fingerprint, observed_at, snapshot, diff_id, changes, wake_required |
| `diff.artifact` | coding run binding, coding_diff artifact, resolution, discarded or v1.4 coding_checks payload keyed by `binding_kind` or `artifact_kind` (including checks, fix_attempts and self_review) |
| `context.condense` | fired: event (`context.condense`), threshold, before/after tokens and bytes, original_tokens, layer_one_tokens, chunks, request_cap_tokens, span, model_used; blocked: event (`context.condense.blocked`), step, blocked, kind, resumable, why, plain_language, housekeeping_route, first_check, diagnostic |
| `pairing` | event (`session_created`, `paired`, `device_removed`) with session_id/expires_at or device_id/platform/device_name/paired_at; never token, key or pairing code |
| `persistent.step` | turn, state_chaining (`previous_response_id` or `continuation_loop`), response_id, store, completed, content, usage, verified, recorded_at |
| `verification.check` | attempt, step, passed, basis (`deterministic`, `model_checked` or `unavailable`), checks, summary, recorded_at |

`run.ended` is the terminal event. A cancel acknowledgement is not completion:
the run ends only when the original prompt response is stored (S0.2). The
`stop_reason` distinguishes `end_turn`, `cancelled`, `error`, `timeout`,
`budget_exhausted` and `policy_denied`.

Streaming chunks are source deltas, not events. Boundaries are arbitrary,
including mid-word (S0.2), so chunks are reassembled into `run.ended.content`.
`chunk_count` and `content_matches` record the reassembly; a mismatch is a
visible check result, not a silent repair.

## Approvals join by sequence, never by id

An approval request's id and the later tool call's id are different namespaces.
In the source the approval is `approval-<uuid>` and the call is
`call_resp_<uuid>`; they never match (S0.4). C3 therefore stores both:

- `approval.requested.source_approval_id`: the backend's approval id.
- `approval.requested.correlated_tool_call_id`: the tool call id when known,
  otherwise `null`.
- The join rule is `run_id` + sequence + tool name. No reader may join by
  assuming the two ids are equal.

An approval is a blocking request in the source, not a notification (S0.3), so
`approval.requested` and `approval.decided` are written from the request channel
trace, ordered into the same run sequence as the event stream. A client that
only reads the live event stream still gets the approval through C1's approval
queue. `policy.decision`, `approval.expired` and `approval.withdrawn` join the
same way: by `run_id`, sequence and the C2 decision id or approval id as a
reference, never by assuming any two ids are equal.

## Interruptions

`run.interrupted` is the record that a run ended because the daemon process
stopped, crashed or failed a health check, before the prompt response. Its
payload carries the supervisor's `detail` and the `ended_at` time. The
`run.ended` terminal record still follows with `stop_reason: error` and
`source.ref: supervisor:interrupted`; C1 derives the `interrupted` run state
from that pair (S1.4). Before v1.1 the detail lived only in an unmapped record;
those records remain valid, and a rewritten store maps them to this event.

## Policy decisions

`policy.decision` makes a C2 decision a first-class record. The payload embeds
the C2 `PolicyDecision` verbatim, including its closed reason code, decision id,
request id, matched rule and receipt marker, plus the `approval_id` when the
decision parked. A denial produces no approval; a park produces the matching
`approval.requested` in the same run sequence (S1.5). Before v1.1 these were
`hutch:policy` unmapped records; those remain valid.

## Approval expiry and withdrawal

`approval.expired` is written when the bounded approval timeout elapses with no
decision, and `approval.withdrawn` when the daemon stops or the request is
withdrawn. Both carry the approval id, the terminal approval state and the
engine's reason. They fail closed: a later decision attempt is refused. S1.6
owns the bounded timeout that produces them.

## Approval expiry source

`expires_at` is always present. A live approval takes it from C2's
`ApprovalRequirement.expires_at`, which is the park time plus the configured
`park_ttl_seconds` (30 to 3600 seconds; S1.5's default is 300). A replayed or
imported record whose source carried no expiry uses the replay context's
`approval_timeout_seconds` added to `occurred_at`; the S0.4 fixture's value is
3600 seconds. C1's rule stands: that 3600 s source bound is a replay
reconstruction, not the product approval timeout.

## Standing-rule records

`standing_rule` makes the S1.6 rule lifecycle a first-class record instead of
state living only in the append-only `standing_rules.jsonl` file. It mirrors the
five rule-log events: `created`, `edited`, `used`, `revoked` and `refused`. The
payload carries the rule id, `action_class`, scope, `expires_at`, `max_uses`,
the `send_exception` where one exists, the actor (`created_by`, `edited_by` or
`revoked_by`), and the use-count effect (`uses_delta`: `1` on a use, `0` on
every other event; replay sums deltas into `uses_used`). An `edited` record also
carries the resulting scope/expiry/max uses and the patch that produced them; a
`used` record carries the run-scoped `decision_id`; a `refused` record has a
`null` `rule_id`, the attempted spec fields and its `reason_code` and
`message`. A rule-allowed action still records its `policy.decision`
(`allowed_by_standing_rule`, matched rule id); the `used` record is the
lifecycle count beside it, not a replacement.

Creation and use may be tied to a run (`run_id` and `run_seq` present; `used`
always is); edits, revocations and refusals happen outside a run and are
store-scoped. Before v1.2, rule state lives in S1.6's rules file; existing rules
file state is not rewritten by this amendment. The daemon follow-up named in the
amendment PR owns writing these records from landing and any later backfill.

## Routing and fallback records

S1.7 records routing decisions and fallback servings as explicit `hutch:router`
unmapped records because v1.1 had no types for them. `routing.decision` now
carries the chosen route: provider, model, rule id and reason, difficulty, tier,
sticky pin, variant, ZDR scope/excludes/note, fallback chain/triggers/skipped,
the effective routing object, capability needs, pricing and metadata source,
pinned note, the prompt-assembly summary (stable layers in order and volatile
context count) and reasoning effort. `routing.fallback` carries the fallback
trigger (`outage`, `rate_limit`, `context_error`, or `other`), index, first
choice, the failing model and the next model. `routing.fallback_served` carries
the serving model (`served_model`) and `serving_endpoint` plus the attempted
model, fallback index, first choice and generation id. `budget.tick.cost.model`
continues to name the actual serving model while `run.started.model` stays the
first choice. The `hutch:router` unmapped records written before this amendment
remain valid history; new writes are governed by these event types.

## Cache measurement records

S1.8 records prompt-cache measurement as a `hutch:router` unmapped record
(`prompt cache measurement`) because v1.1 had no event type for it.
`cache.measurement` carries the same fields: provider and serving model,
generation id and serving endpoint, mechanism (`explicit`, `implicit`,
`pass_through`, `none`), the stable prefix layer names, byte size and SHA-256,
and the measurement itself. `cache_read_state` is `measured` or `unavailable`;
`cache_read_tokens`, `cache_read_field`, `cache_rate_per_token` and
`unpriced_cache_tokens` are nullable, so a missing provider field or missing
cache rate stays unknown, never a fabricated zero. `budget.tick.cost` keeps its
integer `cached_input_tokens` (measured zero is `0`; when the provider omitted
the field S1.8 stores `0` and the measurement record names `unavailable`) while
cache pricing stays in the cost record. Pre-v1.2 unmapped cache measurement
records remain valid history; the S1.8 follow-up named in the amendment PR
writes the first-class event.

v1.4 adds the Anthropic cache-write measurement fields to `cache.measurement` (`cost_id`,
`cache_write_state`, `cache_write_tokens`, `cache_write_field`,
`cache_write_rate_per_token`, `cache_write_rate_source`,
`unpriced_cache_write_tokens` and `cache_write_cost_usd`). They are optional and
nullable so pre-v1.4 records remain valid; a missing write rate stays unknown, never
priced at the prompt rate or zero. The same fields sit beside the cache-write token
count and unit price on `CostRecord` (`cache_write_input_tokens` and
`cache_write_rate_per_token`), contracting what the daemon already records in the
explicit `hutch:router` cache-write unmapped record until the writer follow-up maps it.

## v1.3 records from shipped extensions

The v1.3 amendment contracts the shapes already shipped as extension records.
`ScopedEnvelope` is the additive envelope for the v1.3 event types: run-scoped
records carry `run_id` and `run_seq`; session-scoped records (scheduler,
digest, brief, watcher, skill gate and store pairing/session records) carry
`session_id` without inventing a run id; `run_id` and `run_seq` still appear
together. Existing event types keep their stricter envelope unchanged.

- **Memory and hand-off.** `memory.write` carries the proposed/executed
  memory.write fields (`tool_call_id`, `bot_id`, `file`, `diff`,
  `approval_id`). `handoff` carries `from_chat`, `to_bot`, `task` and the
  declared `items` (id, label, content). Shipped writes still ride the tool
  events and a `hutch:handoff` unmapped record; the writer follow-up maps them.
- **Skills and MCP refusals.** `skill.gate` carries the shipped first-use gate
  pass or refusal; `mcp.refusal` carries the per-server allowlist refusal
  (`server`, `tool`, `allowlist`, `stage`, `reason`).
- **Channel messages.** `channel.message` carries the job-chat message raw
  shape, including `action` and `target`. Session-scoped channel refusals stay
  valid as explicit unmapped records.
- **Scheduler, digest and brief.** `schedule` carries armed or status fields
  (`fingerprint`, cron expression, timezone, scheduled times, firing id,
  skipped_occurrences, status and outcome fields). `trigger` carries armed or
  status fields plus the trigger/event object. `digest` carries armed or the
  produced digest, including the public-run-window `spend` section: the digest
  excludes private ticks, while C1's GET /v1/spend includes them and caps share
  that route's aggregation. `brief` carries armed or the produced brief.
- **Watchers.** `watcher` carries the watched-source raw fields: source id,
  watcher kind, fingerprint, observed time, snapshot/digest, diff id, changed
  count, wake bar, wake_required and changes. Watchers never call a model.
- **Coding diff artifacts.** `diff.artifact` carries the shipped `hutch:coding`
  records: the run binding, the `coding_diff` artifact with structured files,
  hunks, policy outcomes, patch and blocked commands, the resolution record and
  the discarded record. v1.4 adds the shipped `coding_checks` record as a
  `diff.artifact` payload variant: `configured`, `passed`, `statement`,
  `max_fix_attempts`, bounded `fix_attempts`, command `checks` and `self_review`
  facts (with the plain no-commands and config-error variants).
- **Context condensing.** `context.condense` carries the fired condense record
  and the plain-language blocked record, including the threshold, before/after
  sizes, span hash and model used. Provider billing wording stays out of the
  contract surface.
- **Pairing.** `pairing` carries session creation, successful device pairing
  and device removal, matching the QR pairing routes. It never carries a token,
  private key or pairing code. The daemon currently writes only a daemon audit
  line; the event writer is a named follow-up.
- **Channel and bot follow-ups.** The shipped channel, watcher, scheduler,
  pairing and coding writers still write unmapped records; the event types and
  conformance records define the target shape, and the writer changes are
  assigned outside this contracts-only slice.

## Private runs, intent and cost additions

`budget.tick` accepts `bot_id` (and optional `key_ref`): a private run writes
one cost-only tick per provider call with `bot_id` and no `run.started`, and its
ticks land in the `other` action class. No prompt, content, tool or routing
text is in the payload. Private approvals are memory-only; the optional
`private: true` approval payload carries redacted empty content fields, and
`approval.decided` accepts `intent_override: true` when a flagged approval is
approved. `approval.requested` also accepts optional `intent_flag`.

`CostRecord` accepts optional nullable `bot_id` and `key_ref` (never the
secret) and `routing.decision` accepts the same optional attribution fields.
PR #28's shipped records omit both today, attribution riding
`run.started.bot_id`; the contract fields are additive and the writer follow-up
is named in the PR. The token-shaped cost record stays the only cost shape:
non-token costs (for example web search) write zero token counts, null unit
prices, null computed_usd and `reconciliation: "unavailable"`.

## One receipt shape, two source forms

Receipts are asymmetric in the source: a denial is a standalone
`tool_call_update` ("Denied by user"), while a successful execution embeds its
result in the tool-call update. C3 defines one `receipt` object and says how each
source form lands:

| Source form | Store form |
|---|---|
| denial (`tool_call_update` saying denied) | `receipt.stored` with `receipt.kind: denial`, `source_form: standalone` |
| execution (`tool_call_update` completed) | `tool.executed` with `receipt.kind: execution`, `source_form: embedded` |

The receipt carries the tool call id, the approval id when known, the outcome,
the command or target, the output, an `output_truncated` flag, and when it was
recorded. A successful call does not get a second `receipt.stored` event: that
would either duplicate the execution or force a synthetic raw entry and break
one-raw-entry-to-one-record reconciliation (S0.4). C1's joined `ToolCallJoin`
receipt is deliberately an association summary; it names the receipt id and its
`run_seq`, and the full unified receipt is read from
`tool.executed.payload.receipt` or `receipt.stored.payload.receipt` at that
sequence. No reader infers command, target, output or recorded time from the
summary.

## Tool argument provenance

A source may split a proposal across entries: ACP's `tool_call` is name-only and
the real `rawInput` arrives on the first `tool_call_update` (S0.5). The parser
merges them into one `tool.proposed` and records `args_source` and
`args_source_seq`; both fields are absent on a single-entry proposal. The
`raw_input` is the full merged argument object, never a truncated summary.

## Unmapped records

A raw source entry that does not fit an event type is stored with the full
`raw` entry and `mapped: false`, plus `schema_version`, `store_seq`,
`record_kind: unmapped`, `source`, `reason` and `recorded_at`.

An unmapped record is run-scoped or session-scoped:

- a run-scoped record carries `run_id` and `run_seq`;
- a session-scoped record carries `session_id` and may omit both. Protocol
  handshakes and teardown entries are the typical case. The S1.4 replay buckets
  such records under the synthetic run id `session:<session_id>`; that form
  remains valid, and a later writer may use the session form directly.

It is never dropped and never silently folded into a neighbour. S0.4 reconciled
35 raw entries as 16 events plus 19 explicit unmapped records; the same
accounting is the store's acceptance test in S1.4. Reasoning deltas and teardown
entries are typical unmapped records; content deltas are unmapped as standalone
events but are not lost, because they reassemble into `run.ended.content`.

## Cost is a Hutch-computed record

A `budget.tick` is not a copy of a provider ledger. ZeroClaw's own ledger priced
a real run at `$0.00` with every token unpriced (S0.4), so the record carries:

- `generation_id`: the provider's generation id when available, else `null`.
- `serving_endpoint`: the endpoint that served the call when known, else `null`.
- `model` and `provider`.
- `input_tokens`, `output_tokens`, `cached_input_tokens`, `total_tokens`.
- `priced_tokens` and `unpriced_tokens` separately.
- `pricing_available` and the unit prices used.
- `computed_usd`: Hutch's figure, `null` when unknown, never `0` as a stand-in.
- `provider_cost_usd`: the provider's settled figure when available, `null`
  otherwise.
- `reconciliation`: `pending`, `matched`, `mismatch` or `unavailable`.

A model with no price is unknown-cost under policy, never zero-cost (S0.8
obligation 1). A mismatch is stored and shown as a mismatch; it is never
absorbed into the computed figure.

## Append-only and migrations

The store never updates or deletes an event. A correction is a new record that
references the old one; it does not rewrite it. A migration may add an optional
field, add a new event type in a new contract version, or backfill records with
a documented default. A migration may not change the meaning of an existing
field, remove a required field, or reorder existing `store_seq` values.

## v1.4 additions

C3 moves to `1.4.0` additively: `run.started` gains optional `run_cap_usd` and client
`origin`, `CostRecord` gains optional `cache_write_input_tokens` and
`cache_write_rate_per_token`, `cache.measurement` gains the optional nullable
cache-write fields above, and `diff.artifact` gains the `coding_checks` payload
variant covering the shipped lint/test gate, bounded fix attempts and self-review
records. `schema_version` accepts `1.0.0` through `1.4.0`; `1.0.0`, `1.1.0`,
`1.2.0` and `1.3.0` records remain valid. Runner consumption of the cap snapshot,
client origin projection and writer mapping remain follow-ups.

## v1.5 additions

C3 moves to `1.5.0` additively: `run.started` gains optional `execution_mode`
and `persistent` (chain, state_chaining, store, verification_plan summary),
`run.ended` gains optional `verification` and `persistent_steps`, and the new
`persistent.step` and `verification.check` event types record each persistent
turn and verification attempt. `schema_version` accepts `1.0.0` through
`1.5.0`; earlier records remain valid.

## v1.6 additions

C3 moves to `1.6.0` additively with sixteen store-scoped event types for agents
and conversations. They never carry `run_id` or `run_seq`; `session_id` is
optional.

| Type | Payload (required) | Written when |
|---|---|---|
| `agent.created` | `agent_id`, `origin` | An agent is created through `/v1/agents` |
| `agent.updated` | `agent_id`, `changed` (field names) | An agent's spec is edited |
| `agent.archived` | `agent_id`, `archived` (false restores) | An agent is archived or restored |
| `agent.cloned` | `agent_id`, `source_id` | An agent is cloned |
| `conversation.created` | `kind` (`dm`, `group`, `routine`, `channel`, `job`), `title`, `lead_agent_id`, `mention_rule` (`lead`, `mentions_only`), `parent_id`, optional `origin` | A conversation starts |
| `conversation.updated` | at least one of `title`, `lead_agent_id`, `mention_rule` | Renamed or re-led |
| `conversation.archived` | `archived` (false restores) | Archived or restored |
| `participant.joined`, `participant.left` | `participant {kind, id}`, `role` | An agent or channel peer joins or leaves |
| `message.posted` | `message_id`, `author {kind, id}` (`user`, `agent`, `peer`, or `hutch` for a routine or trigger), `content` (text blocks), `mentions`, `in_reply_to`, `run_id` | A message is stored |
| `turn.queued` | `turn_id`, `agent_id`, `message_id`, `deadline` | A message is waiting for an agent |
| `turn.started` | `turn_id`, `agent_id`, `run_id` | The turn's run started |
| `turn.ended` | `turn_id`, `agent_id`, `run_id`, `stop_reason` (`end_turn`, `cancelled`, `error`, `refused`, `dropped`, `expired`) | The turn finished or was dropped |
| `session.opened`, `session.reopened` | `agent_id`, `acp_session_id`, `method` (`new`, `load`), `replayed` | A ZeroClaw session was opened or reopened |
| `session.lost` | `agent_id`, `acp_session_id`, `reason` | A session could not be reopened |

Every conversation record carries `conversation_id` and `conv_seq`, which the
store assigns under its append lock: it starts at 1 with `conversation.created`
and rises by one for every record of that conversation, so a client can resume
a conversation stream from the last `conv_seq` it saw. Updates that ZeroClaw
replays on `session/load` are counted in `replayed` and never stored again.
An imported message carries `imported: true` and the time of the run it came
from. Counts and costs stay derived from run records; a conversation's spend is the
sum of the runs its turns name.

## v1.7 additions

C3 moves to `1.7.0` additively for group conversations, hand-off and
delegation. `turn.queued` gains two optional fields:

| Field | Meaning |
|---|---|
| `round` | 1 for a turn a person's message asked for; each agent-to-agent hand-off in a group adds one. Hutch queues no turn past round 3. |
| `root_message_id` | The person's message that started this chain of turns |

In a group, `message.posted.mentions` lists the agents a message mentions as
`@id` or `@name`. A person's message goes to the mentioned agents, otherwise to
the lead when `mention_rule` is `lead`, and to nobody when it is
`mentions_only`. A group turn's `run.started` carries the source ref
`conversation:<conversation_id>:<root_message_id>`, and policy reads that
message, never an agent's, as the turn's stated intent. When a round-3 reply
mentions another agent, Hutch posts a `hutch` message saying the hand-offs
stopped instead of queuing a turn.

A hand-off opens a `job` conversation whose `parent_id` is the source and
whose `origin` is `{handoff_from: <source id>}`. Its first message is the
person's task; its turn's run carries the same `conversation:` source ref, so
policy reads the task as intent, and keeps the `hutch:handoff` unmapped record
with the declared items. The source gets a `hutch` message naming the job.

Two run-scoped event types record delegation inside a turn:

| Type | Payload (required) | Written when |
|---|---|---|
| `delegation.started` | `approval_id`, `parent_agent_id`, `delegate_agent_ids` (1 to 3), `mode` (`bounded`), `depth`, `decision_id` | Policy allows a `delegate` call |
| `delegation.ended` | `approval_id`, `tool_call_id` (null when closed at run end), `outcome` (`completed`, `failed`, `cancelled`) | The delegate call finishes, or the run ends with it open |

ZeroClaw's approval id is not its tool call id, so `delegation.ended` joins
the oldest open delegation of the run to the finished `delegate` tool call by
sequence. A tool result ZeroClaw marks as interrupted ends as `cancelled`.

## v1.8 additions

C3 moves to `1.8.0` additively for bot packages. Three store-scoped event
types, written by `bot_packages`, record what is installed; they never carry
`run_id` or `run_seq`.

| Type | Payload (required) | Written when |
|---|---|---|
| `bot.installed` | `package_id`, `version`, `agent_ids`, `publisher_key`, `digest`, `conversation_id` | A reviewed, signed package was installed and its agents and entry conversation created |
| `bot.updated` | `package_id`, `version`, `agent_ids`, `from_version`, `digest`, `state` (`offered`, `applied`) | A newer version from the same publisher key arrived (`offered`), or the person accepted it (`applied`) |
| `bot.removed` | `package_id`, `version`, `agent_ids` | The person removed the package; its agents were archived and its entry conversation archived |

`digest` is the SHA-256 of the package's signed bytes, the value the person
saw in review. Each agent a package creates also gets its own `agent.created`
record with `origin.kind` `package`, and an applied update writes
`agent.updated` for each agent whose spec changed. Package files themselves
are not stored in the transcript.

## v1.9 amendment (December 28, 2026)

C3 moves to `1.9.0` additively for computer use approvals. `approval.requested`
gains optional `kind: "computer"` and an optional `computer` payload
(`sentence`, `class`, `actor`, the person's `intent`, typed `target`
`{role, name, url}`, optional `box` and optional `screenshot` artifact metadata:
`artifact_id`, `sha256`, `bytes`, `width`, `height`, `mime: "image/png"`,
`expires_at`, `redacted: true`). No image bytes enter the transcript: the
artifact stays on this computer in `<app-data>/computer/screenshots/`, never
synced or exported, and is kept seven days; private runs never take a picture.
`approval.requested.options` and `approval.decided.decision` also accept
`allow_run`, a session-scoped site grant that ends with the run and is offered
only on computer approvals; the record schema accepts `1.0.0` through `1.8.0`
and writes `1.9.0`.

## Change rules

C3 is versioned `1.9.0`. The v1.8 amendment adds the `bot.installed`,
`bot.updated` and `bot.removed` event types. The v1.7 amendment adds the optional `round` and
`root_message_id` on `turn.queued` and the `delegation.started` and
`delegation.ended` event types. The v1.1 amendment is additive: four new event types,
three optional approval fields, two optional tool-argument fields and the
session-scoped unmapped form. The v1.2 amendment adds `standing_rule`,
`routing.decision`, `routing.fallback`, `routing.fallback_served` and
`cache.measurement`, extends the accepted `schema_version` enum to `1.2.0` for
new writes, and leaves `1.0.0` and `1.1.0` records valid. The v1.3 amendment
adds the thirteen shipped extension event types, the additive `ScopedEnvelope`,
optional attribution fields on cost/routing, `bot_id` on budget ticks, optional
private/intent markers on approval payloads, and extends `schema_version` with
`1.3.0` while keeping `1.0.0`, `1.1.0` and `1.2.0` records valid; v1.4 adds the
optional fields above and `1.4.0` while keeping every prior version valid. A further
change needs a PR note, a version bump and the board told. The event-type set,
the receipt shape, the sequence join and the cost record's required fields are
the parts a reader may rely on; changing any of them is a major change with a
migration note.
