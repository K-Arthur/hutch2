# C3 — Transcript event contract (v1)

Status: v1, frozen for Phase 1. Machine shape: [c3-transcript-events.json](./c3-transcript-events.json).
Owner: Lane A. Consumers: transcript store (S1.4), policy engine, approvals
service, clients, spend rollups.

## What this contract is

C3 is the shape of every record the transcript store can hold. The store is
append-only: records are written once, never updated or deleted. Every event type
has required fields; a record that cannot be mapped is written as an explicit
`unmapped` record, never dropped.

The event types are fixed: `run.started`, `tool.proposed`, `approval.requested`,
`approval.decided`, `tool.executed`, `receipt.stored`, `budget.tick`,
`run.ended`. Adding an event type, or a required field to one, is a contract
change. Migrations are additive: a new field is optional with a documented
default, and a reader must ignore fields it does not know.

## Why JSON Schema

C3 is a data shape, not a transport. JSON Schema 2020-12 gives the Rust store and
the TypeScript clients one validator, keeps the event-type set closed, and lets
the reconciliation test in S1.4 assert that every raw source entry becomes one
event or one explicit unmapped record.

## The envelope

Every event carries:

- `event_id`: unique in the store.
- `schema_version`: `1.0.0` for this contract.
- `store_seq`: monotonic across the store; the audit order.
- `run_id` and `run_seq`: Hutch-minted run id and the run-local sequence.
- `session_id`: the backend session, when one exists.
- `type`: one of the eight event types.
- `occurred_at` and `recorded_at`: source time and store time.
- `source`: `kind` (`acp`, `zeroclaw_ledger`, `hutch`, `client`, `provider`),
  a source `ref`, and the source sequence or direction when known.
- `payload`: the type-specific shape below.

Hutch mints the run id. ACP has no run object, so the daemon binds the run to the
backend session id plus turn number (S0.2, S0.5). The store never invents a
backend run id, and no event names a backend lifecycle verb. `run.started`
carries the backend name for diagnostics; lifecycle differences (`session/stop`
vs `session/close`) are mapped by the daemon, not encoded in C3.

## Event types and required fields

| Type | Required payload fields |
|---|---|
| `run.started` | prompt, bot_id, backend, provider, model, routing (fallback chain and index), request_id, turn |
| `tool.proposed` | tool_call_id, tool_name, raw_input (full arguments), status, proposed_at |
| `approval.requested` | approval_id, source_approval_id, correlated_tool_call_id, action, target, command, summary, summary_truncated, cost_so_far, options, expires_at |
| `approval.decided` | approval_id, decision, option_id, decided_by, decided_at, standing_rule_id |
| `tool.executed` | tool_call_id, tool_name, status, started_at, ended_at, result, embedded receipt |
| `receipt.stored` | receipt (standalone denial receipt) |
| `budget.tick` | cost record, run total, session total |
| `run.ended` | stop_reason, content, chunk_count, content_matches, ended_at, cost summary, terminal |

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
queue.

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
one-raw-entry-to-one-record reconciliation (S0.4).

## Unmapped records

A raw source entry that does not fit an event type is stored as:

- `store_seq`, `source`, `reason`, and the full `raw` entry.
- `mapped: false`.

It is never dropped and never silently folded into a neighbour. S0.4 reconciled
35 raw entries as 16 events plus 19 explicit unmapped records; the same
accounting is the store's acceptance test in S1.4. Protocol handshakes, reasoning
deltas and teardown entries are typical unmapped records; content deltas are
unmapped as standalone events but are not lost, because they reassemble into
`run.ended.content`.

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

## Change rules

C3 is versioned `1.0.0`. After Phase 1 starts, a change needs a PR note, a
version bump and the board told. The event-type set, the receipt shape, the
sequence join and the cost record's required fields are the parts a reader may
rely on; changing any of them is a major change with a migration note.
