# Hutch desktop performance results, 2026-12-18

Generated 2026-12-18T15:02:46-0700. Protocol: PERF-BASELINE fixture stores, one unrecorded warmup launch per size, fresh desktop launch per warm sample, request proxy census by normalised path; idle window after the first frame settles.

## Per-screen request census and first frame

| Size | Route | Clock | Median ms | p95 ms | Requests median |
|---:|---|---|---:|---:|---:|
| 1000 | tasks | spawn_to_setup_ms | 230 | 289 | 8 |
| 1000 | tasks | spawn_to_first_frame_ms | 896 | 971 | 8 |
| 1000 | tasks | setup_to_first_frame_ms | 666 | 755 | 8 |
| 1000 | tasks | ipc_ms | 2 | 2 | 8 |
| 1000 | tasks | census warm-1 | 8 | 28.786 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 1000 | tasks | census warm-2 | 8 | 25.965 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 1000 | tasks | census warm-3 | 8 | 26.333 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 1000 | activity | spawn_to_setup_ms | 218 | 218 | 8 |
| 1000 | activity | spawn_to_first_frame_ms | 751 | 754 | 8 |
| 1000 | activity | setup_to_first_frame_ms | 536 | 541 | 8 |
| 1000 | activity | ipc_ms | 1 | 2 | 8 |
| 1000 | activity | census warm-1 | 8 | 29.702 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 1000 | activity | census warm-2 | 8 | 28.294 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 1000 | activity | census warm-3 | 8 | 25.478 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 1000 | chat | spawn_to_setup_ms | 240 | 241 | 9 |
| 1000 | chat | spawn_to_first_frame_ms | 832 | 860 | 9 |
| 1000 | chat | setup_to_first_frame_ms | 599 | 619 | 9 |
| 1000 | chat | ipc_ms | 6 | 9 | 9 |
| 1000 | chat | census warm-1 | 9 | 25.005 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/policy/caps": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 1000 | chat | census warm-2 | 9 | 26.055 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/policy/caps": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 1000 | chat | census warm-3 | 9 | 25.353 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/policy/caps": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 1000 | approvals | spawn_to_setup_ms | 241 | 247 | 9 |
| 1000 | approvals | spawn_to_first_frame_ms | 797 | 825 | 9 |
| 1000 | approvals | setup_to_first_frame_ms | 553 | 584 | 9 |
| 1000 | approvals | ipc_ms | 5 | 5 | 9 |
| 1000 | approvals | census warm-1 | 9 | 25.274 | `{"GET /v1/approvals": 1, "GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1, "GET /v1/standing-rules": 1}` |
| 1000 | approvals | census warm-2 | 9 | 25.219 | `{"GET /v1/approvals": 1, "GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1, "GET /v1/standing-rules": 1}` |
| 1000 | approvals | census warm-3 | 9 | 25.315 | `{"GET /v1/approvals": 1, "GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1, "GET /v1/standing-rules": 1}` |
| 2000 | tasks | spawn_to_setup_ms | 224 | 224 | 8 |
| 2000 | tasks | spawn_to_first_frame_ms | 789 | 795 | 8 |
| 2000 | tasks | setup_to_first_frame_ms | 571 | 571 | 8 |
| 2000 | tasks | ipc_ms | 1 | 1 | 8 |
| 2000 | tasks | census warm-1 | 8 | 28.78 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 2000 | tasks | census warm-2 | 8 | 25.749 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 2000 | tasks | census warm-3 | 8 | 25.768 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 2000 | activity | spawn_to_setup_ms | 239 | 255 | 8 |
| 2000 | activity | spawn_to_first_frame_ms | 807 | 827 | 8 |
| 2000 | activity | setup_to_first_frame_ms | 572 | 573 | 8 |
| 2000 | activity | ipc_ms | 1 | 2 | 8 |
| 2000 | activity | census warm-1 | 8 | 26.143 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 2000 | activity | census warm-2 | 8 | 26.497 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 2000 | activity | census warm-3 | 8 | 25.434 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 2000 | chat | spawn_to_setup_ms | 242 | 309 | 9 |
| 2000 | chat | spawn_to_first_frame_ms | 875 | 936 | 9 |
| 2000 | chat | setup_to_first_frame_ms | 631 | 633 | 9 |
| 2000 | chat | ipc_ms | 4 | 5 | 9 |
| 2000 | chat | census warm-1 | 9 | 26.444 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/policy/caps": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 2000 | chat | census warm-2 | 9 | 26.028 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/policy/caps": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 2000 | chat | census warm-3 | 9 | 25.54 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/policy/caps": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 2000 | approvals | spawn_to_setup_ms | 235 | 249 | 9 |
| 2000 | approvals | spawn_to_first_frame_ms | 824 | 834 | 9 |
| 2000 | approvals | setup_to_first_frame_ms | 585 | 593 | 9 |
| 2000 | approvals | ipc_ms | 1 | 3 | 9 |
| 2000 | approvals | census warm-1 | 9 | 25.759 | `{"GET /v1/approvals": 1, "GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1, "GET /v1/standing-rules": 1}` |
| 2000 | approvals | census warm-2 | 9 | 25.936 | `{"GET /v1/approvals": 1, "GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1, "GET /v1/standing-rules": 1}` |
| 2000 | approvals | census warm-3 | 9 | 25.739 | `{"GET /v1/approvals": 1, "GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1, "GET /v1/standing-rules": 1}` |
| 4000 | tasks | spawn_to_setup_ms | 280 | 290 | 8 |
| 4000 | tasks | spawn_to_first_frame_ms | 848 | 905 | 8 |
| 4000 | tasks | setup_to_first_frame_ms | 583 | 615 | 8 |
| 4000 | tasks | ipc_ms | 1 | 1 | 8 |
| 4000 | tasks | census warm-1 | 8 | 33.305 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 4000 | tasks | census warm-2 | 8 | 27.412 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 4000 | tasks | census warm-3 | 8 | 27.099 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 4000 | activity | spawn_to_setup_ms | 228 | 277 | 8 |
| 4000 | activity | spawn_to_first_frame_ms | 854 | 857 | 8 |
| 4000 | activity | setup_to_first_frame_ms | 588 | 634 | 8 |
| 4000 | activity | ipc_ms | 0 | 2 | 8 |
| 4000 | activity | census warm-1 | 8 | 36.458 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 4000 | activity | census warm-2 | 8 | 42.635 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 4000 | activity | census warm-3 | 8 | 36.121 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 4000 | chat | spawn_to_setup_ms | 242 | 244 | 9 |
| 4000 | chat | spawn_to_first_frame_ms | 822 | 874 | 9 |
| 4000 | chat | setup_to_first_frame_ms | 578 | 632 | 9 |
| 4000 | chat | ipc_ms | 6 | 7 | 9 |
| 4000 | chat | census warm-1 | 9 | 39.279 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/policy/caps": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 4000 | chat | census warm-2 | 9 | 31.953 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/policy/caps": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 4000 | chat | census warm-3 | 9 | 27.297 | `{"GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/brief": 1, "GET /v1/daemon/status": 1, "GET /v1/policy/caps": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1}` |
| 4000 | approvals | spawn_to_setup_ms | 236 | 236 | 9 |
| 4000 | approvals | spawn_to_first_frame_ms | 888 | 889 | 9 |
| 4000 | approvals | setup_to_first_frame_ms | 653 | 671 | 9 |
| 4000 | approvals | ipc_ms | 1 | 1 | 9 |
| 4000 | approvals | census warm-1 | 9 | 26.391 | `{"GET /v1/approvals": 1, "GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1, "GET /v1/standing-rules": 1}` |
| 4000 | approvals | census warm-2 | 9 | 26.925 | `{"GET /v1/approvals": 1, "GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1, "GET /v1/standing-rules": 1}` |
| 4000 | approvals | census warm-3 | 9 | 26.695 | `{"GET /v1/approvals": 1, "GET /v1/approvals?state=pending": 1, "GET /v1/bots": 1, "GET /v1/daemon/status": 1, "GET /v1/runs/{id}/detail": 1, "GET /v1/runs/{id}/events?after=0": 1, "GET /v1/runs?limit=100": 1, "GET /v1/runs?limit=200": 1, "GET /v1/standing-rules": 1}` |

