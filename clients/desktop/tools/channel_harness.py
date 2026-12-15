#!/usr/bin/env python3
"""Shared helpers for the S2.3 live-channel evidence.

The service is the real hutch-daemon `serve` process over the real pinned
ZeroClaw binary. The provider key is read from the OS keychain and exists only
in the service process environment; it is never printed, passed as an argument,
or written to evidence.
"""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import signal
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

from shell_harness import (
    ROOT,
    SHELL,
    cleanup,
    hardware,
    pid_alive,
    write_evidence,
)

DAEMON = ROOT / "target" / "debug" / "hutch-daemon"
BINARY = Path.home() / ".cargo" / "bin" / "zeroclaw"
FIXTURE = ROOT / "daemon" / "tests" / "fixtures" / "s0.4"


def build() -> None:
    subprocess.run(
        ["cargo", "build", "-p", "hutch-daemon", "-p", "hutch-desktop"],
        cwd=ROOT,
        check=True,
    )


def provider_key() -> str:
    try:
        key = subprocess.check_output(
            ["secret-tool", "lookup", "service", "hutch-s0.1", "provider", "openrouter"],
            text=True,
            stderr=subprocess.DEVNULL,
        ).strip()
    except (OSError, subprocess.CalledProcessError):
        key = ""
    if not key:
        raise SystemExit(
            "the OpenRouter key is not in the OS keychain (service=hutch-s0.1); "
            "the live run evidence needs it"
        )
    return key


def fresh_dir(prefix: str) -> Path:
    path = Path(os.environ.get("TMPDIR", "/tmp")) / f"{prefix}-{os.getpid()}-{int(time.time() * 1000)}"
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True)
    return path


def replay(app_data: Path) -> None:
    subprocess.run(
        [
            str(DAEMON),
            "replay",
            "--fixture",
            str(FIXTURE),
            "--app-data",
            str(app_data),
            "--json",
        ],
        cwd=ROOT,
        check=True,
        stdout=subprocess.DEVNULL,
    )


