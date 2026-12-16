#!/usr/bin/env python3
"""Fixtures and mock upstream for the S2.11 private chat checks."""

from __future__ import annotations

import json
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

PROMPT = "S211_PRIVATE private salary question"
STREAM_ONE = "S211-PRIVATE stream one"
STREAM_TWO = "S211-PRIVATE stream two"
REPLY = "S211-PRIVATE-REPLY"
APPROVAL_TARGET = "private-secret.txt"


class MockUpstream:
    """A fixture OpenAI-compatible endpoint for the daemon's provider proxy."""

    def __init__(self) -> None:
        self.calls: list[dict] = []
        outer = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_args) -> None:
                pass

            def do_POST(self) -> None:
                length = int(self.headers.get("Content-Length", "0"))
                raw = self.rfile.read(length).decode("utf-8") if length else ""
                outer.calls.append({"path": self.path, "body": raw})
                body = json.dumps({
                    "id": "chatcmpl-s211",
                    "object": "chat.completion",
                    "model": "proof-model",
                    "choices": [{
                        "index": 0,
                        "message": {"role": "assistant", "content": "private mock answer"},
                        "finish_reason": "stop",
                    }],
                    "usage": {"prompt_tokens": 100, "completion_tokens": 50,
                              "total_tokens": 150},
                }).encode("utf-8")
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    @property
    def base_url(self) -> str:
        host, port = self.server.server_address
        return f"http://{host}:{port}"

    def close(self) -> None:
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=2)


def model_json(model_id: str, tier: str, local: bool) -> dict:
    live = "2026-12-15T00:00:00.000Z"
    return {
        "id": model_id,
        "display_name": model_id,
        "metadata_source": "live",
        "fetched_at": live,
        "context_length": 128000,
        "max_output_tokens": 8192,
        "tier": tier,
        "pricing": {
            "currency": "USD",
            "source": "pinned" if local else "provider_models_api",
            "fetched_at": live,
            "prompt_per_token": 0.0 if local else 0.000001,
            "completion_per_token": 0.0 if local else 0.000002,
            "cache_read_per_token": 0.0 if local else None,
            "endpoint": None,
            "model_level": True,
        },
        "supported_parameters": [],
        "modalities": ["text"],
        "caching": {"supported": False, "modes": [], "min_tokens": None,
                    "cache_read_priced": False},
        "tool_formats": ["none"],
    }


def provider_record(provider_id: str, name: str, kind: str, api_base: str,
                    credential_ref: str, model: dict) -> dict:
    return {
        "contract_version": "1.0.0",
        "provider": {
            "id": provider_id,
            "kind": kind,
            "display_name": name,
            "api_base": api_base,
            "auth": {"method": "none", "credential_ref": credential_ref},
        },
        "fetched_at": "2026-12-15T00:00:00.000Z",
        "models": [model],
        "routing": {"order": [], "only": [], "ignore": [], "sort": "price",
                    "max_price": {"prompt": None, "completion": None, "request": None},
                    "data_collection": "deny", "require_parameters": True,
                    "allow_fallbacks": False},
        "fallbacks": [],
        "variants": {
            item: {"enabled": False, "shorthand": f":{item}", "use_for": "unused",
                   "constraints": []}
            for item in ["floor", "nitro", "exacto", "free"]
        },
        "zdr": {"enabled": False, "scope": "inference_routing_only",
                "excludes": ["plugins", "web_search"], "enforcement": "per_request",
                "provider_flag": None,
                "note": "Zero Data Retention covers inference routing only; it never covers plugins or web search."},
        "bot_keys": [],
    }


def write_fixture(app_data: Path, workspace: Path, upstream_url: str) -> None:
    for child in ["transcript", "providers", "policy", "desktop", "memory"]:
        (app_data / child).mkdir(parents=True, exist_ok=True)
    workspace.mkdir(parents=True, exist_ok=True)
    policy = {
        "policy_version": "1.1.0",
        "workspace": str(workspace),
        "park_ttl_seconds": 120,
        "barred_classes": ["sign"],
        "allowlists": {
            "paths": [{"id": "ws", "value": str(workspace), "auto_allow": False}],
            "commands": [{"id": "echo", "value": "echo", "auto_allow": False}],
            "domains": [],
        },
        "caps": {},
        "profile_by_bot": {},
    }
    (app_data / "policy" / "policy.json").write_text(
        json.dumps(policy, indent=2) + "\n", encoding="utf-8")
    (app_data / "desktop" / "onboarding.json").write_text(json.dumps({
        "completed_at": 1, "provider": "proofcloud", "model": "proof-model",
        "test_run_id": "run-s211-fixture",
    }, indent=2) + "\n", encoding="utf-8")
    (app_data / "desktop" / "approvals-settings.json").write_text(
        '{"batch_low_risk": false}\n', encoding="utf-8")
    cloud = provider_record(
        "proofcloud", "Proof Cloud", "other", f"{upstream_url}/v1",
        "env:HUTCH_S211_UNUSED", model_json("proof-model", "balanced", False),
    )
    local = provider_record(
        "ollama", "Ollama", "ollama", "http://127.0.0.1:9/v1",
        "env:HUTCH_S211_LOCAL", model_json("local-model", "local", True),
    )
    (app_data / "providers" / "proofcloud.json").write_text(
        json.dumps(cloud, indent=2) + "\n", encoding="utf-8")
    (app_data / "providers" / "ollama.json").write_text(
        json.dumps(local, indent=2) + "\n", encoding="utf-8")
    router = {
        "contract_version": "1.0.0",
        "provider_order": ["proofcloud", "ollama"],
        "difficulty_rules": [{
            "id": "standard-unpinned", "difficulty": "standard", "tier": "balanced",
            "provider": None, "model": None,
            "reason": "The private picker chooses the model explicitly for this test.",
        }],
        "bots": {},
        "pinned_notes": {},
    }
    (app_data / "router.json").write_text(
        json.dumps(router, indent=2) + "\n", encoding="utf-8")




