# C1 — Client API contract (v1)

Status: v1, frozen for Phase 1. Machine shape: [c1-client-api.yaml](./c1-client-api.yaml).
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

## Approvals

An approval must let a client show the action, the target, the full command or
URL where one exists, the cost so far, and whether the source summary was
truncated. ACP's approval `rawInput` carries only a tool name, and its summary
truncates values at about 80 characters (S0.3). The client therefore never
reconstructs an approval from ACP fields; it reads C1's approval object.

Required approval fields:

- `action`: the class and tool name, e.g. `send` / `http_request`.
- `target`: what the action reaches (path, URL, app, recipient, command).
- `command`: the full command or URL when the source provides one, otherwise
  `null`. This is the field the UI shows in mono, not the truncated summary.
- `summary` and `summary_truncated`: the source text and an explicit flag when it
  was cut. Never silently pad or guess the missing tail.
- `cost_so_far`: the run's Hutch-computed spend at park time, with `known`
  false when the model has no usable price.
- `source`: backend, source approval id, and the correlated tool-call id when
  known. Approval ids never equal tool-call ids (S0.4), so `correlation` is
  `sequence` and both ids are stored.
- `expires_at`: approvals fail closed on a bounded timeout. The source's 3600 s
  session timeout is not a product approval timeout (S0.3).

A decision is `approve_once`, `approve_class` or `deny`. `approve_class` creates
a standing rule only through C2's rules: scope, expiry, use counter, and no
standing rule for the barred classes. The decision response returns the approval
with its new state; the run resumes only after the decision is recorded.

## Budgets and cost

`GET /v1/budgets` and the budget fields on a run expose costs Hutch computes
itself. ZeroClaw's own ledger priced a real run at `$0.00` with every token
unpriced (S0.4), so a provider's `cost_usd` is never treated as a price.

Each budget entry carries the generation id, serving endpoint, model, input,
output and cached-input token counts, the unit prices used, the computed USD
figure and the provider figure when one is available. `priced_tokens` and
`unpriced_tokens` are separate; `pricing_available: false` means the cost is
unknown, never zero. Reconciliation is a state (`pending`, `matched`, `mismatch`,
`unavailable`), not a silent correction. A client shows the difference when the
state is `mismatch`.

## Transcripts

`GET /v1/runs/{run_id}/transcript` returns the append-only C3 records for the run:
mapped events and explicit `unmapped` entries, in store sequence. The live event
stream is a convenience view of the same records minus approval events; the
transcript endpoint is the audit view. An event that cannot be mapped is never
dropped (S0.4), and a client must render the unmapped count rather than hide it.

## Settings

`GET/PATCH /v1/settings` covers budgets, the approval timeout, transcript
retention, private-run defaults and routing references. It does not carry
provider keys: those live in the OS keychain and are referenced by C4's key ids.
A settings patch is validated against C2 and C4 before it is accepted; a client
never writes a policy or provider shape directly.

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

## Change rules

C1 is `/v1` from day one. After Phase 1 starts, a change needs a note in the PR, a
version bump where the version is visible to clients, and the board told so every
client and relay lane knows. Additive fields may land in `/v1` only when an old
client can ignore them and remain correct; anything else takes `/v2` and a
migration note. The approval field set is not additive-by-accident: dropping
`command`, `summary_truncated` or `cost_so_far` is a breaking change.
