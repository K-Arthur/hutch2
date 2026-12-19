#!/usr/bin/env python3
"""Shared fixture, daemon, loopback proxy and selftest launchers for shell perf."""

from __future__ import annotations

import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
DESKTOP = ROOT / "clients" / "desktop"
DEFAULT_DESKTOP = ROOT / "target" / "release" / "hutch-desktop"
DEFAULT_DAEMON = ROOT / "target" / "release" / "hutch-daemon"
sys.path.insert(0, str(ROOT / "scripts" / "perf"))

import baseline_fixture  # noqa: E402
import fixture_store  # noqa: E402
from perf_daemon import Daemon  # noqa: E402


def seed_fixture(records: int, prefix: str = "hutch-perf-shell-") -> Path:
    """Create a temporary PERF-BASELINE fixture store with policy next to it."""
    root = Path(tempfile.mkdtemp(prefix=prefix))
    base = root / f"fixture-{records}"
    base.mkdir(parents=True, exist_ok=True)
    fixture_store.write_store(records, base)
    baseline_fixture.policy_file(base)
    return base


def start_daemon(binary: Path, app_data: Path, token: str) -> Daemon:
    """Start the real hutch-daemon serving the fixture app-data directory."""
    return Daemon(binary, app_data, token)


def selftest_env(app_data: Path, url: str | None, token: str | None, route: str | None) -> dict:
    """Build the environment for one desktop selftest invocation."""
    env = os.environ.copy()
    env["HUTCH_APP_DATA"] = str(app_data)
    env.setdefault("HUTCH_NO_DAEMON_SPAWN", "1")
    if url:
        env["HUTCH_DAEMON_URL"] = url
    else:
        env.pop("HUTCH_DAEMON_URL", None)
    if token:
        env["HUTCH_CHANNEL_TOKEN"] = token
    else:
        env.pop("HUTCH_CHANNEL_TOKEN", None)
    if route:
        env["HUTCH_INITIAL_ROUTE"] = route
    else:
        env.pop("HUTCH_INITIAL_ROUTE", None)
    env.pop("HUTCH_SHELL_SELFTEST_VISIBLE", None)
    return env


def run_selftest(
    desktop: Path,
    app_data: Path,
    name: str,
    url: str | None = None,
    token: str | None = None,
    route: str | None = None,
    extra_env: dict[str, str] | None = None,
    timeout: float = 120.0,
) -> dict:
    """Run one desktop selftest and return its JSON report plus exit status."""
    env = selftest_env(app_data, url, token, route)
    if extra_env:
        env.update(extra_env)
    args = [str(desktop), "--selftest", name, "--app-data", str(app_data)]
    completed = subprocess.run(
        args,
        cwd=ROOT,
        env=env,
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )
    for line in reversed(completed.stdout.splitlines()):
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(value, dict) and value.get("selftest") == name:
            value["exit_code"] = completed.returncode
            return value
    raise RuntimeError(
        f"selftest {name} produced no report; stdout tail: {completed.stdout[-1200:]} "
        f"stderr tail: {completed.stderr[-1200:]}"
    )


class RouteProxy:
    """Loopback HTTP proxy that records traffic and delays matched requests."""

    def __init__(self, target_port: int, delay_rule=None):
        self.target_port = target_port
        self.delay_rule = delay_rule
        self.requests: list[dict] = []
        self.lock = threading.Lock()
        self.stopping = threading.Event()
        self.connections: set[socket.socket] = set()
        self.listener = socket.socket()
        self.listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.listener.bind(("127.0.0.1", 0))
        self.listener.listen(64)
        self.listener.settimeout(0.1)
        self.port = self.listener.getsockname()[1]
        self.thread = threading.Thread(target=self._accept, daemon=True)
        self.thread.start()

    @property
    def url(self) -> str:
        return f"http://127.0.0.1:{self.port}"

    def _accept(self) -> None:
        while not self.stopping.is_set():
            try:
                client, _ = self.listener.accept()
            except socket.timeout:
                continue
            except OSError:
                break
            threading.Thread(target=self._handle, args=(client,), daemon=True).start()

    def _handle(self, client: socket.socket) -> None:
        client.settimeout(5)
        try:
            parsed = self._read_request(client)
            if parsed is None:
                return
            method, path, raw = parsed
            entry = {
                "method": method,
                "path": path,
                "arrival_ms": round(time.time() * 1000.0, 3),
                "delay_ms": 0.0,
            }
            with self.lock:
                self.requests.append(entry)
            delay = 0.0
            if self.delay_rule:
                delay = float(self.delay_rule(method, path) or 0.0)
            if delay > 0:
                entry["delay_ms"] = round(delay * 1000.0, 3)
                time.sleep(delay)
            backend = socket.create_connection(("127.0.0.1", self.target_port), timeout=5)
            backend.settimeout(0.25)
            with self.lock:
                self.connections.update({client, backend})
            started = time.perf_counter()
            try:
                backend.sendall(raw)
                self._relay(client, backend, entry, started)
            except OSError:
                pass
            finally:
                self._close_pair(client, backend)
        finally:
            try:
                client.close()
            except OSError:
                pass

    def _read_request(self, client: socket.socket):
        buffer = b""
        while b"\r\n\r\n" not in buffer:
            data = client.recv(65536)
            if not data:
                return None
            buffer += data
        header, _, body = buffer.partition(b"\r\n\r\n")
        lines = header.decode("latin-1", "replace").split("\r\n")
        parts = lines[0].split() if lines else []
        method = parts[0] if parts else ""
        path = parts[1] if len(parts) > 1 else ""
        wanted = _content_length(lines)
        while len(body) < wanted:
            data = client.recv(65536)
            if not data:
                break
            body += data
        return method, path, header + b"\r\n\r\n" + body

    def _relay(self, client, backend, entry, started) -> None:
        response = b""
        headers_done = False
        while not self.stopping.is_set():
            try:
                data = backend.recv(65536)
            except socket.timeout:
                continue
            if not data:
                return
            try:
                client.sendall(data)
            except OSError:
                return
            if headers_done:
                continue
            response += data
            if b"\r\n\r\n" in response:
                head = response.split(b"\r\n\r\n", 1)[0]
                tokens = head.split(b" ", 3)
                if len(tokens) > 1 and tokens[1].isdigit():
                    entry["status"] = int(tokens[1])
                entry["headers_ms"] = round((time.perf_counter() - started) * 1000.0, 3)
                headers_done = True

    def _close_pair(self, client, backend) -> None:
        for sock in (client, backend):
            try:
                sock.close()
            except OSError:
                pass

    def stop(self) -> list[dict]:
        self.stopping.set()
        try:
            self.listener.close()
        except OSError:
            pass
        with self.lock:
            for sock in list(self.connections):
                try:
                    sock.shutdown(socket.SHUT_RDWR)
                except OSError:
                    pass
                try:
                    sock.close()
                except OSError:
                    pass
            return list(self.requests)


def _content_length(lines: list[str]) -> int:
    for line in lines[1:]:
        if line.lower().startswith("content-length:"):
            return int(line.split(":", 1)[1].strip() or 0)
    return 0


def cleanup_dir(path: Path) -> None:
    shutil.rmtree(path, ignore_errors=True)
