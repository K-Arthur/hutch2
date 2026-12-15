# S2.7 onboarding route first-frame measurement

- Date: 2026-12-15 01:25:17 -0700
- CPU: AMD Ryzen 7 3750H with Radeon Vega Mobile Gfx
- Memory: 23Gi
- Kernel: Linux 7.3.7-2-cachyos x86_64
- Session: wayland
- Shell: Tauri 2.13.0, `/home/karthur/CodingProjects/hutch/target/s2.7-worktree/target/release/hutch-desktop`
- Route: `#/onboarding`, step 1 (Provider), with the wizard's provider, workspace and practice status reads
- Method: the shell is launched with `HUTCH_NO_DAEMON_SPAWN=1` and a fresh app-data; the first frame is logged after the onboarding route renders
- Cold method: first launch after build; page cache not explicitly dropped
- Budget: 1,000 ms (S0.6 tracking number; the launch gate is judged on reference hardware later in Phase 1)

| Run | Kind | Spawn to first frame | First frame received | IPC delay | Setup |
|---|---|---:|---:|---:|---:|
| cold-1 | cold | 3502 ms | 3505 ms | 3 ms | 2365 ms |
| warm-1 | warm | 2415 ms | 2416 ms | 1 ms | 1265 ms |
| warm-2 | warm | 1080 ms | 1082 ms | 2 ms | 375 ms |
| warm-3 | warm | 1074 ms | 1076 ms | 2 ms | 392 ms |

## Result

- Cold: 3502 ms; budget 1,000 ms: over.
- Warm: 2415 ms, 1080 ms, 1074 ms; budget 1,000 ms: over.

## Context

- This is the first-run surface, not the chat surface. It reads the onboarding status and options before painting; no daemon is spawned for the measurement.
- S2.1 to S2.9 first-frame numbers on this machine are recorded beside this file. The chat route was essentially at budget warm and 1,826 ms cold in S2.3.
- Obligation 3 is to report the measurement, not to waive it. The launch gate is judged on reference hardware later in Phase 1.
