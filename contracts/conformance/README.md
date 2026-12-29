# C3 and C1 conformance records

`v1.1-records.jsonl` is one C3 record per line. It is slice evidence, not a
fixture the daemon loads. The records are built from the shipped shapes to prove
the amended contract can express them without unmapped stand-ins:

| Records | Shipped source | Proves |
|---|---|---|
| `run-agent-crash` | S1.4/S2.3/S2.5 interrupted run | `run.interrupted` plus the `run.ended` pair, `stop_reason: error`, `source.ref: supervisor:interrupted` |
| `run-s0.3-send` | S1.5 S0.3 scenario (parked, denied) | `policy.decision` → `approval.requested` with reason/decision id/park time → `approval.decided` → `receipt.stored` |
| `run-s0.3-delete` | S1.5 S0.3 scenario (parked, approved once, executed) | policy decision, approval join, merged tool args and the embedded execution receipt |
| `run-s0.3-private-host` | S1.5 denial | deny decision (`denied_outside_workspace`) plus a standalone denial receipt |
| `run-approval-timeout` | S1.5 queue, S1.6 timeout | `approval.expired` |
| `run-approval-withdrawn` | S1.5 queue | `approval.withdrawn` |
| session handshake | S1.4 replay | session-scoped unmapped record, no `run_id`/`run_seq` |
| `run-s0.4-t2` | S0.4 replay | a `1.0.0` `approval.requested` without the v1.1 optional fields remains valid |

The S1.5 scenario store itself holds decisions but no tool, execution, receipt or
terminal records because that harness drives ACP outside the daemon's ingest
(S2.5 friction 1). These records use the shapes the shipped engine and store
produce; they are not claims that the S1.5 harness wrote them.

`v1.2-records.jsonl` adds the v1.2 C3 shapes (still alongside the unchanged
v1.1 file):

| Records | Shipped source | Proves |
|---|---|---|
| `evt-rule-1`…`evt-rule-5` | S1.6 rules lifecycle and refusal log | `standing_rule` created, edited, used (run-scoped), revoked and refused; carries use-count `uses_delta`, scope/expiry, actor and `decision_id` |
| `evt-route-1` | S1.7 routing decision record, S1.8 assembly summary | `routing.decision` carries provider, model, rule/reason, difficulty/tier, ZDR/fallback metadata, routing object, needs and `assembly` |
| `evt-route-2` | S1.7 fallback selection | `routing.fallback` carries trigger, index, first choice, from/to model |
| `evt-route-3` | S1.7 fallback served | `routing.fallback_served` carries `served_model`, `serving_endpoint`, generation id |
| `evt-cache-1` | S1.8 cache measurement (measured) | `cache.measurement` carries mechanism, prefix layers/bytes/SHA-256, measured cache reads and rate |
| `evt-cache-2` | S1.8 cache measurement (unavailable) | nullable `cache_read_tokens`/`cache_read_field`/`unpriced_cache_tokens` stay unknown, never fabricated zero |
| legacy unmapped `run-router-legacy` | S1.7 pre-amendment history | a `1.1.0` `hutch:router` unmapped record still validates |

`v1.2-approval.json` is a C1 `Approval` conformance set: one approval carrying
`policy_reason` and `decision_id`, and one legacy-shaped approval omitting both
optional fields with the `null` default, proving the additive C1 field rule.

`v1.3-records.jsonl` adds the v1.3 C3 shapes (still alongside the unchanged v1.1
and v1.2 files). It covers `memory.write` (proposed), `handoff`, `skill.gate`,
`mcp.refusal`, `channel.message`, `schedule`, `trigger`, a produced `digest`
with the public-run spend total, `brief`, `watcher`, a coding `diff.artifact`,
a private cost-only `budget.tick` carrying `bot_id`, a redacted private
`approval.requested`, a `policy.decision` whose C2 decision carries the
`intent` fields, `approval.decided` with `intent_override`, both
`context.condense` forms and a paired `pairing` event, plus a `routing.decision`
carrying the optional `bot_id` and `key_ref` attribution fields.

