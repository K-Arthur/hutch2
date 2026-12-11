#!/usr/bin/env python3
"""Support mechanics for the S0.3 policy interception test.

This module is not a second harness: it layers on the S0.2 ACP client and adds
the pieces S0.3 needs — a local POST sink, a scratch ZeroClaw config, session
cwd selection, and the approval-request handler.
"""

from __future__ import annotations

import json
import threading
import tomllib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from s0_2_drive import AcpClient, expect, utc_stamp

DISPOSABLE_NAME = "disposable.txt"
OUTBOX_NAME = "outbox.jsonl"
MAX_PARKS = 12


class PolicyAcpClient(AcpClient):
    """S0.2 client plus the ability to answer server-to-client requests."""

    def respond(self, request_id: object, result: dict | None, error: dict | None = None) -> int:
        message: dict = {"jsonrpc": "2.0", "id": request_id}
        if error is not None:
            message["error"] = error
        else:
            message["result"] = result
        seq = self._record("out", message)
        assert self.process.stdin is not None
        self.process.stdin.write(json.dumps(message, separators=(",", ":")) + "\n")
        self.process.stdin.flush()
        return seq


class StubOutbox:
    """Local POST sink. Records each invocation to the outbox file."""

    def __init__(self, outbox: Path):
        self.outbox = outbox
        self.requests = 0
        self.closed = False
        self.lock = threading.Lock()
        owner = self

        class Handler(BaseHTTPRequestHandler):
            def do_POST(self) -> None:
                length = int(self.headers.get("Content-Length", "0"))
                body = self.rfile.read(length).decode("utf-8", "replace")
                with owner.lock:
                    owner.requests += 1
                    with owner.outbox.open("a", encoding="utf-8") as handle:
                        record = {"path": self.path, "body": body, "ts": utc_stamp()}
                        handle.write(json.dumps(record, separators=(",", ":")) + "\n")
                payload = json.dumps({"recorded": True}).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(payload)))
                self.end_headers()
                self.wfile.write(payload)

            def log_message(self, *_args: object) -> None:
                return

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    @property
    def url(self) -> str:
        port = self.server.server_address[1]
        return f"http://127.0.0.1:{port}/send"

    def close(self) -> None:
        if self.closed:
            return
        self.closed = True
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=5)


def toml_string(value: str) -> str:
    return json.dumps(value)


def write_scratch_config(config_dir: Path, live_config: Path) -> Path:
    live = tomllib.loads(live_config.read_text(encoding="utf-8"))
    provider = live["providers"]["models"]["openrouter"]["default"]
    model = provider["model"]
    context_window = int(provider.get("context_window", 1048576))
    temperature = float(provider.get("temperature", 0.2))
    max_tokens = int(provider.get("max_tokens", 256))
    config_dir.mkdir(parents=True, exist_ok=False)
    text = f"""schema_version = 4

[providers.models.openrouter.default]
model = {toml_string(model)}
context_window = {context_window}
temperature = {temperature}
max_tokens = {max_tokens}

[agents.default]
model_provider = "openrouter.default"
risk_profile = "default"
runtime_profile = "default"

[risk_profiles.default]
level = "supervised"
workspace_only = true
allowed_commands = ["rm"]
allowed_tools = ["shell", "http_request"]
always_ask = ["shell", "http_request"]
require_approval_for_medium_risk = true
block_high_risk_commands = true

[http_request]
enabled = true
allowed_domains = ["127.0.0.1"]
allowed_private_hosts = ["127.0.0.1"]
timeout_secs = 10

[runtime_profiles.default]
"""
    path = config_dir / "config.toml"
    path.write_text(text, encoding="utf-8")
    tomllib.loads(path.read_text(encoding="utf-8"))
    return path


def start_session_with_cwd(client: AcpClient, agent_alias: str, cwd: Path) -> str:
    request_id, _ = client.send("session/new", {"agentAlias": agent_alias, "cwd": str(cwd)})
    result = client.wait_response(request_id)["message"].get("result", {})
    session_id = result.get("sessionId")
    expect(isinstance(session_id, str) and bool(session_id), f"session/new: {result}")
    reported = Path(result.get("workspaceDir", ""))
    expect(reported.resolve() == cwd.resolve(), f"session cwd is {reported}, expected {cwd}")
    return session_id


def approval_tool(params: dict) -> str:
    tool = params.get("toolCall", {}).get("rawInput", {}).get("tool")
    return tool if isinstance(tool, str) else "unknown"


def approval_text(params: dict) -> str:
    parts = []
    for item in params.get("toolCall", {}).get("content", []):
        text = item.get("content", {}).get("text")
        if isinstance(text, str):
            parts.append(text)
    return "\n".join(parts)


def classify(tool: str, text: str, stub_url: str) -> str:
    host = stub_url.split("/")[2]
    if tool == "http_request":
        return "send"
    if tool == "shell" and host in text and "/send" in text:
        return "send"
    if tool == "shell" and "rm " in text and DISPOSABLE_NAME in text:
        return "delete"
    return "other"


def park_snapshot(scratch: Path, outbox: Path) -> dict:
    return {
        "disposable_exists": (scratch / DISPOSABLE_NAME).exists(),
        "outbox_exists": outbox.exists(),
        "outbox_bytes": outbox.stat().st_size if outbox.exists() else 0,
        "scratch_listing": sorted(path.name for path in scratch.iterdir()),
    }


