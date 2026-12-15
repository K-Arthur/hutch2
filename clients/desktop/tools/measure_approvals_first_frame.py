#!/usr/bin/env python3
"""Measure the S2.4 approvals inbox route's spawn-to-first-frame.

The route is `#/approvals`, backed by a fresh transcript store with one parked
approval and the real daemon service already listening. The route reads the
approval list, the run detail and the standing-rule store through the channel
before it paints, so those reads are part of the measurement.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
import time
from pathlib import Path

from channel_harness import Serve, build, fresh_dir, survivors
from check_approvals import write_policy, write_source
from measure_chat_first_frame import cache_drop, hardware, one_run, table, tauri_version

ROOT = Path(__file__).resolve().parents[3]
DESKTOP = ROOT / "clients" / "desktop"
DEFAULT_BINARY = ROOT / "target" / "release" / "hutch-desktop"
DEFAULT_OUT = DESKTOP / "design" / "evidence" / "first-frame-s2.4.md"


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
        "# S2.4 approvals inbox route first-frame measurement",
        "",
        f"- Date: {time.strftime('%Y-%m-%d %H:%M:%S %z')}",
        f"- CPU: {hw['cpu']}",
        f"- Memory: {hw['memory']}",
        f"- Kernel: {hw['kernel']}",
        f"- Session: {hw['session']}",
        f"- Shell: Tauri {version}, `{binary}`",
        f"- Route: `#/approvals` with one parked approval from run `{run_id}`",
        "- Method: the real `hutch-daemon serve` service is already listening; the shell attaches asynchronously and the route reads `/v1/approvals`, the approval run's detail and `/v1/standing-rules` before painting",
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
            "- S2.3 measured the chat route at 966 to 1,047 ms warm and 1,826 ms cold, "
            "and S2.6 measured the spend route at 1,337 ms cold on the Ryzen 7 3750H.",
            "- The inbox route reads the approval list, one run detail and the standing-rule "
            "store before it paints; those channel reads are in the measurement.",
            "- The service process is already running; these numbers measure the shell's "
            "spawn to first frame, not the service start.",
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
    app_data = fresh_dir("hutch-s24-first-frame")
    workspace = fresh_dir("hutch-s24-first-frame-workspace")
    source_dir = fresh_dir("hutch-s24-first-frame-source")
    write_policy(app_data, workspace, ttl=300)
    source = write_source(source_dir)
    service = Serve(app_data, require_key=False, source=source)
    pids = service.pids()
    log_dir = args.out.parent / "first-frame-logs-s2.4"
    log_dir.mkdir(parents=True, exist_ok=True)
    try:
        service.start_engine()
        service.wait_engine("running", timeout=60)
        run = service.create_run("APPROVAL_DELETE first frame inbox")
        run_id = run["id"]
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            status, approvals = service.request("GET", "/v1/approvals?state=pending")
            if status == 200 and approvals:
                break
            time.sleep(0.1)
        else:
            raise RuntimeError("the inbox first-frame run did not park")
        hw = hardware()
        version = tauri_version()
        cold_dropped = cache_drop()
        extra = {
            "HUTCH_DAEMON_URL": f"http://127.0.0.1:{service.port}",
            "HUTCH_CHANNEL_TOKEN": service.token,
            "HUTCH_INITIAL_ROUTE": "#/approvals",
        }
        rows = [one_run(args.binary, log_dir, app_data, "cold-1", extra, False)]
        for index in range(1, args.warm_runs + 1):
            time.sleep(args.spacing)
            rows.append(one_run(args.binary, log_dir, app_data, f"warm-{index}", extra, False))
    finally:
        try:
            pids.extend(service.pids())
        except Exception:
            pass
        service.shutdown()
        surviving = survivors(sorted(set(pids)))
        if surviving:
            raise SystemExit(f"first-frame service left processes running: {surviving}")
    report = markdown(rows, cold_dropped, args.binary, hw, version, run_id)
    args.out.write_text(report, encoding="utf-8")
    print(report)
    return 0


if __name__ == "__main__":
    sys.exit(main())
