"""Shared assertions and subprocess runners for GUI integration checks."""

from __future__ import annotations

import json
import os
import subprocess
from pathlib import Path

from shell_harness import ROOT, SHELL

ASSERTIONS: list[dict] = []


def check(condition: bool, message: str) -> None:
    """Record and assert one named GUI integration check."""
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def run_shell(app_data: Path, name: str, expect: str | None, extra: dict[str, str], timeout: int = 120) -> dict:
    """Run one desktop shell selftest case in an isolated app-data directory."""
    env = os.environ.copy()
    env.pop("HUTCH_DAEMON_URL", None)
    env.pop("HUTCH_CHANNEL_TOKEN", None)
    env.pop("HUTCH_NO_DAEMON_SPAWN", None)
    env["HUTCH_APP_DATA"] = str(app_data)
    env.update(extra)
    args = [str(SHELL), "--selftest", name, "--app-data", str(app_data)]
    if expect:
        args.extend(["--expect-daemon-state", expect])
    completed = subprocess.run(args, cwd=ROOT, env=env, capture_output=True, text=True, timeout=timeout)
    report = None
    for line in reversed(completed.stdout.splitlines()):
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(value, dict) and value.get("selftest") == name:
            report = value
            break
    if report is None:
        raise RuntimeError(
            f"{name} produced no report; rc={completed.returncode}; "
            f"stdout={completed.stdout[-1500:]} stderr={completed.stderr[-800:]}"
        )
    report["exit_code"] = completed.returncode
    return report


def run_live(service, app_data: Path, name: str, expect: str | None = None, extra: dict[str, str] | None = None, timeout: int = 180) -> dict:
    """Run one desktop shell selftest case against a live daemon service."""
    env = {
        "HUTCH_DAEMON_URL": f"http://127.0.0.1:{service.port}",
        "HUTCH_CHANNEL_TOKEN": service.token,
    }
    if extra:
        env.update(extra)
    return run_shell(app_data, name, expect, env, timeout=timeout)
