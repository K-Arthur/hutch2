#!/usr/bin/env python3
import json
import os
import sys
import tomllib
import urllib.error
import urllib.request
from pathlib import Path

MARKER = __MARKER__
PASS_ON_TURN = __PASS_ON_TURN__
CANCEL_MODE = __CANCEL_MODE__

def emit(value):
    print(json.dumps(value), flush=True)

AGENT = {"alias": "default"}

def provider_alias():
    return "hutch_" + AGENT["alias"].encode().hex()

def proxy_uri():
    path = Path(os.environ["ZEROCLAW_CONFIG_DIR"]) / "config.toml"
    with path.open("rb") as handle:
        config = tomllib.load(handle)
    return config["providers"]["models"]["custom"][provider_alias()]["uri"]

def proxy_headers():
    key = os.environ.get("ZEROCLAW_providers__models__custom__%s__api_key" % provider_alias(), "")
    return {"Content-Type": "application/json", "Authorization": "Bearer %s" % key}

def content_from_body(body):
    parts = []
    for line in body.splitlines():
        line = line.strip()
        if not line.startswith("data:"):
            continue
        payload = line[5:].strip()
        if not payload or payload == "[DONE]":
            continue
        try:
            chunk = json.loads(payload)
        except Exception:
            continue
        for choice in chunk.get("choices", []) or []:
            delta = choice.get("delta", {}) or {}
            if isinstance(delta.get("content"), str):
                parts.append(delta["content"])
    return "".join(parts)

HISTORY = []

def call_proxy(prompt):
    config_dir = Path(os.environ["ZEROCLAW_CONFIG_DIR"])
    spec = json.loads((config_dir / "request.json").read_text(encoding="utf-8"))
    messages = spec.setdefault("messages", [])
    for item in HISTORY:
        messages.append({"role": "user", "content": item})
    messages.append({"role": "user", "content": prompt})
    url = proxy_uri().rstrip("/") + "/chat/completions"
    request = urllib.request.Request(
        url,
        data=json.dumps(spec).encode("utf-8"),
        headers=proxy_headers(),
        method="POST",
    )
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            HISTORY.append(prompt)
            return response.status, response.read().decode("utf-8", "replace")
    except urllib.error.HTTPError as error:
        HISTORY.append(prompt)
        return error.code, error.read().decode("utf-8", "replace")
    except Exception:
        HISTORY.append(prompt)
        return 502, ""

session = None
prompt_id = None
prompts = 0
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
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"agentCapabilities": {}}})
    elif method == "session/new":
        AGENT["alias"] = message.get("params", {}).get("agentAlias", "default")
        session = "sess-%s" % request_id
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
    elif method == "session/prompt":
        prompts += 1
        sid = message.get("params", {}).get("sessionId", session)
        prompt = message.get("params", {}).get("prompt", "")
        if CANCEL_MODE:
            prompt_id = request_id
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid,
                "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "working"}},
            }})
            continue
        if MARKER and prompts >= PASS_ON_TURN:
            Path(MARKER).parent.mkdir(parents=True, exist_ok=True)
            Path(MARKER).write_text("done", encoding="utf-8")
        status, body = call_proxy(prompt)
        text = content_from_body(body)
        if text:
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid,
                "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}},
            }})
        emit({"jsonrpc": "2.0", "id": request_id, "result": {
            "sessionId": sid,
            "stopReason": "end_turn" if status == 200 else "error",
            "content": text,
        }})
    elif method == "session/cancel":
        sid = message.get("params", {}).get("sessionId", session)
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        if prompt_id is not None:
            emit({"jsonrpc": "2.0", "id": prompt_id, "result": {"sessionId": sid, "stopReason": "cancelled", "content": "working"}})
            prompt_id = None
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
