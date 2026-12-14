# C3 v1.1 conformance records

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

Run the checker from a temporary venv:

```sh
python3 -m venv /tmp/hutch-contract-v1.1
/tmp/hutch-contract-v1.1/bin/pip install jsonschema PyYAML openapi-spec-validator
/tmp/hutch-contract-v1.1/bin/python scripts/check_contracts.py
```

The checker is slice evidence. It is not wired into `scripts/check.sh`; see the
amendment PR for why.
