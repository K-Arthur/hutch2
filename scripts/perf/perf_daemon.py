#!/usr/bin/env python3
"""Start and stop the real daemon on a fixture app-data directory."""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import time
from pathlib import Path

from perf_environment import ROOT, request_json


class Daemon:
    """A listening hutch-daemon serve process and its startup timing."""

    def __init__(self, binary: Path, app_data: Path, token: str, source: Path | None = None):
        self.binary = binary
        self.app_data = app_data
        self.token = token
        self.port = 0
        self.startup_ms = 0.0
        self.lines: list[str] = []
        args = [str(binary), "serve", "--app-data", str(app_data), "--port", "0", "--token", token]
        if source is not None:
            args += _source_args(source)
        env = os.environ.copy()
        env["HUTCH_CHANNEL_TOKEN"] = token
        started = time.perf_counter()
        self.process = subprocess.Popen(
            args, cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True
        )
        self._wait_listening(started)

    def _wait_listening(self, started: float) -> None:
        deadline = time.monotonic() + 120
        assert self.process.stdout is not None
        while time.monotonic() < deadline:
            line = self.process.stdout.readline()
            if not line:
                break
            self.lines.append(line.strip())
            if self._consume_listening(line, started):
                return
        self.process.kill()
        raise RuntimeError(f"daemon did not start: {self.lines}")

    def _consume_listening(self, line: str, started: float) -> bool:
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            return False
        if value.get("event") != "listening":
            return False
        self.port = int(value["port"])
        self.startup_ms = (time.perf_counter() - started) * 1000.0
        return True

    def shutdown(self) -> None:
        """Ask the daemon to stop, then terminate or kill it if needed."""
        try:
            request_json(self.port, self.token, "POST", "/v1/daemon/shutdown", 5)
        except Exception:
            pass
        try:
            self.process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self._terminate()

    def _terminate(self) -> None:
        self.process.terminate()
        try:
            self.process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait(timeout=3)


def _source_args(source: Path) -> list[str]:
    data = source.read_bytes()
    return [
        "--source", str(source), "--version", "perf-scripted-acp", "--commit", "local",
        "--size", str(len(data)), "--sha256", hashlib.sha256(data).hexdigest(),
    ]