## First-frame budget

- 1000 tasks: median 896 ms, p95 971 ms, budget 1000 ms: pass
- 1000 activity: median 751 ms, p95 754 ms, budget 1000 ms: pass
- 1000 chat: median 832 ms, p95 860 ms, budget 1000 ms: pass
- 1000 approvals: median 797 ms, p95 825 ms, budget 1000 ms: pass
- 2000 tasks: median 789 ms, p95 795 ms, budget 1000 ms: pass
- 2000 activity: median 807 ms, p95 827 ms, budget 1000 ms: pass
- 2000 chat: median 875 ms, p95 936 ms, budget 1000 ms: pass
- 2000 approvals: median 824 ms, p95 834 ms, budget 1000 ms: pass
- 4000 tasks: median 848 ms, p95 905 ms, budget 1000 ms: pass
- 4000 activity: median 854 ms, p95 857 ms, budget 1000 ms: pass
- 4000 chat: median 822 ms, p95 874 ms, budget 1000 ms: pass
- 4000 approvals: median 888 ms, p95 889 ms, budget 1000 ms: pass

## Idle request volume on the backlog fixture

- Fixture records: 4000; idle window: 300.0 s
- Requests during the window: 11
- Presence refresh after the appended run.ended: 56.819 ms (`run-00199:completed`)

| Path | Requests |
|---|---:|
| `GET /v1/approvals?state=pending` | 3 |
| `GET /v1/daemon/status` | 5 |
| `GET /v1/runs?limit=200` | 3 |
