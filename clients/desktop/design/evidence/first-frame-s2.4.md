# S2.4 approvals inbox route first-frame measurement

- Date: 2026-12-14 22:53:05 -0700
- CPU: AMD Ryzen 7 3750H with Radeon Vega Mobile Gfx
- Memory: 23Gi
- Kernel: Linux 7.3.7-2-cachyos x86_64
- Session: wayland
- Shell: Tauri 2.13.0, `/home/karthur/CodingProjects/hutch/target/s2.4-worktree/target/release/hutch-desktop`
- Route: `#/approvals` with one parked approval from run `run-1797313972181-1`
- Method: the real `hutch-daemon serve` service is already listening; the shell attaches asynchronously and the route reads `/v1/approvals`, the approval run's detail and `/v1/standing-rules` before painting
- Cold method: first launch after build; page cache not explicitly dropped
- Budget: 1,000 ms (S0.6 tracking number; launch gate on reference hardware later)

| Run | Kind | Spawn to first frame | First frame received | IPC delay | Setup |
|---|---|---:|---:|---:|---:|
| cold-1 | cold | 2185 ms | 2186 ms | 1 ms | 999 ms |
| warm-1 | warm | 1238 ms | 1239 ms | 1 ms | 372 ms |
| warm-2 | warm | 954 ms | 968 ms | 14 ms | 322 ms |
| warm-3 | warm | 1235 ms | 1236 ms | 1 ms | 275 ms |

## Result

- Cold: 2185 ms; budget 1,000 ms: over.
- Warm: 1238 ms, 954 ms, 1235 ms; budget 1,000 ms: over.

This is reported against the 1,000 ms tracking budget, not waived. The launch gate is judged on reference hardware later in Phase 1, as S0.8 obligation 3 states.

## Context

- S2.3 measured the chat route at 966 to 1,047 ms warm and 1,826 ms cold, and S2.6 measured the spend route at 1,337 ms cold on the Ryzen 7 3750H.
- The inbox route reads the approval list, one run detail and the standing-rule store before it paints; those channel reads are in the measurement.
- The service process is already running; these numbers measure the shell's spawn to first frame, not the service start.
