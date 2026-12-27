"""Phase 0 ACP client: JSON-RPC over the child's stdio, with concurrent turns.

Responses are routed to waiters by id, `session/update` notifications are
kept per session, and `session/request_permission` is answered allow_once so
the spikes observe ZeroClaw's own jail rather than an approval denial.
"""

from __future__ import annotations

import json
import os
import subprocess
import threading
import time
import traceback
from pathlib import Path

TIMEOUT = 120.0


def child_env(config_dir: Path, extra: dict[str, str]) -> dict[str, str]:
    env = {k: v for k, v in os.environ.items() if not k.startswith("ZEROCLAW_")}
    env["ZEROCLAW_CONFIG_DIR"] = str(config_dir)
    env.update(extra)
    return env


def version(binary: Path) -> str:
    done = subprocess.run([str(binary), "--version"], capture_output=True, text=True, check=False)
    return done.stdout.strip()


def guarded(spike) -> dict:
    try:
        return spike()
    except Exception as error:  # report the failure instead of stopping the run
        return {"pass": False, "error": f"{type(error).__name__}: {error}",
                "trace": traceback.format_exc().splitlines()[-6:]}


class Client:
    def __init__(self, binary: Path, env: dict[str, str], out: Path) -> None:
        out.mkdir(parents=True, exist_ok=True)
        self.trace = (out / "trace.jsonl").open("w", encoding="utf-8")
        self.stderr = (out / "stderr.log").open("w", encoding="utf-8")
        self.lock = threading.Lock()
        self.cond = threading.Condition(self.lock)
        self.next_id = 0
        self.responses: dict[int, dict] = {}
        self.updates: dict[str, list[tuple[float, dict]]] = {}
        self.eof = False
        self.process = subprocess.Popen(
            [str(binary), "acp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=self.stderr, text=True, bufsize=1, env=env,
        )
        threading.Thread(target=self._read, daemon=True).start()

    def _log(self, direction: str, message: dict) -> None:
        self.trace.write(json.dumps({"t": time.monotonic(), "d": direction, "m": message}) + "\n")
        self.trace.flush()

    def _read(self) -> None:
        assert self.process.stdout is not None
        for line in self.process.stdout:
            line = line.strip()
            if not line:
                continue
            try:
                message = json.loads(line)
            except json.JSONDecodeError:
                continue
            with self.lock:
                self._log("in", message)
            self._dispatch(message)
        with self.cond:
            self.eof = True
            self.cond.notify_all()

    def _dispatch(self, message: dict) -> None:
        method = message.get("method")
        if method == "session/request_permission" and "id" in message:
            options = message.get("params", {}).get("options", [])
            chosen = next((o for o in options if o.get("kind") == "allow_once"), options[0] if options else {})
            self._write({"jsonrpc": "2.0", "id": message["id"],
                         "result": {"outcome": {"outcome": "selected", "optionId": chosen.get("optionId")}}})
            return
        with self.cond:
            if method == "session/update":
                session = message.get("params", {}).get("sessionId", "")
                self.updates.setdefault(session, []).append((time.monotonic(), message["params"]))
            elif "id" in message and method is None:
                self.responses[message["id"]] = message
            self.cond.notify_all()

    def _write(self, message: dict) -> None:
        with self.lock:
            self._log("out", message)
            assert self.process.stdin is not None
            self.process.stdin.write(json.dumps(message, separators=(",", ":")) + "\n")
            self.process.stdin.flush()

    def send(self, method: str, params: dict) -> int:
        with self.lock:
            self.next_id += 1
            request_id = self.next_id
        self._write({"jsonrpc": "2.0", "id": request_id, "method": method, "params": params})
        return request_id

    def notify(self, method: str, params: dict) -> None:
        self._write({"jsonrpc": "2.0", "method": method, "params": params})

    def wait(self, request_id: int, timeout: float = TIMEOUT) -> dict:
        deadline = time.monotonic() + timeout
        with self.cond:
            while request_id not in self.responses:
                remaining = deadline - time.monotonic()
                if self.eof or remaining <= 0:
                    raise TimeoutError(f"no response to request {request_id}")
                self.cond.wait(remaining)
            return self.responses.pop(request_id)

    def call(self, method: str, params: dict, timeout: float = TIMEOUT) -> dict:
        response = self.wait(self.send(method, params), timeout)
        if "error" in response:
            raise RuntimeError(f"{method}: {response['error']}")
        return response.get("result") or {}

    def initialize(self) -> dict:
        return self.call("initialize", {"protocolVersion": 1, "clientCapabilities": {}})

    def new_session(self, agent: str, cwd: Path) -> str:
        result = self.call("session/new", {"agentAlias": agent, "cwd": str(cwd), "mcpServers": []})
        return result["sessionId"]

    def close_session(self, session: str) -> None:
        self.call("session/close", {"sessionId": session})

    def load_session(self, session: str, cwd: Path) -> dict:
        request_id = self.send("session/load", {"sessionId": session, "cwd": str(cwd), "mcpServers": []})
        response = self.wait(request_id)
        with self.cond:
            replay = [params for _, params in self.updates.get(session, [])]
        kinds: dict[str, int] = {}
        markers: set[str] = set()
        for params in replay:
            update = params.get("update", {})
            kinds[update.get("sessionUpdate", "?")] = kinds.get(update.get("sessionUpdate", "?"), 0) + 1
            markers |= {k for k in list(params) + list(update) if k.startswith("_") or "replay" in k.lower()}
        return {"updates": len(replay), "kinds": kinds, "markers": sorted(markers),
                "error": response.get("error")}

    def prompt_async(self, session: str, text: str) -> dict:
        with self.cond:
            mark = len(self.updates.get(session, []))
        started = time.monotonic()
        request_id = self.send("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": text}]})
        return {"id": request_id, "session": session, "mark": mark, "started": started}

    def await_prompt(self, pending: dict, timeout: float = TIMEOUT) -> dict:
        response = self.wait(pending["id"], timeout)
        ended = time.monotonic()
        with self.cond:
            updates = self.updates.get(pending["session"], [])[pending["mark"]:]
        text = "".join(
            p.get("update", {}).get("content", {}).get("text", "")
            for _, p in updates
            if p.get("update", {}).get("sessionUpdate") == "agent_message_chunk"
        )
        times = [t for t, _ in updates] or [ended]
        return {"text": text.strip(), "stop_reason": (response.get("result") or {}).get("stopReason"),
                "error": response.get("error"), "ended": ended,
                "first_update": min(times), "last_update": max(times)}

    def prompt(self, session: str, text: str, timeout: float = TIMEOUT) -> dict:
        return self.await_prompt(self.prompt_async(session, text), timeout)

    def rss_kib(self) -> int:
        status = Path(f"/proc/{self.process.pid}/status").read_text()
        line = next(line for line in status.splitlines() if line.startswith("VmRSS:"))
        return int(line.split()[1])

    def close(self) -> int | None:
        try:
            if self.process.stdin:
                self.process.stdin.close()
        except BrokenPipeError:
            pass
        try:
            code = self.process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            self.process.kill()
            code = self.process.wait(timeout=5)
        self.trace.close()
        self.stderr.close()
        return code
