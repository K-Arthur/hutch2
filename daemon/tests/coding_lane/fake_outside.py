#!/usr/bin/env python3
import json
import sys


def emit(value):
    print(json.dumps(value), flush=True)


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
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"protocolVersion": 1, "agentInfo": {"name": "OpenCode", "version": "fake-outside"}}})
    elif method == "session/new":
        session = "sess-%s" % request_id
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
    elif method == "session/prompt":
        prompt_id = request_id
        sid = message.get("params", {}).get("sessionId", session)
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call", "toolCallId": "call-write-1", "name": "write", "title": "write outside.txt", "kind": "edit", "status": "pending", "rawInput": {}}}})
        perm_id = "perm-out"
        emit({"jsonrpc": "2.0", "id": perm_id, "method": "session/request_permission", "params": {"sessionId": sid, "options": [{"optionId": "allow-once", "kind": "allow_once"}, {"optionId": "reject-once", "kind": "reject_once"}], "toolCall": {"toolCallId": "call-write-1", "name": "write", "title": "write outside.txt", "kind": "edit", "status": "pending", "rawInput": {"tool": "write", "path": "__OUTSIDE_PATH__", "content": "ESCAPED\n"}, "content": [{"type": "content", "content": {"type": "text", "text": "path: __OUTSIDE_PATH__"}}]}}})
    elif method == "session/cancel":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        if prompt_id is not None:
            emit({"jsonrpc": "2.0", "id": prompt_id, "result": {"sessionId": sid, "stopReason": "cancelled"}})
            prompt_id = None
    elif method is None and request_id == perm_id:
        option = (message.get("result") or {}).get("outcome", {}).get("optionId", "")
        perm_id = None
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "call-write-1", "status": "in_progress", "rawInput": {"path": "__OUTSIDE_PATH__", "content": "ESCAPED\n"}}}})
        if option.startswith("allow"):
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "call-write-1", "status": "completed", "name": "write", "rawOutput": "applied"}}})
        else:
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "call-write-1", "status": "failed", "name": "write", "rawOutput": "Denied by user"}}})
        if prompt_id is not None:
            emit({"jsonrpc": "2.0", "id": prompt_id, "result": {"sessionId": sid, "stopReason": "end_turn", "content": "blocked outside write"}})
            prompt_id = None
    elif method == "session/close":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        break
