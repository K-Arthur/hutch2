# Store read performance results (PERF-STORE)

Generated 2026-12-18T14:15:57-0700 against `docs/performance/2026-12-18-baseline.json (PERF-BASELINE)`. Protocol: fresh deterministic fixtures at 1,000 / 2,000 / 4,000 records, fresh loopback connection per request, 2 warmups + 9 samples, p95 nearest rank, load gate (<=2.0 per CPU, <=0.75 CPU busy) passed (`--skip-desktop`; daemon scope).

## Endpoint latency comparison

| Endpoint | Records | Baseline median / p95 ms | Fresh median / p95 ms | Baseline slope | Fresh slope |
|---|---:|---:|---:|---:|---:|
| `GET /v1/runs?limit=50` | 1000 | 25.227 / 28.168 | 24.761 / 28.612 | 1.348 | -0.014 |
| `GET /v1/runs?limit=50` | 2000 | 46.196 / 67.954 | 24.557 / 25.06 | 1.348 | -0.014 |
| `GET /v1/runs?limit=50` | 4000 | 163.46 / 182.606 | 24.284 / 25.724 | 1.348 | -0.014 |
| `GET /v1/runs/{id}` | 1000 | 26.291 / 33.69 | 25.019 / 25.717 | 0.492 | -0.001 |
| `GET /v1/runs/{id}` | 2000 | 27.421 / 41.138 | 25.105 / 25.61 | 0.492 | -0.001 |
| `GET /v1/runs/{id}` | 4000 | 52.019 / 63.504 | 25.001 / 25.723 | 0.492 | -0.001 |
| `GET /v1/runs/{id}/detail` | 1000 | 25.419 / 31.767 | 24.73 / 26.237 | 0.47 | -0.001 |
| `GET /v1/runs/{id}/detail` | 2000 | 30.56 / 39.441 | 24.895 / 25.719 | 0.47 | -0.001 |
| `GET /v1/runs/{id}/detail` | 4000 | 48.748 / 58.61 | 24.712 / 25.677 | 0.47 | -0.001 |
| `GET /v1/runs/{id}/transcript` | 1000 | 24.062 / 30.974 | 24.843 / 25.802 | 0.543 | -0.001 |
| `GET /v1/runs/{id}/transcript` | 2000 | 27.803 / 55.912 | 24.795 / 25.524 | 0.543 | -0.001 |
| `GET /v1/runs/{id}/transcript` | 4000 | 51.051 / 63.388 | 24.825 / 25.464 | 0.543 | -0.001 |
| `GET /v1/approvals` | 1000 | 49.459 / 51.716 | 25.033 / 25.248 | 0.345 | -0.012 |
| `GET /v1/approvals` | 2000 | 56.419 / 58.128 | 24.887 / 25.356 | 0.345 | -0.012 |
| `GET /v1/approvals` | 4000 | 79.838 / 107.947 | 24.618 / 25.088 | 0.345 | -0.012 |
| `GET /v1/approvals/{id}` | 1000 | 30.226 / 38.456 | 25.152 / 25.423 | 0.685 | -0.001 |
| `GET /v1/approvals/{id}` | 2000 | 49.706 / 66.816 | 25.123 / 25.513 | 0.685 | -0.001 |
| `GET /v1/approvals/{id}` | 4000 | 78.164 / 105.274 | 25.132 / 25.589 | 0.685 | -0.001 |
| `GET /v1/spend` | 1000 | 25.561 / 39.387 | 24.577 / 25.585 | 0.483 | -0.04 |
| `GET /v1/spend` | 2000 | 26.381 / 46.264 | 24.48 / 25.593 | 0.483 | -0.04 |
| `GET /v1/spend` | 4000 | 49.938 / 70.571 | 23.246 / 25.48 | 0.483 | -0.04 |
| `GET /v1/runs/{id}/events (first event)` | 1000 | 44.212 / 52.268 | 25.267 / 26.45 | 0.63 | -0.002 |
| `GET /v1/runs/{id}/events (first event)` | 2000 | 60.74 / 74.426 | 25.231 / 26.206 | 0.63 | -0.002 |
| `GET /v1/runs/{id}/events (first event)` | 4000 | 105.871 / 131.729 | 25.183 / 26.178 | 0.63 | -0.002 |

All endpoints stay flat across total record count (fresh log-log slopes between -0.04 and -0.001; sublinear shape), with medians 23.246 to 25.267 ms. The 25 ms floor is the loopback accept poll, not store work.

## Appends under concurrent heavy reads

Fixture stores copied to btrfs; each measurement starts one new run, times 80 quiet `append_unmapped` appends, then times 120 more while four reader threads loop over `runs_page`, `run`, `spend`, and `records`. Append median stays flat across record count and matches the quiet median.

| Records | Quiet median / p95 ms | With-readers median / p95 ms | Reader loops |
|---:|---:|---:|---:|
| 1000 | 9.821 / 11.271 | 9.517 / 12.302 | 2330 |
| 2000 | 9.24 / 9.792 | 9.261 / 9.931 | 1620 |
| 4000 | 9.373 / 9.788 | 8.971 / 11.302 | 1491 |

## Daemon startup and parked-approval soak

| Records | Startup median ms | Startup p95 ms |
|---:|---:|---:|
| 1000 | 24.287 | 25.992 |
| 2000 | 40.375 | 50.941 |
| 4000 | 68.998 | 70.398 |

Parked-approval soak: 10.061 s window, daemon CPU 0.06 s (0.6%), pending poll median/p95 3.566 / 24.324 ms.

Raw measurements are in [`PERF-STORE-RESULTS.json`](PERF-STORE-RESULTS.json).
