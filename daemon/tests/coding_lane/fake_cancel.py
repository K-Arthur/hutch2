#!/usr/bin/env python3
import json
import os
import sys
import time


def emit(value):
    print(json.dumps(value), flush=True)


def log(message):
    path = "__LOG_PATH__"
    if path and not path.startswith("__"):
        with open(path, "a", encoding="utf-8") as handle:
            handle.write(message + "\n")


session = None
prompt_id = None
sid = None
trigger = "__TRIGGER_PATH__"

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
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"protocolVersion": 1, "agentInfo": {"name": "OpenCode", "version": "fake-cancel"}}})
    elif method == "session/new":
        session = "sess-%s" % request_id
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
    elif method == "session/prompt":
        prompt_id = request_id
        sid = message.get("params", {}).get("sessionId", session)
        log("prompt %s" % prompt_id)
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "half "}}}})
    elif method == "session/cancel":
        log("cancel-request %s" % request_id)
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call", "name": "turn-cancelled", "kind": "think", "toolCallId": "turn-cancelled-cancel", "status": "completed", "title": "turn-cancelled", "content": [{"type": "content", "content": {"type": "text", "text": "[turn cancelled via client]"}}]}}})
        log("cancel-ack")
        deadline = time.time() + 10
        while time.time() < deadline and not os.path.exists(trigger):
            time.sleep(0.02)
        if prompt_id is not None:
            log("prompt-result-cancelled")
            emit({"jsonrpc": "2.0", "id": prompt_id, "result": {"sessionId": sid, "stopReason": "cancelled"}})
            prompt_id = None
    elif method == "session/close":
        log("session/close")
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        break