def run_with_tools(app_data: Path) -> str:
    completed = subprocess.run(
        [str(DAEMON), "runs", "--app-data", str(app_data), "--json"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=True,
    )
    runs = json.loads(completed.stdout)
    for run in runs:
        detail = subprocess.run(
            [str(DAEMON), "run", "--run-id", run["id"], "--app-data", str(app_data), "--json"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=True,
        )
        parsed = json.loads(detail.stdout)
        if parsed.get("tool_calls"):
            return run["id"]
    raise SystemExit("the replayed S0.4 store has no run with a tool call")


class Serve:
    def __init__(
        self,
        app_data: Path,
        require_key: bool = True,
        config_dir: Path | None = None,
        extra_env: dict[str, str] | None = None,
        source: Path | None = None,
    ):
        self.app_data = app_data
        self.token = f"hutch-s23-{os.getpid()}-{int(time.time() * 1000)}"
        self.lines: list[str] = []
        env = os.environ.copy()
        env["HUTCH_CHANNEL_TOKEN"] = self.token
        if extra_env:
            env.update(extra_env)
        if require_key:
            env["ZEROCLAW_providers__models__openrouter__default__api_key"] = provider_key()
        chosen = source or BINARY
        args = [
            str(DAEMON),
            "serve",
            "--app-data",
            str(app_data),
            "--source",
            str(chosen),
            "--port",
            "0",
        ]
        if source is not None and source != BINARY:
            data = source.read_bytes()
            args.extend(
                [
                    "--version",
                    "s2.4-scripted-acp",
                    "--commit",
                    "local",
                    "--size",
                    str(len(data)),
                    "--sha256",
                    hashlib.sha256(data).hexdigest(),
                ]
            )
        if config_dir is not None:
            args.extend(["--config-dir", str(config_dir)])
        self.process = subprocess.Popen(
            args,
            cwd=ROOT,
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
        )
        assert self.process.stdout is not None
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            line = self.process.stdout.readline()
            if not line:
                break
            self.lines.append(line.strip())
            try:
                value = json.loads(line)
            except json.JSONDecodeError:
                continue
            if value.get("event") == "listening":
                self.port = int(value["port"])
                return
        self.process.kill()
        raise SystemExit(f"the daemon service did not start: {self.lines}")

    def request(self, method: str, path: str, body: dict | None = None) -> tuple[int, dict]:
        data = json.dumps(body).encode() if body is not None else None
        request = urllib.request.Request(
            f"http://127.0.0.1:{self.port}{path}",
            data=data,
            headers={
                "Authorization": f"Bearer {self.token}",
                "Content-Type": "application/json",
                "Idempotency-Key": f"evidence-{int(time.time() * 1000)}",
            },
            method=method,
        )
        try:
            with urllib.request.urlopen(request, timeout=40) as response:
                return response.status, json.load(response)
        except urllib.error.HTTPError as error:
            payload = json.loads(error.read().decode() or "{}")
            return error.code, payload

    def status(self) -> dict:
        status, value = self.request("GET", "/v1/daemon/status")
        if status != 200:
            raise RuntimeError(f"status failed: {status} {value}")
        return value

    def start_engine(self) -> dict:
        status, value = self.request("POST", "/v1/daemon/start", {})
        if status not in {200, 409}:
            raise RuntimeError(f"start failed: {status} {value}")
        return self.status()

    def stop_engine(self) -> dict:
        status, value = self.request("POST", "/v1/daemon/stop", {})
        if status != 200:
            raise RuntimeError(f"stop failed: {status} {value}")
        return value

    def create_run(self, prompt: str) -> dict:
        status, value = self.request("POST", "/v1/runs", {"prompt": prompt, "bot_id": "test"})
        if status != 201:
            raise RuntimeError(f"create run failed: {status} {value}")
        return value

    def detail(self, run_id: str) -> dict:
        status, value = self.request("GET", f"/v1/runs/{run_id}/detail")
        if status != 200:
            raise RuntimeError(f"detail failed: {status} {value}")
        return value

    def wait_state(self, run_id: str, states: set[str], timeout: float = 30) -> dict:
        deadline = time.monotonic() + timeout
        last = None
        while time.monotonic() < deadline:
            last = self.detail(run_id)
            if last["run"]["state"] in states:
                return last
            time.sleep(0.1)
        raise RuntimeError(f"run {run_id} did not reach {states}; last {last}")

    def wait_engine(self, state: str, timeout: float = 30) -> dict:
        deadline = time.monotonic() + timeout
        last = None
        while time.monotonic() < deadline:
            last = self.status()
            if last["state"] == state:
                return last
            time.sleep(0.1)
        raise RuntimeError(f"engine did not reach {state}; last {last}")

    def pid(self) -> int | None:
        return self.status().get("pid")

    def pids(self) -> list[int]:
        values = {self.process.pid}
        pid = self.pid()
        if pid:
            values.add(int(pid))
        return sorted(values)

    def shutdown(self) -> None:
        try:
            self.request("POST", "/v1/daemon/shutdown", {})
        except Exception:
            pass
        try:
            self.process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=5)


def run_selftest(
    service: Serve,
    app_data: Path,
    name: str,
    run_id: str | None = None,
    timeout: float = 180,
    extra_env: dict[str, str] | None = None,
) -> dict:
    env = os.environ.copy()
    env["HUTCH_APP_DATA"] = str(app_data)
    env["HUTCH_DAEMON_URL"] = f"http://127.0.0.1:{service.port}"
    env["HUTCH_CHANNEL_TOKEN"] = service.token
    env.setdefault("HUTCH_NO_DAEMON_SPAWN", "1")
    if extra_env:
        env.update(extra_env)
    if run_id:
        env["HUTCH_SELFTEST_RUN_ID"] = run_id
    else:
        env.pop("HUTCH_SELFTEST_RUN_ID", None)
    args = [str(SHELL), "--selftest", name, "--app-data", str(app_data)]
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
    for line in reversed(completed.stdout.splitlines()):
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(value, dict) and value.get("selftest") == name:
            value["exit_code"] = completed.returncode
            return value
    raise RuntimeError(
        f"selftest {name} produced no report; stdout tail: {completed.stdout[-1500:]} "
        f"stderr tail: {completed.stderr[-1500:]}"
    )


def kill_pid(pid: int | None) -> None:
    if pid and pid_alive(pid):
        try:
            os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:
            pass


def survivors(pids: list[int]) -> list[int]:
    return [pid for pid in cleanup(pids) if pid_alive(pid)]


def evidence(name: str, payload: dict) -> Path:
    return write_evidence(name, payload)


def base_evidence() -> dict:
    return {
        "date": time.strftime("%Y-%m-%d %H:%M:%S %z"),
        "hardware": hardware(),
        "binary": str(BINARY),
        "python": sys.version.split()[0],
    }


def fail(message: str) -> None:
    print(message, file=sys.stderr)
    raise SystemExit(1)
