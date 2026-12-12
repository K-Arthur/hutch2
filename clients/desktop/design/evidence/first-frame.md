# S2.1 first-frame measurement

- Date: 2026-12-12, 01:31–01:33 -0700
- CPU: AMD Ryzen 7 3750H with Radeon Vega Mobile Gfx
- Memory: 23 GiB
- Kernel: Linux 7.3.7-2-cachyos x86_64
- Session: Wayland
- Probe: the S0.6 scratch Tauri shell, Tauri 2.13.0, pointed at the gallery build
- Binary: `~/.cache/hutch-spike/s0.6/tauri-probe/src-tauri/target/release/hutch-s06-probe`
- Cold method: first launch after the build; the page cache was not explicitly dropped (`sudo -n` for `/proc/sys/vm/drop_caches` was refused), so cold is a lower bound, not a reboot-cold number
- Budget: 1,000 ms (S0.6 tracking number; the launch gate is measured on reference hardware later in Phase 1)

## Full gallery route (`all`)

| Run | Kind | Spawn to first frame | First frame received | IPC delay | Setup |
|---|---|---:|---:|---:|---:|
| cold-1 | cold | 2185 ms | 2187 ms | 2 ms | 1244 ms |
| warm-1 | warm | 1915 ms | 1918 ms | 3 ms | 869 ms |
| warm-2 | warm | 1765 ms | 1768 ms | 3 ms | 488 ms |
| warm-3 | warm | 2014 ms | 2019 ms | 5 ms | 605 ms |

## Representative chat surface (`chat`)

| Run | Kind | Spawn to first frame | First frame received | IPC delay | Setup |
|---|---|---:|---:|---:|---:|
| cold-1 | cold | 2024 ms | 2026 ms | 2 ms | 1011 ms |
| warm-1 | warm | 1906 ms | 1910 ms | 4 ms | 722 ms |
| warm-2 | warm | 1858 ms | 1864 ms | 6 ms | 527 ms |
| warm-3 | warm | 2376 ms | 2382 ms | 6 ms | 748 ms |

## Result

**Over the 1,000 ms tracking budget on this machine, on both routes. Reported as
over, not rounded to a pass.**

- Full gallery: 2,185 ms cold; 1,765–2,014 ms warm.
- Chat surface: 2,024 ms cold; 1,858–2,376 ms warm.
- S0.6 empty-shell context: 546–592 ms warm and 1,640–2,807 ms cold on the same laptop.
- The webview/process setup column is included in the spawn-to-first-frame time; the
  IPC delay is 2–6 ms, so the number is not an IPC artefact.
- The full gallery is intentionally heavy (all 55 text styles, 68 icons, 40 avatars,
  every component and the gate checklist). The chat surface is a representative
  gallery screen, not S2.2's app shell; it still renders the full message-kind set,
  three approval cards and the composer.
- The 1 s budget is not met here. This is the S0.8 obligation 3 risk confirmed on
  this hardware; the launch judgement happens on reference hardware later in Phase
  1. S2.1 measures and reports; it does not waive the gate.

## Method and end state

The probe's page marks the gallery ready after the view is rendered, then its first
`requestAnimationFrame` invokes the probe's `first_frame` IPC hook. The harness
records the epoch immediately before spawn and parses the probe log:

```sh
python3 clients/desktop/tools/measure_first_frame.py \
  --out clients/desktop/design/evidence/first-frame-chat.md \
  --route "chat surface"
```

The shared generator/probe setup is documented in `clients/desktop/README.md`. The
probe was run with no autostart and exited after each frame; no daemon or probe
process was left running. Raw logs from the last run are under
`design/evidence/first-frame-logs/`; the full-gallery run's numbers are recorded in
the table above.
