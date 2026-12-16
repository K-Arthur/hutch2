#!/usr/bin/env python3
"""Support for the T2 live proof: real daemon, scripted ACP, policy, store reads."""
from __future__ import annotations

import hashlib
import json
import os
import shutil
import signal
import subprocess
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
DAEMON = ROOT / "target" / "debug" / "hutch-daemon"
TUI = ROOT / "target" / "debug" / "hutch-tui"

SCRIPT = r'''#!/usr/bin/env python3
import json
import sys

if "--version" in sys.argv:
    print("t2-scripted-acp")
    sys.exit(0)

def emit(value):
    print(json.dumps(value), flush=True)

session = None
count = 0
pending = None

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        message = json.loads(line)
    except json.JSONDecodeError:
        continue
    method = message.get("method")
    request_id = message.get("id")
    if method == "initialize":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"agentCapabilities": {}}})
    elif method == "session/new":
        count += 1
        session = "sess-%d" % count
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
    elif method == "session/prompt":
        count += 1
        sid = message.get("params", {}).get("sessionId", session)
        text = message.get("params", {}).get("prompt", "")
        if "T2_DELETE" in text:
            tool, raw = "shell", {"tool": "shell", "command": "rm -f disposable.txt"}
            summary = "approved: false, command: rm -f disposable.txt"
        elif "T2_SEND" in text:
            tool, raw = "http_request", {"tool": "http_request", "url": "http://127.0.0.1:8080/send", "method": "POST"}
            summary = "method: POST, url: http://127.0.0.1:8080/send"
        else:
            name = "notes-one.txt" if "T2_WRITE_ONE" in text else (
                "notes-class.txt" if "T2_WRITE_CLASS" in text else (
                    "notes-rule.txt" if "T2_WRITE_RULE" in text else "notes-after-revoke.txt"))
            tool, raw = "write_file", {"tool": "write_file", "path": name}
            summary = "path: " + name
        call_id = "call-%d" % count
        perm_id = "perm-%d" % count
        pending = {"sid": sid, "prompt_id": request_id, "perm_id": perm_id,
                   "call_id": call_id, "tool": tool}
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": sid, "update": {"sessionUpdate": "tool_call",
            "toolCallId": call_id, "name": tool, "title": "Action",
            "rawInput": raw, "status": "pending", "kind": "execute",
            "content": [{"type": "content", "content": {"type": "text", "text": summary}}]}}})
        emit({"jsonrpc": "2.0", "id": perm_id, "method": "session/request_permission",
              "params": {"sessionId": sid,
              "options": [{"optionId": "allow-once"}, {"optionId": "allow-always"},
                          {"optionId": "reject-once"}],
              "toolCall": {"toolCallId": "approval-%d" % count, "name": tool,
              "title": "Action", "kind": "execute", "status": "pending",
              "rawInput": raw,
              "content": [{"type": "content", "content": {"type": "text", "text": summary}}]}}})
    elif method is None and pending and request_id == pending["perm_id"]:
        outcome = (message.get("result") or {}).get("outcome", {}).get("optionId")
        allowed = outcome in ("allow-once", "allow-always")
        status = "completed" if allowed else "failed"
        output = "ok" if allowed else "Denied by user"
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": pending["sid"], "update": {"sessionUpdate": "tool_call_update",
            "toolCallId": pending["call_id"], "status": status,
            "name": pending["tool"], "rawOutput": output}}})
        emit({"jsonrpc": "2.0", "id": pending["prompt_id"], "result": {
            "sessionId": pending["sid"], "stopReason": "end_turn", "content": "done"}})
        pending = None
    elif method == "session/cancel":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
'''


def build() -> None:
    subprocess.run(
        ["cargo", "build", "-p", "hutch-daemon", "-p", "hutch-tui"],
        cwd=ROOT,
        check=True,
    )


def fresh_dir(prefix: str) -> Path:
    path = Path(os.environ.get("TMPDIR", "/tmp")) / (
        f"{prefix}-{os.getpid()}-{int(time.time() * 1000)}"
    )
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True)
    return path


