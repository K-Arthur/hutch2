# S2.6 spend route first-frame measurement

- Date: 2026-12-14 14:26:06 -0700
- CPU: AMD Ryzen 7 3750H with Radeon Vega Mobile Gfx
- Memory: 23Gi
- Kernel: Linux 7.3.7-2-cachyos x86_64
- Session: wayland
- Shell: Tauri 2.13.0, `/home/karthur/CodingProjects/hutch/target/s2.6-worktree/target/release/hutch-desktop`
- Route: `#/spend` against the S0.4 replay store
- Method: the real `hutch-daemon serve` service is already listening; the shell attaches asynchronously and the route reads the run list, each run detail and the cap route before painting
- Cold method: first launch after build; page cache not explicitly dropped
- Budget: 1,000 ms (S0.6 tracking number; launch gate on reference hardware later)

| Run | Kind | Spawn to first frame | First frame received | IPC delay | Setup |
|---|---|---:|---:|---:|---:|
| cold-1 | cold | 1337 ms | 1339 ms | 2 ms | 560 ms |
| warm-1 | warm | 1305 ms | 1307 ms | 2 ms | 342 ms |
| warm-2 | warm | 1500 ms | 1503 ms | 3 ms | 407 ms |
| warm-3 | warm | 1297 ms | 1298 ms | 1 ms | 397 ms |

## Result

- Cold: 1337 ms; budget 1,000 ms: over.
- Warm: 1305 ms, 1500 ms, 1297 ms; budget 1,000 ms: over.

This is reported against the 1,000 ms tracking budget, not waived. The launch gate is judged on reference hardware later in Phase 1, as S0.8 obligation 3 states.

## Context

- S2.5 measured the same machine's receipts route at 1,916 ms cold and 939, 1,481 and 1,012 ms warm on the Ryzen 7 3750H.
- The spend route reads the run list, one detail per run in the store and the cap route before it paints; those channel reads are in the measurement.
- The service process is already running; these numbers measure the shell's spawn to first frame, not the service start.
