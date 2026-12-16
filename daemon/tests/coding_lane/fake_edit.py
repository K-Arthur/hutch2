#!/usr/bin/env python3
import json
import os
import sys


def emit(value):
    print(json.dumps(value), flush=True)


def log(message):
    path = "__LOG_PATH__"
    if path and not path.startswith("__"):
        with open(path, "a", encoding="utf-8") as handle:
            handle.write(message + "\n")


session = None
prompt_id = None
perm_id = None
sid = None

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
        log("initialize")
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"protocolVersion": 1, "agentInfo": {"name": "OpenCode", "version": "fake-edit"}}})
    elif method == "session/new":
        session = "sess-%s" % request_id
        log("session/new cwd=%s" % message.get("params", {}).get("cwd"))
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
    elif method == "session/prompt":
        prompt_id = request_id
        sid = message.get("params", {}).get("sessionId", session)
        log("session/prompt")
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Fixed "}}}})
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call", "toolCallId": "call-edit-1", "name": "edit", "title": "edit calculator.py", "kind": "edit", "status": "pending", "rawInput": {"cwd": "."}}}})
        perm_id = "perm-1"
        emit({"jsonrpc": "2.0", "id": perm_id, "method": "session/request_permission", "params": {"sessionId": sid, "options": [{"optionId": "allow-once", "kind": "allow_once"}, {"optionId": "allow-always", "kind": "allow_always"}, {"optionId": "reject-once", "kind": "reject_once"}], "toolCall": {"toolCallId": "call-edit-1", "name": "edit", "title": "edit calculator.py", "kind": "edit", "status": "pending", "rawInput": {"path": "calculator.py", "oldString": "    return a - b", "newString": "    return a + b"}, "content": [{"type": "content", "content": {"type": "text", "text": "path: calculator.py"}}]}}})
    elif method == "session/cancel":
        log("cancel")
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call", "name": "turn-cancelled", "kind": "think", "toolCallId": "turn-cancelled-x", "status": "completed", "title": "turn-cancelled", "content": [{"type": "content", "content": {"type": "text", "text": "[turn cancelled via client]"}}]}}})
        if prompt_id is not None:
            emit({"jsonrpc": "2.0", "id": prompt_id, "result": {"sessionId": sid, "stopReason": "cancelled"}})
            prompt_id = None
    elif method is None and request_id == perm_id:
        option = (message.get("result") or {}).get("outcome", {}).get("optionId", "")
        log("permission %s" % option)
        perm_id = None
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "call-edit-1", "status": "in_progress", "rawInput": {"path": "calculator.py", "oldString": "    return a - b", "newString": "    return a + b"}}}})
        if option.startswith("allow"):
            path = os.path.join(os.getcwd(), "calculator.py")
            with open(path, "r", encoding="utf-8") as handle:
                text = handle.read()
            with open(path, "w", encoding="utf-8") as handle:
                handle.write(text.replace("    return a - b", "    return a + b"))
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "call-edit-1", "status": "completed", "name": "edit", "rawOutput": "applied", "content": [{"type": "content", "content": {"type": "text", "text": "applied"}}]}}})
        else:
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "call-edit-1", "status": "failed", "name": "edit", "rawOutput": "Denied by user"}}})
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "usage_update", "used": 1234, "size": 1000000, "cost": {"amount": 0.01, "currency": "USD"}}}})
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "the bug."}}}})
        if prompt_id is not None:
            emit({"jsonrpc": "2.0", "id": prompt_id, "result": {"sessionId": sid, "stopReason": "end_turn", "usage": {"input_tokens": 100, "output_tokens": 10, "total_tokens": 110}}})
            prompt_id = None
    elif method == "session/close":
        log("session/close")
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        break
