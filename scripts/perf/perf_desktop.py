#!/usr/bin/env python3
"""Run one desktop launch through the request proxy and parse its frame log."""

from __future__ import annotations

import os
import re
import subprocess
import time
from pathlib import Path

from perf_environment import ROOT
from perf_proxy import RequestProxy


def parse_first_frame_log(path: Path) -> dict:
    """Read the Tauri setup and first-frame epoch-ms marks from a shell log."""
    setup = None
    at = None
    received = None
    if path.exists():
        for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
            match = re.match(r"^(\d+) app: setup$", line)
            if match:
                setup = int(match.group(1))
            match = re.search(r"first_frame at=(\d+) received=(\d+)", line)
            if match:
                at, received = int(match.group(1)), int(match.group(2))
    return {"setup": setup, "at": at, "received": received}


def run_desktop(
    binary: Path, app_data: Path, daemon_port: int, token: str, route: str, log: Path
) -> dict:
    """Launch the desktop once, return its clocks and request census."""
    proxy = RequestProxy(daemon_port)
    try:
        env = _desktop_env(app_data, proxy.port, token, route, log)
        if log.exists():
            log.unlink()
        spawn = int(time.time() * 1000)
        process = subprocess.Popen(
            [str(binary)], cwd=ROOT, env=env,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
        _wait_or_kill(process, log)
        parsed = parse_first_frame_log(log)
        if parsed["at"] is None or parsed["received"] is None:
            raise RuntimeError(f"no first_frame in {log}")
        requests = proxy.stop()
        census = [item for item in requests if spawn <= item["arrival_ms"] <= parsed["received"]]
        return _clock_metrics(spawn, parsed, census)
    finally:
        proxy.stop()


def _desktop_env(app_data: Path, proxy_port: int, token: str, route: str, log: Path) -> dict:
    env = os.environ.copy()
    env["HUTCH_SHELL_LOG"] = str(log)
    env["HUTCH_SHELL_EXIT_AFTER_FRAME_MS"] = "300"
    env["HUTCH_APP_DATA"] = str(app_data)
    env["HUTCH_DAEMON_URL"] = f"http://127.0.0.1:{proxy_port}"
    env["HUTCH_CHANNEL_TOKEN"] = token
    env["HUTCH_INITIAL_ROUTE"] = route
    env.pop("HUTCH_NO_DAEMON_SPAWN", None)
    env.pop("HUTCH_SHELL_SELFTEST_VISIBLE", None)
    return env


def _wait_or_kill(process: subprocess.Popen, log: Path) -> None:
    try:
        process.wait(timeout=180)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()
        raise RuntimeError(f"desktop did not exit after first frame: {log}")


def _clock_metrics(spawn: int, parsed: dict, census: list[dict]) -> dict:
    setup = parsed["setup"]
    return {
        "spawn": spawn,
        "setup": setup,
        "at": parsed["at"],
        "received": parsed["received"],
        "spawn_to_setup_ms": setup - spawn if setup else None,
        "spawn_to_first_frame_ms": parsed["at"] - spawn,
        "setup_to_first_frame_ms": parsed["at"] - setup if setup else None,
        "ipc_ms": parsed["received"] - parsed["at"],
        "requests": census,
    }
