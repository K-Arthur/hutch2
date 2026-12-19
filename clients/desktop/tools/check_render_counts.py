#!/usr/bin/env python3
"""Prove presence and daemon-status updates touch only their own DOM.

Runs the shell selftest on the 4,000-record PERF-BASELINE backlog fixture while
its last run is active, appends a real run.ended record at the marker and emits
one daemon-status change, then records render counters and MutationObserver
results for both updates.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from perf_shell_support import (
    DEFAULT_DAEMON,
    DEFAULT_DESKTOP,
    ROOT,
    cleanup_dir,
    seed_fixture,
    selftest_env,
    start_daemon,
)

sys.path.insert(0, str(ROOT / "scripts" / "perf"))
import fixture_payloads  # noqa: E402


def _append_record(app_data: Path, record: dict) -> None:
    path = app_data / "transcript" / "events.jsonl"
    with path.open("a", encoding="utf-8") as handle:
        handle.write(json.dumps(record, separators=(",", ":")) + "\n")


def _records(app_data: Path) -> list[dict]:
    path = app_data / "transcript" / "events.jsonl"
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line]


def _source() -> dict:
    return {"kind": "hutch", "ref": "render-counts", "seq": None, "direction": None}


def prepare_backlog(app_data: Path) -> str:
    """Clear the fixture's last pending approval so its last run is active."""
    records = _records(app_data)
    last_run = records[-1]["run_id"]
    max_seq = max(
        (item.get("run_seq", 0) for item in records if item.get("run_id") == last_run),
        default=0,
    )
    store_seq = len(records) + 1
    timestamp = "2026-12-18T12:00:00Z"
    _append_record(
        app_data,
        {
            "schema_version": "1.2.0",
            "store_seq": store_seq,
            "event_id": f"evt-{store_seq:06d}",
            "run_id": last_run,
            "run_seq": max_seq + 1,
            "session_id": f"session-{last_run}",
            "type": "approval.decided",
            "occurred_at": timestamp,
            "recorded_at": timestamp,
            "source": _source(),
            "payload": fixture_payloads._approval_decided(f"approval-{last_run}", timestamp),
        },
    )
    return last_run


def append_run_ended(app_data: Path, run_id: str) -> float:
    """Append a real run.ended record for the active run and return its time."""
    records = _records(app_data)
    max_seq = max(
        (item.get("run_seq", 0) for item in records if item.get("run_id") == run_id),
        default=0,
    )
    store_seq = max((item.get("store_seq", 0) for item in records), default=0) + 1
    timestamp = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    _append_record(
        app_data,
        {
            "schema_version": "1.2.0",
            "store_seq": store_seq,
            "event_id": f"evt-{store_seq:06d}",
            "run_id": run_id,
            "run_seq": max_seq + 1,
            "session_id": f"session-{run_id}",
            "type": "run.ended",
            "occurred_at": timestamp,
            "recorded_at": timestamp,
            "source": _source(),
            "payload": fixture_payloads._ended(run_id, timestamp, 0.009),
        },
    )
    return time.time() * 1000.0


def run_with_marker(
    desktop: Path,
    app_data: Path,
    url: str,
    token: str,
    run_id: str,
    route: str,
    timeout: float = 90.0,
) -> tuple[dict, dict]:
    marker_dir = Path(tempfile.mkdtemp(prefix="hutch-render-marker-"))
    log_path = marker_dir / "shell.log"
    env = selftest_env(app_data, url, token, route)
    env["HUTCH_SELFTEST_SHOT_DIR"] = str(marker_dir)
    env["HUTCH_SHELL_LOG"] = str(log_path)
    args = [str(desktop), "--selftest", "render-counts", "--app-data", str(app_data)]
    process = subprocess.Popen(
        args,
        cwd=ROOT,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    ready = marker_dir / "render-counts-presence.ready"
    go = marker_dir / "render-counts-presence.go"
    ended_at = None
    try:
        deadline = time.monotonic() + timeout
        while process.poll() is None:
            if time.monotonic() > deadline:
                process.kill()
                raise RuntimeError("render-counts selftest timed out")
            if ready.exists() and not go.exists():
                ended_at = append_run_ended(app_data, run_id)
                go.write_text("go", encoding="utf-8")
            time.sleep(0.02)
        stdout, stderr = process.communicate(timeout=10)
    finally:
        if process.poll() is None:
            process.kill()
            process.wait(timeout=5)
    report = None
    for line in reversed(stdout.splitlines()):
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(value, dict) and value.get("selftest") == "render-counts":
            report = value
            report["exit_code"] = process.returncode
            break
    if report is None:
        raise RuntimeError(
            f"render-counts produced no report; stdout tail: {stdout[-1200:]} "
            f"stderr tail: {stderr[-1200:]}"
        )
    log_lines = (
        log_path.read_text(encoding="utf-8", errors="replace").splitlines()
        if log_path.exists()
        else []
    )
    meta = {
        "ended_at_ms": ended_at,
        "presence_log": [line for line in log_lines if "presence change" in line][-4:],
        "marker_dir": str(marker_dir),
    }
    shutil.rmtree(marker_dir, ignore_errors=True)
    return report, meta


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--desktop", type=Path, default=DEFAULT_DESKTOP)
    parser.add_argument("--daemon", type=Path, default=DEFAULT_DAEMON)
    parser.add_argument("--records", type=int, default=4000)
    parser.add_argument("--route", default="#/activity?tab=tasks")
    parser.add_argument("--out", type=Path, default=None)
    args = parser.parse_args()
    for path in (args.desktop, args.daemon):
        if not path.exists():
            raise SystemExit(f"missing binary: {path}")
    token = f"hutch-renders-{os.getpid()}-{int(time.time())}"
    app_data = seed_fixture(args.records, "hutch-renders-")
    run_id = prepare_backlog(app_data)
    daemon = start_daemon(args.daemon, app_data, token)
    try:
        report, meta = run_with_marker(
            args.desktop,
            app_data,
            f"http://127.0.0.1:{daemon.port}",
            token,
            run_id,
            args.route,
        )
        result = {
            "generated_at": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
            "records": args.records,
            "route": args.route,
            "active_run": run_id,
            "report": report,
            "meta": {k: v for k, v in meta.items() if k != "marker_dir"},
        }
        if args.out:
            args.out.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(result, indent=2))
        return 0 if report.get("passed") is True else 1
    finally:
        daemon.shutdown()
        cleanup_dir(app_data.parent)


if __name__ == "__main__":
    raise SystemExit(main())