`v1.3-c1.json` is a set of C1 response records validated against their named
C1 component schemas: `BotView`, `Approval` carrying `decided_by` and
`intent_flag`, `HousekeepingRoutes`, `SpendRollup`, `Digest`, `Brief`,
`PrivateModelPreview`, `SetupState`, `ConnectOutcome`, `SubscriptionEntry`,
`SubscriptionKeyConnect`, `PushDevice`, `PairingSession`, `DiffArtifact`,
`WebhookResult`, `SkillSummary` and `ChannelMessage`.

`v1.4-records.jsonl` adds the v1.4 C3 shapes while keeping every prior version's
file unchanged: a `run.started` carrying the `run_cap_usd` snapshot and phone
client origin, a `budget.tick` cost record with `cache_write_input_tokens` and
`cache_write_rate_per_token`, a `cache.measurement` with the optional nullable
cache-write fields, three `diff.artifact` `coding_checks` variants (configured,
plain no-commands and config error), and a v1.4 unmapped record proving the
version range widened. `v1.4-c1.json` validates `Run` referencing `RunOrigin`
with the client kind/platform, `RunCreate.origin`, `RunDetail` referencing
unmapped records (including the `ChannelMessage` raw shape) with a blocked-only
`ContextAccounting` whose numeric fields are null and the `run_cap_usd` snapshot,
`BudgetEntry.cache_write_input_tokens`, `DiffArtifact` checks/self-review fields
and `Transcript` referencing `ChannelMessage`. `v1.4-c4.json` validates both a
v1.0.0 provider record (unchanged) and a v1.1.0 record carrying
`cache_write_per_token` and the optional per-model context limit fields.

`v1.8-c1.json` adds the session transcript export shapes: a
`TranscriptExportRequest` (Markdown format, two ordered run ids and a bounded
session object), a `TranscriptExportSession` and a `TranscriptExportResponse`
carrying the `hutch.transcript.export` 1.0.0 document metadata, slugged
filename and record count.

`v1.6-records.jsonl` adds the C3 1.6 agent and conversation records: an
`agent.cloned`, then one direct conversation from `conversation.created`
through a user message, a queued and started turn, the agent's reply, the
ended turn, a `session.reopened` with its replay count, a rename and an
archive. `conv_seq` rises by one across every record of the conversation.

`v1.7-records.jsonl` adds the C3 1.7 group records: a group of three agents,
a person's message the lead answers in round 1, the lead's reply mentioning
the editor, the editor's round-2 turn with `round` and `root_message_id`
naming the person's message, a lead change and the old lead leaving, then a
run's `delegation.started` and its `delegation.ended`.

`v1.8-records.jsonl` adds the C3 1.8 bot package records: an installed
package's group entry conversation with Hutch's opening note, its two
`agent.created` records with a `package` origin, `bot.installed`, a newer
version `offered`, the changed agent's `agent.updated`, the update `applied`,
then `bot.removed`.

`v1.3-c4.json` validates a C4 1.3.0 provider record carrying `protocol`,
`region` and `runtimes`; `v1.14-c4.json` validates a C4 1.4.0 record with
`organization`, `project`, `api_version` and model `canonical_id`/`aliases`/
`route_capabilities`; `v1.19-c1.json` validates the `ProviderCatalog` entry
and the `MediaProviderEntry`/`GenerationJob` media provider shapes.

The checker validates the v1.1 through v1.8 JSONL records against C3 (and
nested C2 `PolicyDecision` payloads), validates the v1.2 through v1.4 and v1.8
C1 records against the C1 component schemas, validates the v1.4 C4 records, and
meta-validates C1-C4.

Run the checker from a temporary venv:

```sh
python3 -m venv /tmp/hutch-contract-v1.4
/tmp/hutch-contract-v1.4/bin/pip install jsonschema PyYAML openapi-spec-validator
/tmp/hutch-contract-v1.4/bin/python scripts/check_contracts.py
```

The checker is slice evidence. It is not wired into `scripts/check.sh`; the
v1.3 amendment PR restates why (the repo gate declares no Python packages).
