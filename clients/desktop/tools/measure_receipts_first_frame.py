#!/usr/bin/env python3
"""Measure the S2.5 receipts route's spawn-to-first-frame on this machine.

The route is `#/runs/<run_id>`, backed by the S0.4 replay store and the real
daemon service already listening. Two methods are not needed here: the route
cannot paint its timeline without the store, so the channel is started first
and the shell attaches asynchronously while the route waits for it.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
import time
from pathlib import Path

from channel_harness import Serve, build, fresh_dir, replay, run_with_tools, survivors
from measure_chat_first_frame import cache_drop, hardware, one_run, table, tauri_version

ROOT = Path(__file__).resolve().parents[3]
DESKTOP = ROOT / "clients" / "desktop"
DEFAULT_BINARY = ROOT / "target" / "release" / "hutch-desktop"
DEFAULT_OUT = DESKTOP / "design" / "evidence" / "first-frame-s2.5.md"


def markdown(
    rows: list[dict],
    cold_dropped: bool,
    binary: Path,
    hw: dict[str, str],
    version: str,
    run_id: str,
) -> str:
    cold = [row["first_frame_ms"] for row in rows if row["label"].startswith("cold")]
    warm = [row["first_frame_ms"] for row in rows if row["label"].startswith("warm")]
    lines = [
        "# S2.5 receipts route first-frame measurement",
        "",
        f"- Date: {time.strftime('%Y-%m-%d %H:%M:%S %z')}",
        f"- CPU: {hw['cpu']}",
        f"- Memory: {hw['memory']}",
        f"- Kernel: {hw['kernel']}",
        f"- Session: {hw['session']}",
        f"- Shell: Tauri {version}, `{binary}`",
        f"- Route: `#/runs/{run_id}` against the S0.4 replay store",
        "- Method: the real `hutch-daemon serve` service is already listening; the shell attaches asynchronously and the route waits for the store",
        f"- Cold method: {'page cache dropped with sudo -n' if cold_dropped else 'first launch after build; page cache not explicitly dropped'}",
        "- Budget: 1,000 ms (S0.6 tracking number; launch gate on reference hardware later)",
        "",
        "| Run | Kind | Spawn to first frame | First frame received | IPC delay | Setup |",
        "|---|---|---:|---:|---:|---:|",
    ]
    for row in rows:
        kind = "cold" if row["label"].startswith("cold") else "warm"
        lines.append(
            f"| {row['label']} | {kind} | {row['first_frame_ms']} ms | "
            f"{row['received_ms']} ms | {row['ipc_ms']} ms | "
            f"{row['setup_ms'] if row['setup_ms'] is not None else 'n/a'} ms |"
        )
    lines.extend(
        [
            "",
            "## Result",
            "",
            f"- Cold: {', '.join(f'{value} ms' for value in cold)}; budget 1,000 ms: "
            f"{'pass' if cold and max(cold) < 1000 else 'over'}.",
            f"- Warm: {', '.join(f'{value} ms' for value in warm)}; budget 1,000 ms: "
            f"{'pass' if warm and max(warm) < 1000 else 'over'}.",
            "",
            "This is reported against the 1,000 ms tracking budget, not waived. "
            "The launch gate is judged on reference hardware later in Phase 1, as "
            "S0.8 obligation 3 states.",
            "",
            "## Context",
            "",
            "- S2.3 measured the chat route at 966 to 1,047 ms warm and 1,826 ms cold "
            "on the Ryzen 7 3750H.",
            "- The receipts route reads one run detail through the channel before it "
            "paints; that read is part of the measurement, unlike the chat route's "
            "first paint.",
            "- The service process is already running; these numbers measure the "
            "shell's spawn to first frame, not the service start.",
            "",
        ]
    )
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
        build()
        subprocess.run(
            ["cargo", "build", "--release", "-p", "hutch-desktop"],
            cwd=ROOT,
            check=True,
        )
    if not args.binary.exists():
        raise SystemExit(f"shell binary not found: {args.binary}")
    app_data = fresh_dir("hutch-s25-first-frame")
    replay(app_data)
    run_id = run_with_tools(app_data)
    service = Serve(app_data, require_key=False)
    log_dir = args.out.parent / "first-frame-logs-s2.5"
    log_dir.mkdir(parents=True, exist_ok=True)
    hw = hardware()
    version = tauri_version()
    cold_dropped = cache_drop()
    extra = {
        "HUTCH_DAEMON_URL": f"http://127.0.0.1:{service.port}",
        "HUTCH_CHANNEL_TOKEN": service.token,
        "HUTCH_INITIAL_ROUTE": f"#/runs/{run_id}",
    }
    rows = [one_run(args.binary, log_dir, app_data, "cold-1", extra, False)]
    try:
        for index in range(1, args.warm_runs + 1):
            time.sleep(args.spacing)
            rows.append(one_run(args.binary, log_dir, app_data, f"warm-{index}", extra, False))
    finally:
        pids = service.pids()
        service.shutdown()
        surviving = survivors(pids)
        if surviving:
            raise SystemExit(f"first-frame service left processes running: {surviving}")
    report = markdown(rows, cold_dropped, args.binary, hw, version, run_id)
    args.out.write_text(report, encoding="utf-8")
    print(report)
    return 0


if __name__ == "__main__":
    sys.exit(main())
