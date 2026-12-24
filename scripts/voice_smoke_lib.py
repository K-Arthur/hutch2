#!/usr/bin/env python3
"""Helpers for scripts/voice_smoke.py (HTTP, SSE collector, fixtures, RSS)."""
import hashlib
import http.client
import json
import os
import shutil
import socket
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOKEN = "voice-smoke-token-0123456789"


def http_json(port, method, path, body=None, timeout=10.0):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=timeout)
    headers = {"Authorization": f"Bearer {TOKEN}"}
    payload = None
    if body is not None:
        payload = json.dumps(body).encode("utf-8")
        headers["Content-Type"] = "application/json"
    started = time.perf_counter()
    conn.request(method, path, body=payload, headers=headers)
    response = conn.getresponse()
    data = response.read().decode("utf-8")
    elapsed_ms = (time.perf_counter() - started) * 1000.0
    conn.close()
    parsed = json.loads(data) if data else None
    return response.status, parsed, elapsed_ms


def wait_for(fn, timeout, interval=0.01):
    deadline = time.perf_counter() + timeout
    last = None
    while time.perf_counter() < deadline:
        last = fn()
        if last:
            return last
        time.sleep(interval)
    return last


class SseCollector(threading.Thread):
    def __init__(self, port, path):
        super().__init__(daemon=True)
        self.port = port
        self.path = path
        self.started = time.perf_counter()
        self.events = []
        self.stop = threading.Event()
        self.sock = None

    def run(self):
        try:
            self.sock = socket.create_connection(("127.0.0.1", self.port), timeout=5)
            request = (
                f"GET {self.path} HTTP/1.1\r\nHost: 127.0.0.1\r\n"
                f"Authorization: Bearer {TOKEN}\r\nConnection: close\r\n\r\n"
            )
            self.sock.sendall(request.encode("utf-8"))
            self.sock.settimeout(0.05)
            buffer = b""
            while not self.stop.is_set():
                try:
                    chunk = self.sock.recv(4096)
                except socket.timeout:
                    continue
                if not chunk:
                    break
                buffer += chunk
                while b"\n\n" in buffer:
                    block, buffer = buffer.split(b"\n\n", 1)
                    event = parse_sse_block(block.decode("utf-8", "replace"))
                    if event:
                        event["recv_ms"] = round((time.perf_counter() - self.started) * 1000.0, 2)
                        self.events.append(event)
        except OSError:
            pass
        finally:
            if self.sock is not None:
                try:
                    self.sock.close()
                except OSError:
                    pass

    def close(self):
        self.stop.set()
        if self.sock is not None:
            try:
                self.sock.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
        self.join(timeout=2)


def parse_sse_block(block):
    name = None
    data = None
    for line in block.replace("\r\n", "\n").split("\n"):
        if line.startswith("event: "):
            name = line[len("event: "):].strip()
        elif line.startswith("data: "):
            try:
                data = json.loads(line[len("data: "):].strip())
            except ValueError:
                data = None
    if name and data is not None:
        return {"event": name, "data": data}
    return None


def sha256_file(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 16), b""):
            digest.update(chunk)
    return digest.hexdigest()


def write_fixtures(app_data):
    workspace = app_data / "workspace"
    workspace.mkdir(parents=True, exist_ok=True)
    policy_dir = app_data / "policy"
    policy_dir.mkdir(parents=True, exist_ok=True)
    policy = {
        "policy_version": "1.1.0",
        "workspace": str(workspace),
        "park_ttl_seconds": 60,
        "barred_classes": ["sign"],
        "allowlists": {
            "paths": [{"id": "ws", "value": str(workspace), "auto_allow": False}],
            "commands": [
                {"id": "rm", "value": "rm", "auto_allow": False},
                {"id": "echo", "value": "echo", "auto_allow": False},
            ],
            "domains": [
                {"id": "loopback", "value": "127.0.0.1", "private": True, "auto_allow": False}
            ],
        },
        "caps": {},
        "profile_by_bot": {},
    }
    (policy_dir / "policy.json").write_text(json.dumps(policy), encoding="utf-8")
    voice_dir = app_data / "voice"
    voice_dir.mkdir(parents=True, exist_ok=True)
    (voice_dir / "test_config.json").write_text(
        json.dumps({"acp_turn_delay_ms": 2500}), encoding="utf-8"
    )
    acp_source = ROOT / "daemon/tests/voice_support/fake_voice_acp.py"
    acp_path = app_data / "fake_voice_acp.py"
    shutil.copy(acp_source, acp_path)
    acp_path.chmod(0o755)
    return acp_path


def child_rss_kb(parent_pid):
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            raw_cmdline = (entry / "cmdline").read_bytes().decode("utf-8", "replace")
            argv0 = raw_cmdline.split("\0")[0]
            status = (entry / "status").read_text(encoding="utf-8", errors="replace")
            ppid = None
            for line in status.splitlines():
                if line.startswith("PPid:"):
                    ppid = int(line.split()[1])
                    break
            if ppid == parent_pid and os.path.basename(argv0) in ("hutch-voice", "hutch-voice.exe"):
                for line in status.splitlines():
                    if line.startswith("VmRSS:"):
                        return int(line.split()[1])
        except (OSError, ValueError):
            continue
    return 0