def write_policy(app_data: Path, workspace: Path) -> Path:
    workspace.mkdir(parents=True, exist_ok=True)
    directory = app_data / "policy"
    directory.mkdir(parents=True, exist_ok=True)
    document = {
        "policy_version": "1.1.0",
        "workspace": str(workspace),
        "park_ttl_seconds": 120,
        "barred_classes": ["sign"],
        "allowlists": {
            "paths": [{"id": "ws", "value": str(workspace), "auto_allow": False}],
            "commands": [{"id": "rm", "value": "rm", "auto_allow": False}],
            "domains": [
                {
                    "id": "loopback",
                    "value": "127.0.0.1",
                    "private": True,
                    "include_subdomains": False,
                    "auto_allow": False,
                }
            ],
        },
        "caps": {},
        "profile_by_bot": {},
    }
    path = directory / "policy.json"
    path.write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")
    return path


def write_source(directory: Path) -> Path:
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / "scripted-acp"
    path.write_text(SCRIPT, encoding="utf-8")
    path.chmod(0o755)
    return path


class Serve:
    def __init__(self, app_data: Path, source: Path):
        self.app_data = app_data
        self.token = f"hutch-t2-{os.getpid()}-{int(time.time() * 1000)}"
        self.lines: list[str] = []
        env = os.environ.copy()
        env["HUTCH_CHANNEL_TOKEN"] = self.token
        data = source.read_bytes()
        args = [
            str(DAEMON),
            "serve",
            "--app-data",
            str(app_data),
            "--source",
            str(source),
            "--port",
            "0",
            "--version",
            "t2-scripted-acp",
            "--commit",
            "local",
            "--size",
            str(len(data)),
            "--sha256",
            hashlib.sha256(data).hexdigest(),
        ]
        self.process = subprocess.Popen(
            args,
            cwd=ROOT,
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
        )
        assert self.process.stdout is not None
        deadline = time.monotonic() + 15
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
        raise RuntimeError(f"daemon service did not start: {self.lines}")

    def request(self, method: str, path: str, body: object | None = None) -> tuple[int, object]:
        data = json.dumps(body).encode() if body is not None else None
        request = urllib.request.Request(
            f"http://127.0.0.1:{self.port}{path}",
            data=data,
            headers={
                "Authorization": f"Bearer {self.token}",
                "Content-Type": "application/json",
                "Idempotency-Key": f"t2-proof-{int(time.time() * 1000)}",
            },
            method=method,
        )
        try:
            with urllib.request.urlopen(request, timeout=40) as response:
                return response.status, json.load(response)
        except urllib.error.HTTPError as error:
            return error.code, json.loads(error.read().decode() or "{}")

    def status(self) -> dict:
        status, value = self.request("GET", "/v1/daemon/status")
        if status != 200:
            raise RuntimeError(f"status failed: {status} {value}")
        return value

    def start_engine(self) -> None:
        status, value = self.request("POST", "/v1/daemon/start", {})
        if status not in {200, 409}:
            raise RuntimeError(f"start failed: {status} {value}")
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            if self.status().get("state") == "running":
                return
            time.sleep(0.1)
        raise RuntimeError(f"engine did not become ready: {self.status()}")

    def pids(self) -> list[int]:
        values = {self.process.pid}
        pid = self.status().get("pid")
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


def daemon_json(*args: str) -> object:
    completed = subprocess.run(
        [str(DAEMON), *args, "--json"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=True,
    )
    return json.loads(completed.stdout)


def run_detail(app_data: Path, run_id: str) -> dict:
    return daemon_json(
        "run",
        "--run-id",
        run_id,
        "--app-data",
        str(app_data),
    )


def runs(app_data: Path) -> list[dict]:
    value = daemon_json("runs", "--app-data", str(app_data), "--limit", "200")
    return value if isinstance(value, list) else []


def rollups(app_data: Path) -> object:
    return daemon_json("rollups", "--app-data", str(app_data))


def events(detail: dict, kind: str) -> list[dict]:
    return [event for event in detail.get("events") or [] if event.get("type") == kind]


def receipt_events(detail: dict) -> list[dict]:
    values = []
    for event in detail.get("events") or []:
        if event.get("type") in {"tool.executed", "receipt.stored"}:
            receipt = (event.get("payload") or {}).get("receipt") or {}
            if receipt:
                values.append((event, receipt))
    return values


def executables_alive(pids: list[int]) -> list[int]:
    alive = []
    for pid in pids:
        try:
            os.kill(pid, 0)
            alive.append(pid)
        except OSError:
            continue
    return alive


def stop_pids(pids: list[int]) -> None:
    for pid in pids:
        try:
            os.kill(pid, signal.SIGTERM)
        except OSError:
            continue
    time.sleep(0.2)
    for pid in pids:
        try:
            os.kill(pid, signal.SIGKILL)
        except OSError:
            continue
