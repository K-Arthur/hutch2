# S2.8 settings route first-frame measurement

- Date: 2026-12-15 04:06:29 -0700
- CPU: AMD Ryzen 7 3750H with Radeon Vega Mobile Gfx
- Memory: 23Gi
- Kernel: Linux 7.3.7-2-cachyos x86_64
- Session: wayland
- Shell: Tauri 2.13.0, `/home/karthur/CodingProjects/hutch/.worktrees/S2.8/target/release/hutch-desktop`
- Route: `#/settings`, reading provider key references, memory files, data location and app info before paint
- Method: the shell is launched with `HUTCH_NO_DAEMON_SPAWN=1` and a seeded app-data folder; the first frame is logged after the settings route renders
- Cold method: first launch after build; page cache not explicitly dropped
- Budget: 1,000 ms (S0.6 tracking number; the launch gate is judged on reference hardware later in Phase 1)

| Run | Kind | Spawn to first frame | First frame received | IPC delay | Setup |
|---|---|---:|---:|---:|---:|
| cold-1 | cold | 1240 ms | 1241 ms | 1 ms | 365 ms |
| warm-1 | warm | 967 ms | 968 ms | 1 ms | 290 ms |
| warm-2 | warm | 901 ms | 903 ms | 2 ms | 241 ms |
| warm-3 | warm | 1036 ms | 1037 ms | 1 ms | 292 ms |

## Result

- Cold: 1240 ms; budget 1,000 ms: over.
- Warm: 967 ms, 901 ms, 1036 ms; budget 1,000 ms: over.

## Context

- The settings route reads the settings view (provider key references through the OS keychain lookup, memory files and grants, data location entries) before painting; those reads are part of the measurement.
- No daemon is spawned for the measurement; the settings screen reads local stores directly.
- S2.2 to S2.9 first-frame numbers on this machine are recorded beside this file. The chat route was essentially at budget warm and 1,826 ms cold in S2.3.
- Obligation 3 is to report the measurement, not to waive it. The launch gate is judged on reference hardware later in Phase 1.
