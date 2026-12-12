# S2.2 shell first-frame measurement

- Date: 2026-12-12 04:35:47 -0700
- CPU: AMD Ryzen 7 3750H with Radeon Vega Mobile Gfx
- Memory: 23Gi
- Kernel: Linux 7.3.7-2-cachyos x86_64
- Session: wayland
- Shell: Tauri 2.13.0, `/home/karthur/CodingProjects/hutch/target/s2.2-worktree/target/release/hutch-desktop`
- Route: the main chat (`#/chat/main`), the shell's default route
- Data: named fixtures; engine state reading a temp app-data with no supervisor
- Cold method: first launch after build; page cache not explicitly dropped
- Budget: 1,000 ms (S0.6 tracking number; launch gate on reference hardware later)

| Run | Kind | Spawn to first frame | First frame received | IPC delay | Setup |
|---|---|---:|---:|---:|---:|
| cold-1 | cold | 1489 ms | 1490 ms | 1 ms | 554 ms |
| warm-1 | warm | 990 ms | 992 ms | 2 ms | 322 ms |
| warm-2 | warm | 884 ms | 885 ms | 1 ms | 256 ms |
| warm-3 | warm | 924 ms | 925 ms | 1 ms | 255 ms |

## Result

- Cold: 1489 ms; budget 1,000 ms: over.
- Warm: 990 ms, 884 ms, 924 ms; budget 1,000 ms: pass.

## Context and caveats

- S2.1 measured the gallery chat surface at 1,858-2,376 ms warm on this machine.
- S0.6 measured the empty shell at 546-592 ms warm and 1,640-2,807 ms cold.
- The cold sample is the first launch after the build; without a page-cache drop it is a lower bound, not a reboot-cold number.
- The launch gate is judged on reference hardware later in Phase 1, as S0.8 obligation 3 states.
