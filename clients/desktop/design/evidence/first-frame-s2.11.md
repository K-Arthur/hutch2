# S2.11 private chat route first-frame measurement

- Date: 2026-12-16 14:12:45 -0700
- CPU: AMD Ryzen 7 3750H with Radeon Vega Mobile Gfx
- Memory: 23Gi
- Kernel: Linux 7.3.7-2-cachyos x86_64
- Session: wayland
- Shell: Tauri 2.13.0, `/home/karthur/CodingProjects/hutch/.worktrees/S2.11/target/release/hutch-desktop`
- Route: `#/private` with the real `hutch-daemon serve` service already listening
- Method: the shell attaches asynchronously to the channel and the private screen reads the provider list and GET /v1/private/model after its first paint
- Cold method: first launch after build; page cache not explicitly dropped
- Budget: 1,000 ms (S0.6 tracking number; launch gate on reference hardware later)

| Run | Kind | Spawn to first frame | First frame received | IPC delay | Setup |
|---|---|---:|---:|---:|---:|
| cold-1 | cold | 2159 ms | 2198 ms | 39 ms | 1193 ms |
| warm-1 | warm | 961 ms | 962 ms | 1 ms | 246 ms |
| warm-2 | warm | 1168 ms | 1170 ms | 2 ms | 235 ms |
| warm-3 | warm | 1065 ms | 1067 ms | 2 ms | 311 ms |

## Result

- Cold: 2159 ms; budget 1,000 ms: over.
- Warm: 961 ms, 1168 ms, 1065 ms; budget 1,000 ms: over.

This is reported against the 1,000 ms tracking budget, not waived. The launch gate is judged on reference hardware later in Phase 1, as S0.8 obligation 3 states.

## Context

- The route paints the private frame, label and model panel first; the provider list and model preview are read asynchronously and never block the shell's first frame.
- The service process is already running; these numbers measure the shell's spawn to first frame, not the service start.
- Fixture providers are proofcloud and Ollama in the test app-data; no provider call is made for this measurement.
