# Approval state performance results (PERF-APPROVALS)

Generated 2026-12-18T12:22:38-0700 against `docs/performance/2026-12-18-baseline.json (PERF-BASELINE)`. Protocol: fresh deterministic fixtures at 1,000 / 2,000 / 4,000 records, fresh loopback connection per request, 2 warmups + 9 samples, p95 nearest rank, load gate (<=2.0 per CPU, <=0.75 CPU busy) passed (`--skip-desktop`; daemon scope).

## Parked-approval soak

| Run | Window | Daemon CPU | CPU % | Pending list median / p95 ms | Long-poll elapsed ms |
|---|---:|---:|---:|---:|---:|
| Baseline | 10.7 s | 10.81 s | 101.0% | 434.248 / 1065.925 | 10110.953 |
| Fresh | 60.259 s | 0.35 s | 0.6% | 3.562 / 7.209 | 60002.479 |

The fresh 60-second parked wait held a real parked approval and the approvals long-poll; daemon CPU was 0.35 s (0.6%), versus 10.81 s over 10.7 s (101.0%) at baseline.

## Approvals endpoint latency

| Endpoint | Records | Baseline median / p95 ms | Fresh median / p95 ms | Baseline slope | Fresh slope |
|---|---:|---:|---:|---:|---:|
| `GET /v1/approvals` | 1000 | 49.459 / 51.716 | 24.864 / 26.008 | 0.345 (sublinear) | -0.005 (sublinear) |
| `GET /v1/approvals` | 2000 | 56.419 / 58.128 | 24.785 / 25.23 | 0.345 (sublinear) | -0.005 (sublinear) |
| `GET /v1/approvals` | 4000 | 79.838 / 107.947 | 24.703 / 26.174 | 0.345 (sublinear) | -0.005 (sublinear) |
| `GET /v1/approvals/{id}` | 1000 | 30.226 / 38.456 | 25.131 / 25.419 | 0.685 (linear) | -0.002 (sublinear) |
| `GET /v1/approvals/{id}` | 2000 | 49.706 / 66.816 | 25.214 / 25.458 | 0.685 (linear) | -0.002 (sublinear) |
| `GET /v1/approvals/{id}` | 4000 | 78.164 / 105.274 | 25.057 / 25.349 | 0.685 (linear) | -0.002 (sublinear) |

Both endpoints are flat across record count (fresh log-log slopes -0.005 and -0.002; medians ~24.7 to 25.2 ms). The fixture holds 21 approvals at 4,000 records (20 decided, 1 pending), so unfiltered list latency tracks approval count, not history.

## Decision latency

Fresh fixture and daemon per sample; `POST /v1/approvals/{id}/decision` (`approve_once`) on the pending fixture approval; fresh loopback connection.

| Records | Median ms | p95 ms | Samples |
|---:|---:|---:|---|
| 1000 | 25.603 | 25.799 | [25.389, 25.603, 25.642, 25.459, 25.619, 25.452, 25.59, 25.751, 25.799] |
| 2000 | 25.514 | 26.05 | [26.05, 25.438, 25.443, 25.438, 25.359, 25.863, 25.514, 25.541, 25.695] |
| 4000 | 25.413 | 25.681 | [0.965, 25.413, 25.43, 25.401, 25.681, 25.455, 25.676, 25.351, 25.37] |

Decision latency is flat across record count (log-log slope -0.005).

Raw measurements are in [`PERF-APPROVALS-RESULTS.json`](PERF-APPROVALS-RESULTS.json).
