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

The checker validates both `v1.1-records.jsonl` and `v1.2-records.jsonl`
against C3 (and nested C2 `PolicyDecision` payloads), and validates the C1
Approval records against the C1 component schema.

Run the checker from a temporary venv:

```sh
python3 -m venv /tmp/hutch-contract-v1.2
/tmp/hutch-contract-v1.2/bin/pip install jsonschema PyYAML openapi-spec-validator
/tmp/hutch-contract-v1.2/bin/python scripts/check_contracts.py
```

The checker is slice evidence. It is not wired into `scripts/check.sh`; see the
amendment PR for why.
