# S2.5 receipts route first-frame measurement

- Date: 2026-12-13 09:46:32 -0700
- CPU: AMD Ryzen 7 3750H with Radeon Vega Mobile Gfx
- Memory: 23Gi
- Kernel: Linux 7.3.7-2-cachyos x86_64
- Session: wayland
- Shell: Tauri 2.13.0, `/home/karthur/CodingProjects/hutch/target/release/hutch-desktop`
- Route: `#/runs/run-5fb1628f-acff-4dbf-b885-1078d05d6704-t2` against the S0.4 replay store
- Method: the real `hutch-daemon serve` service is already listening; the shell attaches asynchronously and the route waits for the store
- Cold method: first launch after build; page cache not explicitly dropped
- Budget: 1,000 ms (S0.6 tracking number; launch gate on reference hardware later)

| Run | Kind | Spawn to first frame | First frame received | IPC delay | Setup |
|---|---|---:|---:|---:|---:|
| cold-1 | cold | 1916 ms | 1921 ms | 5 ms | 875 ms |
| warm-1 | warm | 939 ms | 941 ms | 2 ms | 291 ms |
| warm-2 | warm | 1481 ms | 1483 ms | 2 ms | 334 ms |
| warm-3 | warm | 1012 ms | 1014 ms | 2 ms | 315 ms |

## Result

- Cold: 1916 ms; budget 1,000 ms: over.
- Warm: 939 ms, 1481 ms, 1012 ms; budget 1,000 ms: over.

This is reported against the 1,000 ms tracking budget, not waived. The launch gate is judged on reference hardware later in Phase 1, as S0.8 obligation 3 states.

## Context

- S2.3 measured the chat route at 966 to 1,047 ms warm and 1,826 ms cold on the Ryzen 7 3750H.
- The receipts route reads one run detail through the channel before it paints; that read is part of the measurement, unlike the chat route's first paint.
- The service process is already running; these numbers measure the shell's spawn to first frame, not the service start.
