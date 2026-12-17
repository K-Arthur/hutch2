#!/usr/bin/env python3
"""Shared helpers for S2.2's scripted shell evidence.

The harness drives the real hutch-daemon probe, the real pinned ZeroClaw
binary, and the shell's headless/status/selftest entry points. No mocks are
used for daemon state; each check seeds the local stores it needs.
"""

from __future__ import annotations

import hashlib
import json
import os
import platform
import shutil
import signal
import subprocess
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
DESKTOP = ROOT / "clients" / "desktop"
EVIDENCE = DESKTOP / "design" / "evidence"
DAEMON = ROOT / "target" / "debug" / "hutch-daemon"
SHELL = ROOT / "target" / "debug" / "hutch-desktop"


def build() -> None:
    subprocess.run(
        ["cargo", "build", "-p", "hutch-daemon", "-p", "hutch-desktop"],
        cwd=ROOT,
        check=True,
    )


def binary_path(explicit: str | None = None) -> Path:
    if explicit:
        path = Path(explicit)
    elif os.environ.get("HUTCH_ZEROCLAW_BIN"):
        path = Path(os.environ["HUTCH_ZEROCLAW_BIN"])
    else:
        path = Path.home() / ".cargo" / "bin" / "zeroclaw"
    if not path.exists():
        raise SystemExit(f"pinned ZeroClaw binary not found: {path}")
    return path


def binary_meta(path: Path) -> dict:
    data = path.read_bytes()
    return {
        "path": str(path),
        "size": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
    }


def hardware() -> dict:
    cpu = "unknown"
    try:
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            if line.startswith("model name"):
                cpu = line.split(":", 1)[1].strip()
                break
    except OSError:
        pass
    memory = "unknown"
    try:
        for line in Path("/proc/meminfo").read_text().splitlines():
            if line.startswith("MemTotal:"):
                memory = line.split(":", 1)[1].strip()
                break
    except OSError:
        pass
    return {
        "platform": platform.platform(),
        "machine": platform.machine(),
        "cpu": cpu,
        "memory": memory,
        "session": os.environ.get("XDG_SESSION_TYPE", "unknown"),
    }


def read_state(app_data: str | Path) -> dict | None:
    path = Path(app_data) / "state" / "supervisor.json"
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (FileNotFoundError, json.JSONDecodeError):
        return None


def write_state(app_data: str | Path, state: dict) -> Path:
    path = Path(app_data) / "state" / "supervisor.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(state), encoding="utf-8")
    return path


def wait_state(app_data: str | Path, predicate, timeout: float = 30.0, label: str = "state") -> dict:
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        last = read_state(app_data)
        if last and predicate(last):
            return last
        time.sleep(0.05)
    raise RuntimeError(f"{label} not reached; last state: {last}")


def pid_alive(pid: int | None) -> bool:
    if not pid:
        return False
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True


def kill_pid(pid: int | None) -> None:
    if pid and pid_alive(pid):
        try:
            os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:
            pass


class Probe:
    """A real hutch-daemon probe process supervising the pinned ZeroClaw binary."""

    def __init__(self, app_data: str | Path, binary: Path, hold_ms: int = 60000, no_run: bool = True):
        self.app_data = Path(app_data)
        self.lines: list[str] = []
        self.ready_event: dict | None = None
        self.stopped_event: dict | None = None
        self.ready = threading.Event()
        self.stopped = threading.Event()
        env = os.environ.copy()
        env["HUTCH_APP_DATA"] = str(self.app_data)
        args = [
            str(DAEMON),
            "probe",
            "--source",
            str(binary),
            "--app-data",
            str(self.app_data),
            "--hold-ms",
            str(hold_ms),
            "--json",
        ]
        if no_run:
            args.append("--no-run")
        self.process = subprocess.Popen(
            args,
            cwd=ROOT,
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
        self.reader = threading.Thread(target=self._read, daemon=True)
        self.reader.start()

    def _read(self) -> None:
        assert self.process.stdout is not None
        for line in self.process.stdout:
            line = line.strip()
            if not line:
                continue
            self.lines.append(line)
            try:
                event = json.loads(line)
            except json.JSONDecodeError:
                continue
            if not isinstance(event, dict):
                continue
            if event.get("event") == "ready" and self.ready_event is None:
                self.ready_event = event
                self.ready.set()
            if event.get("event") == "stopped":
                self.stopped_event = event
                self.stopped.set()

    def wait_ready(self, timeout: float = 30.0) -> dict:
        if not self.ready.wait(timeout) or self.ready_event is None:
            raise RuntimeError(f"probe did not become ready; tail: {self.lines[-8:]}")
        return self.ready_event

    def wait_exit(self, timeout: float = 20.0) -> int:
        try:
            return self.process.wait(timeout=timeout)
        except subprocess.TimeoutExpired as error:
            raise RuntimeError("probe did not exit after its hold") from error

    def stop(self) -> None:
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=5)

    def pids(self) -> list[int]:
        values = set()
        state = read_state(self.app_data) or {}
        if state.get("pid"):
            values.add(state["pid"])
        if self.ready_event and self.ready_event.get("pid"):
            values.add(self.ready_event["pid"])
        return sorted(values)


def status(app_data: str | Path) -> dict:
    completed = subprocess.run(
        [str(SHELL), "--status-json", "--app-data", str(app_data)],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if completed.returncode != 0:
        raise RuntimeError(f"status failed: {completed.stderr.strip()}")
    return json.loads(completed.stdout.strip())


def ui_selftest(app_data: str | Path, name: str, expect: str | None = None, timeout: float = 90.0) -> dict:
    env = os.environ.copy()
    env["HUTCH_APP_DATA"] = str(app_data)
    env.setdefault("HUTCH_NO_DAEMON_SPAWN", "1")
    args = [str(SHELL), "--selftest", name, "--app-data", str(app_data)]
    if expect:
        args.extend(["--expect-daemon-state", expect])
    try:
        completed = subprocess.run(
            args,
            cwd=ROOT,
            env=env,
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
    except subprocess.TimeoutExpired as error:
        raise RuntimeError(f"selftest {name} timed out") from error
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
            f"selftest {name} produced no report; stdout tail: {completed.stdout[-1500:]} "
            f"stderr tail: {completed.stderr[-1500:]}"
        )
    report["exit_code"] = completed.returncode
    return report


def search_json(query: str, app_data: str | Path | None = None) -> dict:
    args = [str(SHELL), "--search-json", query]
    if app_data is not None:
        args.extend(["--app-data", str(app_data)])
    completed = subprocess.run(
        args,
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if completed.returncode != 0:
        raise RuntimeError(f"search failed: {completed.stderr.strip()}")
    return json.loads(completed.stdout.strip())


def cleanup(pids: list[int]) -> list[int]:
    for pid in pids:
        kill_pid(pid)
    deadline = time.monotonic() + 2.0
    while time.monotonic() < deadline:
        survivors = [pid for pid in pids if pid_alive(pid)]
        if not survivors:
            return []
        time.sleep(0.05)
    return [pid for pid in pids if pid_alive(pid)]


def write_evidence(name: str, payload: dict) -> Path:
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    path = EVIDENCE / name
    path.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    return path


def fresh_dir(prefix: str) -> Path:
    base = Path(os.environ.get("TMPDIR", "/tmp"))
    path = base / f"{prefix}-{os.getpid()}-{int(time.time() * 1000)}"
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True)
    return path
