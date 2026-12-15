# S2.10 Tasks route first-frame measurement

- Date: 2026-12-15 15:38:08 -0700
- CPU: AMD Ryzen 7 3750H with Radeon Vega Mobile Gfx
- Memory: 23Gi
- Kernel: Linux 7.3.7-2-cachyos x86_64
- Session: wayland
- Shell: Tauri 2.13.0, `/home/karthur/CodingProjects/hutch/.worktrees/S2.10/target/release/hutch-desktop`
- Route: `#/activity?tab=tasks` against the S0.4 replay store and the fixture task chats
- Method: the real `hutch-daemon serve` service is already listening; the shell attaches asynchronously and the route reads Activity through the real desktop commands
- Cold method: first launch after build; page cache not explicitly dropped
- Budget: 1,000 ms (S0.6 tracking number; launch gate on reference hardware later)

| Run | Kind | Spawn to first frame | First frame received | IPC delay | Setup |
|---|---|---:|---:|---:|---:|
| cold-1 | cold | 7436 ms | 7437 ms | 1 ms | 4291 ms |
| warm-1 | warm | 5664 ms | 5725 ms | 61 ms | 3174 ms |
| warm-2 | warm | 3796 ms | 3798 ms | 2 ms | 1629 ms |
| warm-3 | warm | 3068 ms | 3070 ms | 2 ms | 1332 ms |

## Result

- Cold: 7436 ms; budget 1,000 ms: over.
- Warm: 5664 ms, 3796 ms, 3068 ms; budget 1,000 ms: over.

This is reported against the 1,000 ms tracking budget, not waived. The launch gate is judged on reference hardware later in Phase 1, as S0.8 obligation 3 states.

## Context

- The Tasks route is Activity's Tasks tab: the same state-sorted view of job chats.
- The service process is already running; these numbers measure the shell's spawn to first frame, not the service start.
- The route renders fixture task chats and any live task chats derived from the replay store.
