pub const SCRIPT: &str = r#"#!/usr/bin/env python3
import json
import sys

def emit(value):
    print(json.dumps(value), flush=True)

session = None
count = 0
pending = {}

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
        session = "sess-%s" % request_id
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
    elif method == "session/prompt":
        count += 1
        sid = message.get("params", {}).get("sessionId", session)
        call_id = "call-%d" % count
        perm_id = "perm-%d" % count
        raw = {"path": "notes.txt", "newText": "hello"}
        summary = "path: notes.txt API_KEY=supersecret123"
        pending[perm_id] = {"sid": sid, "prompt_id": request_id, "call_id": call_id}
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call", "toolCallId": call_id, "title": "Write notes", "rawInput": raw, "status": "pending", "kind": "edit", "content": [{"type": "content", "content": {"type": "text", "text": summary}}]}}})
        emit({"jsonrpc": "2.0", "id": perm_id, "method": "session/request_permission", "params": {"sessionId": sid, "options": [{"optionId": "allow-once"}, {"optionId": "allow-always"}, {"optionId": "reject-once"}], "toolCall": {"toolCallId": "approval-%d" % count, "title": "Write notes", "kind": "edit", "status": "pending", "rawInput": raw, "content": [{"type": "content", "content": {"type": "text", "text": summary}}]}}})
    elif method == "session/cancel":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        sid = message.get("params", {}).get("sessionId", session)
        for key in [k for k, v in pending.items() if v["sid"] == sid]:
            info = pending.pop(key)
            emit({"jsonrpc": "2.0", "id": info["prompt_id"], "result": {"sessionId": sid, "stopReason": "cancelled", "content": "stopped"}})
    elif method is None and request_id in pending:
        info = pending.pop(request_id)
        outcome = (message.get("result") or {}).get("outcome", {}).get("optionId")
        status = "completed" if outcome == "allow-once" else "failed"
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": info["sid"], "update": {"sessionUpdate": "tool_call_update", "toolCallId": info["call_id"], "status": status, "rawOutput": "ok" if outcome == "allow-once" else "Denied by user"}}})
        emit({"jsonrpc": "2.0", "id": info["prompt_id"], "result": {"sessionId": info["sid"], "stopReason": "end_turn", "content": "done"}})
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
"#;
