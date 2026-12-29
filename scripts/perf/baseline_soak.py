#!/usr/bin/env python3
"""Parked-approval soak: a real parked run plus an approvals long-poll."""

from __future__ import annotations

import os
import shutil
import sys
import tempfile
import threading
import time
from pathlib import Path

from baseline_fixture import call, seed_fixture
from perf_daemon import Daemon
from perf_environment import ROOT, median_p95


def soak(binary: Path, records: int, token: str, seconds: int, args) -> dict:
    """Park one real approval, then hold a long-poll and sample daemon CPU."""
    sys.path.insert(0, str(ROOT / "clients" / "desktop" / "tools"))
    from check_approvals import write_policy, write_source  # noqa: E402

    base = Path(tempfile.mkdtemp(prefix="hutch-perf-soak-"))
    try:
        fixture = seed_fixture(base, records)
        write_policy(base, base / "workspace", ttl=300)
        source = write_source(base / "source")
        daemon = Daemon(binary, base, token, source=source)
        try:
            approval_id = _parked_approval(daemon, token)
            result = _soak_window(daemon, token, approval_id, seconds)
            result.update({"records": records, "fixture_bytes": fixture["bytes"]})
            return result
        finally:
            daemon.shutdown()
    finally:
        shutil.rmtree(base, ignore_errors=True)


def _parked_approval(daemon, token: str) -> str:
    try:
        call(daemon.port, token, "POST", "/v1/daemon/start", {})
    except RuntimeError as error:
        # The daemon now starts its engine by itself; 409 already_running is fine.
        if "already_running" not in str(error):
            raise
    _wait_state(daemon, token, "running")
    _, created = call(
        daemon.port, token, "POST", "/v1/runs",
        {"prompt": "APPROVAL_DELETE perf soak", "bot_id": "default"},
    )
    run_id = created["id"]
    return _wait_approval(daemon, token, run_id)


def _wait_state(daemon, token: str, wanted: str) -> None:
    deadline = time.monotonic() + 60
    while time.monotonic() < deadline:
        _, status = call(daemon.port, token, "GET", "/v1/daemon/status")
        if isinstance(status, dict) and status.get("state") == wanted:
            return
        time.sleep(0.1)
    raise RuntimeError(f"engine did not reach {wanted} during soak")


def _wait_approval(daemon, token: str, run_id: str) -> str:
    deadline = time.monotonic() + 60
    while time.monotonic() < deadline:
        _, approvals = call(daemon.port, token, "GET", "/v1/approvals?state=pending")
        found = [item for item in approvals or [] if item.get("run_id") == run_id]
        if found:
            return found[0]["id"]
        time.sleep(0.1)
    raise RuntimeError("the soak run never parked an approval")


def _soak_window(daemon, token: str, approval_id: str, seconds: int) -> dict:
    before = _cpu_seconds(daemon.process.pid)
    long_poll: dict = {}
    thread = threading.Thread(
        target=_long_poll, args=(daemon, token, approval_id, seconds, long_poll), daemon=True
    )
    started = time.monotonic()
    thread.start()
    polls = _poll_pending(daemon, token, started, seconds)
    thread.join(timeout=seconds + 20)
    elapsed = time.monotonic() - started
    after = _cpu_seconds(daemon.process.pid)
    _, remaining = call(daemon.port, token, "GET", "/v1/approvals?state=pending")
    cpu = after - before
    return {
        "duration_s": round(elapsed, 3),
        "daemon_cpu_seconds": round(cpu, 3),
        "daemon_cpu_percent": round(cpu / elapsed * 100.0, 1),
        "pending_poll": median_p95(polls),
        "long_poll": long_poll,
        "pending_remaining": len(remaining or []),
    }


def _long_poll(daemon, token: str, approval_id: str, seconds: int, out: dict) -> None:
    elapsed, _ = call(
        daemon.port, token, "GET",
        f"/v1/approvals/{approval_id}?wait_seconds={seconds}",
        timeout=seconds + 20,
    )
    out["elapsed_ms"] = round(elapsed, 3)


def _poll_pending(daemon, token: str, started: float, seconds: int) -> list[float]:
    polls = []
    while time.monotonic() - started < seconds:
        elapsed, _ = call(daemon.port, token, "GET", "/v1/approvals?state=pending")
        polls.append(elapsed)
        time.sleep(1.0)
    return polls


def _cpu_seconds(pid: int) -> float:
    text = Path(f"/proc/{pid}/stat").read_text(encoding="utf-8")
    fields = text.rsplit(")", 1)[1].split()
    ticks = int(fields[11]) + int(fields[12])
    return ticks / os.sysconf(os.sysconf_names["SC_CLK_TCK"])
