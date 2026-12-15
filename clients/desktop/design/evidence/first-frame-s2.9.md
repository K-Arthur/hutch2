# S2.9 roster route first-frame measurement

- Date: 2026-12-14 20:11:01 -0700
- CPU: AMD Ryzen 7 3750H with Radeon Vega Mobile Gfx
- Memory: 23Gi
- Kernel: Linux 7.3.7-2-cachyos x86_64
- Session: wayland
- Shell: Tauri 2.13.0, `/home/karthur/CodingProjects/hutch/target/s2.9-worktree/target/release/hutch-desktop`
- Route: `#/assistants` against the S0.4 replay store
- Method: the real `hutch-daemon serve` service is already listening; the shell attaches asynchronously and the route reads the run list and pending approvals for presence before painting
- Cold method: first launch after build; page cache not explicitly dropped
- Budget: 1,000 ms (S0.6 tracking number; launch gate on reference hardware later)

| Run | Kind | Spawn to first frame | First frame received | IPC delay | Setup |
|---|---|---:|---:|---:|---:|
| cold-1 | cold | 2244 ms | 2246 ms | 2 ms | 1313 ms |
| warm-1 | warm | 1178 ms | 1180 ms | 2 ms | 418 ms |
| warm-2 | warm | 1425 ms | 1426 ms | 1 ms | 243 ms |
| warm-3 | warm | 1265 ms | 1266 ms | 1 ms | 365 ms |

## Result

- Cold: 2244 ms; budget 1,000 ms: over.
- Warm: 1178 ms, 1425 ms, 1265 ms; budget 1,000 ms: over.

This is reported against the 1,000 ms tracking budget, not waived. The launch gate is judged on reference hardware later in Phase 1, as S0.8 obligation 3 states.

## Context

- S2.6 measured the spend route at 1,337 ms cold and 1,297 to 1,500 ms warm on the Ryzen 7 3750H.
- The roster route paints the sidebar, the assistants roster and the selected assistant page from the same presence state; it reads the run list and the pending-approval queue before paint.
- The service process is already running; these numbers measure the shell's spawn to first frame, not the service start.
