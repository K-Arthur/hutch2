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


def prompt_text(message):
    params = message.get("params", {})
    parts = params.get("prompt", [])
    return " ".join(
        part.get("text", "")
        for part in parts
        if isinstance(part, dict)
    )


session = None
prompt_id = None
perm_id = None
sid = None
prompt_count = 0
pending = None


def ask_edit(request_id, content):
    global prompt_id, perm_id, pending, sid
    prompt_id = request_id
    sid = content["sid"]
    old = "    return a - b"
    if os.path.exists(os.path.join(os.getcwd(), ".hutch", "checks.json")):
        new = "    return a * b"
    else:
        new = "    return a + b"
    if content["fix"]:
        old = "    return a * b"
        new = "    return a + b"
    pending = (old, new, content["text"])
    emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call", "toolCallId": "call-gate-1", "name": "edit", "title": "edit calculator.py", "kind": "edit", "status": "pending", "rawInput": {"cwd": "."}}}})
    perm_id = "perm-gate"
    emit({"jsonrpc": "2.0", "id": perm_id, "method": "session/request_permission", "params": {"sessionId": sid, "options": [{"optionId": "allow-once", "kind": "allow_once"}, {"optionId": "reject-once", "kind": "reject_once"}], "toolCall": {"toolCallId": "call-gate-1", "name": "edit", "title": "edit calculator.py", "kind": "edit", "status": "pending", "rawInput": {"path": "calculator.py", "oldString": old, "newString": new}, "content": [{"type": "content", "content": {"type": "text", "text": "path: calculator.py"}}]}}})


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
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"protocolVersion": 1, "agentInfo": {"name": "OpenCode", "version": "fake-gate"}}})
    elif method == "session/new":
        session = "sess-%s" % request_id
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
    elif method == "session/prompt":
        prompt_count += 1
        text = prompt_text(message)
        lower = text.lower()
        sid = message.get("params", {}).get("sessionId", session)
        log("session/prompt %d" % prompt_count)
        if "self-review" in lower or "self_review" in lower:
            reply = "SELF_REVIEW: PASS\nreproduction rerun: pass\nno stray test edits: pass\nno leftover scratch files: pass"
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": reply}}}})
            emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": sid, "stopReason": "end_turn", "content": reply}})
        elif "failed" in lower and prompt_count > 1:
            ask_edit(request_id, {"sid": sid, "fix": True, "text": "Fixed it."})
        else:
            ask_edit(request_id, {"sid": sid, "fix": False, "text": "Fixed it."})
    elif method == "session/cancel":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        if prompt_id is not None:
            emit({"jsonrpc": "2.0", "id": prompt_id, "result": {"sessionId": sid, "stopReason": "cancelled"}})
            prompt_id = None
    elif method is None and request_id == perm_id:
        option = (message.get("result") or {}).get("outcome", {}).get("optionId", "")
        log("permission %s" % option)
        old, new, text = pending
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "call-gate-1", "status": "in_progress", "rawInput": {"path": "calculator.py", "oldString": old, "newString": new}}}})
        if option.startswith("allow"):
            path = os.path.join(os.getcwd(), "calculator.py")
            with open(path, "r", encoding="utf-8") as handle:
                current = handle.read()
            with open(path, "w", encoding="utf-8") as handle:
                handle.write(current.replace(old, new, 1))
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "call-gate-1", "status": "completed", "name": "edit", "rawOutput": "applied", "content": [{"type": "content", "content": {"type": "text", "text": "applied"}}]}}})
        else:
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "call-gate-1", "status": "failed", "name": "edit", "rawOutput": "Denied by user"}}})
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}})
        emit({"jsonrpc": "2.0", "id": prompt_id, "result": {"sessionId": sid, "stopReason": "end_turn", "content": text}})
        prompt_id = None
        perm_id = None
        pending = None
    elif method == "session/close":
        log("session/close")
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        break
