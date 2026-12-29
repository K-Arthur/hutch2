# Parked-approval soak, 2026-12-28

Re-run of the parked-approval soak from the
[2026-12-18 baseline](2026-12-18-baseline.md) for computer use milestone M0.
Same harness (`scripts/perf/baseline_soak.py`): one real parked approval from
the scripted ACP source, a 10-second approvals long-poll, and
`GET /v1/approvals?state=pending` once a second. Debug build of
`hutch-daemon` on branch `agent/cu-m0-gate`, 4 CPUs, Linux container.

| Records | Duration | Daemon CPU | Pending list median | Pending list p95 | Long-poll |
| --- | --- | --- | --- | --- | --- |
| 20 | 10.0 s | 0.02 s (0.2%) | 1.06 ms | 1.18 ms | 10.0 s, returned at its deadline |
| 4,000 | 10.0 s | 0.03 s (0.3%) | 1.10 ms | 1.27 ms | 10.0 s, returned at its deadline |

The 2026-12-18 run measured 101% of a core and a 434 ms pending-list median
at 4,000 records. The target for M0 was under 1% of a core.
