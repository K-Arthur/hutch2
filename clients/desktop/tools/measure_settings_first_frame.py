#!/usr/bin/env python3
"""Measure the S2.8 settings route's spawn-to-first-frame on this machine."""

from __future__ import annotations

import argparse
import subprocess
import sys
import time
from pathlib import Path

from channel_harness import fresh_dir
from measure_chat_first_frame import cache_drop, hardware, one_run, table, tauri_version
from settings_check_support import (
    clear_service,
    fresh_service,
    keychain_clear,
    seed_settings_store,
)

ROOT = Path(__file__).resolve().parents[3]
DESKTOP = ROOT / "clients" / "desktop"
DEFAULT_BINARY = ROOT / "target" / "release" / "hutch-desktop"
DEFAULT_OUT = DESKTOP / "design" / "evidence" / "first-frame-s2.8.md"


def markdown(
    rows: list[dict],
    cold_dropped: bool,
    binary: Path,
    hw: dict[str, str],
    version: str,
) -> str:
    cold = [row["first_frame_ms"] for row in rows if row["label"].startswith("cold")]
    warm = [row["first_frame_ms"] for row in rows if row["label"].startswith("warm")]
    lines = [
        "# S2.8 settings route first-frame measurement",
        "",
        f"- Date: {time.strftime('%Y-%m-%d %H:%M:%S %z')}",
        f"- CPU: {hw['cpu']}",
        f"- Memory: {hw['memory']}",
        f"- Kernel: {hw['kernel']}",
        f"- Session: {hw['session']}",
        f"- Shell: Tauri {version}, `{binary}`",
        "- Route: `#/settings`, reading provider key references, memory files, data location and app info before paint",
        "- Method: the shell is launched with `HUTCH_NO_DAEMON_SPAWN=1` and a seeded app-data folder; the first frame is logged after the settings route renders",
        f"- Cold method: {'page cache dropped with sudo -n' if cold_dropped else 'first launch after build; page cache not explicitly dropped'}",
        "- Budget: 1,000 ms (S0.6 tracking number; the launch gate is judged on reference hardware later in Phase 1)",
        "",
        *table(rows),
        "",
        "## Result",
        "",
        f"- Cold: {', '.join(f'{value} ms' for value in cold)}; budget 1,000 ms: "
        f"{'pass' if cold and max(cold) < 1000 else 'over'}.",
        f"- Warm: {', '.join(f'{value} ms' for value in warm)}; budget 1,000 ms: "
        f"{'pass' if warm and max(warm) < 1000 else 'over'}.",
        "",
        "## Context",
        "",
        "- The settings route reads the settings view (provider key references through the OS keychain lookup, memory files and grants, data location entries) before painting; those reads are part of the measurement.",
        "- No daemon is spawned for the measurement; the settings screen reads local stores directly.",
        "- S2.2 to S2.9 first-frame numbers on this machine are recorded beside this file. The chat route was essentially at budget warm and 1,826 ms cold in S2.3.",
        "- Obligation 3 is to report the measurement, not to waive it. The launch gate is judged on reference hardware later in Phase 1.",
        "",
    ]
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, default=DEFAULT_BINARY)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    parser.add_argument("--warm-runs", type=int, default=3)
    parser.add_argument("--spacing", type=float, default=2.0)
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        subprocess.run(
            ["cargo", "build", "--release", "-p", "hutch-desktop"],
            cwd=ROOT,
            check=True,
        )
    if not args.binary.exists():
        raise SystemExit(f"shell binary not found: {args.binary}")
    log_dir = args.out.parent / "first-frame-logs-s2.8"
    log_dir.mkdir(parents=True, exist_ok=True)
    app_data = fresh_dir("hutch-s28-first-frame")
    workspace = fresh_dir("hutch-s28-first-frame-workspace")
    service = fresh_service("hutch-s28-first-frame")
    try:
        seed_settings_store(app_data, workspace, service, "s28-first-frame-sentinel")
        hw = hardware()
        version = tauri_version()
        cold_dropped = cache_drop()
        extra = {
            "HUTCH_INITIAL_ROUTE": "#/settings",
            "HUTCH_KEYCHAIN_SERVICE": service,
            "HUTCH_EXPORT_ROOT": str(log_dir / "exports"),
            "HUTCH_DEFAULT_WORKSPACE": str(workspace),
        }
        rows = [one_run(args.binary, log_dir, app_data, "cold-1", extra, True)]
        for index in range(1, args.warm_runs + 1):
            time.sleep(args.spacing)
            rows.append(one_run(args.binary, log_dir, app_data, f"warm-{index}", extra, True))
    finally:
        clear_service(service)
        keychain_clear(service, "openrouter", "default")
    report = markdown(rows, cold_dropped, args.binary, hw, version)
    args.out.write_text(report, encoding="utf-8")
    print(report)
    return 0


if __name__ == "__main__":
    sys.exit(main())