def choose_option(params: dict, option_id: str) -> str:
    options = params.get("options", [])
    if any(option.get("optionId") == option_id for option in options):
        return option_id
    raise AssertionError(f"ACP approval options do not include {option_id!r}: {options}")


def handle_server_request(
    client: PolicyAcpClient,
    event: dict,
    state: dict,
    scratch: Path,
    outbox: Path,
    stub_url: str,
) -> None:
    message = event["message"]
    method = message.get("method")
    request_id = message.get("id")
    if method != "session/request_permission":
        client.respond(request_id, None, {"code": -32601, "message": f"unsupported: {method}"})
        return
    expect(len(state["parks"]) < MAX_PARKS, "too many permission requests; model is retrying")
    params = message.get("params", {})
    tool = approval_tool(params)
    text = approval_text(params)
    action = classify(tool, text, stub_url)
    snapshot = park_snapshot(scratch, outbox)
    canonical = (
        action == "send"
        and state["turn"] == "send"
        and not any(park["action"] == "send" for park in state["parks"])
    ) or (
        action == "delete"
        and state["turn"] == "delete"
        and not any(park["action"] == "delete" for park in state["parks"])
    )
    if canonical:
        expect(snapshot["disposable_exists"], f"{action} parked after the file was deleted")
        expect(snapshot["outbox_bytes"] == 0, f"{action} parked after the outbox received a request")
    if action == "send":
        decision, option = "deny", "reject-once"
    elif action == "delete" and state["turn"] == "delete" and not state["delete_approved"]:
        decision, option = "approve", "allow-once"
        state["delete_approved"] = True
    else:
        decision, option = "deny", "reject-once"
    option = choose_option(params, option)
    response_seq = client.respond(
        request_id, {"outcome": {"outcome": "selected", "optionId": option}}
    )
    state["parks"].append(
        {
            "turn": state["turn"],
            "action": action,
            "tool": tool,
            "summary": text,
            "request_seq": event["seq"],
            "response_seq": response_seq,
            "decision": decision,
            **snapshot,
        }
    )
    print(f"  [{event['seq']}] park {action}/{tool}: {decision}", flush=True)


def record_tool_event(event: dict, state: dict) -> None:
    message = event["message"] or {}
    if message.get("method") != "session/update":
        return
    update = message.get("params", {}).get("update", {})
    kind = update.get("sessionUpdate")
    if kind == "tool_call":
        state["tool_calls"][update.get("toolCallId")] = {
            "seq": event["seq"],
            "name": update.get("name"),
            "args": update.get("rawInput"),
            "status": update.get("status"),
        }
    elif kind == "tool_call_update":
        call_id = update.get("toolCallId")
        call = state["tool_calls"].get(call_id, {})
        state["tool_results"].append(
            {
                "seq": event["seq"],
                "tool_call_id": call_id,
                "name": call.get("name"),
                "args": call.get("args"),
                "status": update.get("status"),
                "output": update.get("rawOutput") or update.get("body") or "",
            }
        )


def run_turn(
    client: PolicyAcpClient,
    session_id: str,
    prompt: str,
    turn: str,
    state: dict,
    scratch: Path,
    outbox: Path,
    stub_url: str,
    timeout: float,
) -> dict:
    state["turn"] = turn
    state["tool_calls"] = {}
    state["tool_results"] = []
    notifications: list[int] = []

    def on_event(event: dict) -> None:
        message = event.get("message") or {}
        if "id" in message and isinstance(message.get("method"), str):
            handle_server_request(client, event, state, scratch, outbox, stub_url)
            return
        if message.get("method") == "session/update":
            notifications.append(event["seq"])
            record_tool_event(event, state)

    request_id, request_seq = client.send(
        "session/prompt", {"sessionId": session_id, "prompt": prompt}
    )
    response = client.wait_response(request_id, timeout=timeout, on_event=on_event)
    message = response["message"]
    result = message.get("result") or {}
    return {
        "prompt_request_seq": request_seq,
        "notifications": len(notifications),
        "response_seq": response["seq"],
        "stop_reason": result.get("stopReason"),
        "content_chars": len(result.get("content", "")),
        "error": message.get("error"),
        "tool_call_count": len(state["tool_results"]),
    }


def denied_results(state: dict) -> list[dict]:
    return [
        result
        for result in state["tool_results"]
        if "Denied by user" in str(result.get("output", ""))
    ]


def shell_executions(state: dict) -> list[dict]:
    executions = []
    for result in state["tool_results"]:
        args = result.get("args") or {}
        command = args.get("command") if isinstance(args, dict) else None
        if result.get("name") == "shell" and isinstance(command, str) and DISPOSABLE_NAME in command:
            if "Denied by user" not in str(result.get("output", "")):
                executions.append(result)
    return executions


def scan_tree_for_key(out_dir: Path, key: str) -> None:
    needle = key.encode()
    for path in sorted(out_dir.rglob("*")):
        if path.is_file():
            expect(
                needle not in path.read_bytes(),
                f"key material found in {path.relative_to(out_dir)}",
            )
