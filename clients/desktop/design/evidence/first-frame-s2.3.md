# S2.3 chat route first-frame measurement

- Date: 2026-12-12 14:31:01 -0700
- CPU: AMD Ryzen 7 3750H with Radeon Vega Mobile Gfx
- Memory: 23Gi
- Kernel: Linux 7.3.7-2-cachyos x86_64
- Session: wayland
- Shell: Tauri 2.13.0, `/home/karthur/CodingProjects/hutch/target/s2.3-worktree/target/release/hutch-desktop`
- Route: the main chat (`#/chat/main`) with the run view slot and the fixture history
- Shell-only method: `HUTCH_NO_DAEMON_SPAWN=1` and a temp app-data, the S2.2 method
- Channel method: the `hutch-daemon serve` service is already listening; the shell attaches asynchronously via `HUTCH_DAEMON_URL`
- Cold method: first launch after build; page cache not explicitly dropped
- Budget: 1,000 ms (S0.6 tracking number; launch gate on reference hardware later)

## Shell-only (S2.2 comparison method)

| Run | Kind | Spawn to first frame | First frame received | IPC delay | Setup |
|---|---|---:|---:|---:|---:|
| cold-1 | cold | 1826 ms | 1827 ms | 1 ms | 1094 ms |
| warm-1 | warm | 1047 ms | 1049 ms | 2 ms | 284 ms |
| warm-2 | warm | 966 ms | 975 ms | 9 ms | 289 ms |
| warm-3 | warm | 983 ms | 984 ms | 1 ms | 281 ms |

## With the channel service running

| Run | Kind | Spawn to first frame | First frame received | IPC delay | Setup |
|---|---|---:|---:|---:|---:|
| channel-warm-1 | warm | 1013 ms | 1015 ms | 2 ms | 387 ms |
| channel-warm-2 | warm | 956 ms | 958 ms | 2 ms | 271 ms |

## Result

- Shell-only cold: 1826 ms; budget 1,000 ms: over.
- Shell-only warm: 1047 ms, 966 ms, 983 ms; budget 1,000 ms: over.
- Channel warm: 1013 ms, 956 ms; the asynchronous channel connect did not block the first frame.

## Context

- S2.2 measured the same shell route at 1,489 ms cold and 990, 884 and 924 ms warm on this machine.
- The channel runs start after the service is already listening; they measure the shell launch, not the service start.
- The cold sample is the first launch after the build; without a page-cache drop it is a lower bound.
- The launch gate is judged on reference hardware later in Phase 1, as S0.8 obligation 3 states.