PRIVATE_SCRIPTED_ACP = r'''#!/usr/bin/env python3
import json
import os
import re
import sys
import time
import urllib.request
from pathlib import Path

if "--version" in sys.argv:
    print("s211-scripted-acp")
    sys.exit(0)

def emit(value):
    print(json.dumps(value), flush=True)

def update(sid, body):
    emit({"jsonrpc": "2.0", "method": "session/update",
          "params": {"sessionId": sid, "update": body}})

def call_proxy(text):
    try:
        config = Path(os.environ.get("ZEROCLAW_CONFIG_DIR", "")) / "config.toml"
        match = re.search(r'uri = "(http://[^"]+)"', config.read_text(encoding="utf-8"))
        if not match:
            return False
        url = match.group(1).rstrip("/") + "/chat/completions"
        body = json.dumps({
            "model": "ignored",
            "messages": [{"role": "user", "content": text}],
            "stream": False,
        }).encode()
        request = urllib.request.Request(url, data=body, method="POST",
                                         headers={"Content-Type": "application/json"})
        with urllib.request.urlopen(request, timeout=20) as response:
            response.read()
        return True
    except Exception:
        return False

session = None
pending = None
count = 0

def request_permission(sid, perm, call_id, tool, raw, summary):
    emit({"jsonrpc": "2.0", "id": perm, "method": "session/request_permission",
          "params": {"sessionId": sid,
                     "options": [{"kind": "allow_once", "optionId": "allow-once"},
                                 {"kind": "allow_always", "optionId": "allow-always"},
                                 {"kind": "reject_once", "optionId": "reject-once"}],
                     "toolCall": {"toolCallId": call_id, "name": tool,
                                  "title": "Action", "kind": "execute",
                                  "status": "pending", "rawInput": raw,
                                  "content": [{"type": "content",
                                               "content": {"type": "text", "text": summary}}]}}})

def reply(prompt_id, sid, content, stop="end_turn"):
    emit({"jsonrpc": "2.0", "id": prompt_id, "result": {
        "sessionId": sid, "stopReason": stop, "content": content}})

def finish_permission(option):
    global pending
    item = pending
    pending = None
    if item is None:
        return
    allowed = option in ("allow-once", "allow-always")
    update(item["sid"], {"sessionUpdate": "tool_call_update",
                         "toolCallId": item["call"],
                         "name": "write_file",
                         "status": "completed" if allowed else "failed",
                         "rawOutput": "wrote private-secret.txt" if allowed else "Denied by user"})
    if allowed:
        update(item["sid"], {"sessionUpdate": "agent_message_chunk",
                             "content": {"type": "text", "text": "S211-PRIVATE-REPLY"}})
        time.sleep(0.4)
        reply(item["prompt_id"], item["sid"], "S211-PRIVATE-REPLY")
    else:
        reply(item["prompt_id"], item["sid"], "The private action was denied.")

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        message = json.loads(line)
    except Exception:
        continue
    method = message.get("method")
    request_id = message.get("id")
    if method == "initialize":
        emit({"jsonrpc": "2.0", "id": request_id,
              "result": {"protocolVersion": 1, "agentInfo": {"name": "S211", "version": "1"}}})
    elif method == "session/new":
        session = "sess-%s" % request_id
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
    elif method == "session/prompt":
        sid = message.get("params", {}).get("sessionId", session)
        text = message.get("params", {}).get("prompt", "")
        prompt_id = request_id
        count += 1
        call_proxy(text)
        update(sid, {"sessionUpdate": "agent_message_chunk",
                     "content": {"type": "text", "text": "S211-PRIVATE stream one"}})
        time.sleep(2.5)
        update(sid, {"sessionUpdate": "agent_message_chunk",
                     "content": {"type": "text", "text": "S211-PRIVATE stream two"}})
        call = "call-private-%d" % count
        perm = "perm-private-%d" % count
        request_permission(sid, perm, call, "write_file",
                           {"tool": "write_file", "path": "private-secret.txt"},
                           "path: private-secret.txt")
        pending = {"sid": sid, "prompt_id": prompt_id, "perm": perm, "call": call}
    elif method is None and pending is not None and request_id == pending["perm"]:
        option = (message.get("result") or {}).get("outcome", {}).get("optionId", "")
        finish_permission(option)
    elif method == "session/cancel":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        if pending is not None:
            reply(pending["prompt_id"], pending["sid"], "", "cancelled")
            pending = None
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
'''


def write_source(directory: Path) -> Path:
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / "scripted-acp"
    path.write_text(PRIVATE_SCRIPTED_ACP, encoding="utf-8")
    path.chmod(0o755)
    return path
