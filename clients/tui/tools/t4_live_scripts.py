"""Scripted ACP engine and scripted OpenCode for the T4 live proof."""

SCRIPT = r'''#!/usr/bin/env python3
import json
import os
import re
import sys
import time
import urllib.request
from pathlib import Path

if "--version" in sys.argv:
    print("t4-scripted-acp")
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
        request = urllib.request.Request(
            url, data=body, method="POST",
            headers={"Content-Type": "application/json"})
        with urllib.request.urlopen(request, timeout=20) as response:
            response.read()
        return True
    except Exception:
        return False

session = None
pending = None
perm_id = None
count = 0

def tool(sid, call_id, name, raw, summary):
    update(sid, {"sessionUpdate": "tool_call", "toolCallId": call_id,
                 "name": name, "title": summary, "kind": "execute",
                 "status": "pending", "rawInput": raw,
                 "content": [{"type": "content",
                              "content": {"type": "text", "text": summary}}]})

def tool_done(sid, call_id, name, output, failed=False):
    update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": call_id,
                 "name": name, "status": "failed" if failed else "completed",
                 "rawOutput": output})

def request_permission(sid, perm, call_id, name, raw, summary):
    emit({"jsonrpc": "2.0", "id": perm, "method": "session/request_permission",
          "params": {"sessionId": sid,
                     "options": [{"kind": "allow_once", "optionId": "allow-once"},
                                 {"kind": "allow_always", "optionId": "allow-always"},
                                 {"kind": "reject_once", "optionId": "reject-once"}],
                     "toolCall": {"toolCallId": call_id, "name": name,
                                  "title": summary, "kind": "execute",
                                  "status": "pending", "rawInput": raw,
                                  "content": [{"type": "content",
                                               "content": {"type": "text", "text": summary}}]}}})

def reply(prompt_id, sid, content, stop="end_turn"):
    emit({"jsonrpc": "2.0", "id": prompt_id, "result": {
        "sessionId": sid, "stopReason": stop, "content": content}})

def finish_pending(option):
    global pending, perm_id
    item = pending
    pending = None
    perm_id = None
    if item is None:
        return
    allowed = option in ("allow-once", "allow-always")
    if item["kind"] == "private":
        if allowed:
            tool_done(item["sid"], item["call"], item["name"], "private ok")
        else:
            tool_done(item["sid"], item["call"], item["name"], "Denied by user", True)
        reply(item["prompt_id"], item["sid"], "PRIVATE-DONE")
    elif item["kind"] == "long":
        if allowed:
            tool_done(item["sid"], item["call"], item["name"], "parked ok")
        else:
            tool_done(item["sid"], item["call"], item["name"], "Denied by user", True)
        update(item["sid"], {"sessionUpdate": "agent_message_chunk",
                             "content": {"type": "text", "text": "Long run done."}})
        reply(item["prompt_id"], item["sid"], "Long run done.")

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
              "result": {"protocolVersion": 1,
                         "agentInfo": {"name": "T4Proof", "version": "1"}}})
    elif method == "session/new":
        session = "sess-%s" % request_id
        emit({"jsonrpc": "2.0", "id": request_id,
              "result": {"sessionId": session}})
    elif method == "session/prompt":
        sid = message.get("params", {}).get("sessionId", session)
        text = message.get("params", {}).get("prompt", "")
        prompt_id = request_id
        if text.startswith("T4_PRIVATE"):
            count += 1
            call_proxy(text)
            update(sid, {"sessionUpdate": "agent_message_chunk",
                         "content": {"type": "text", "text": "PRIVATE-ECHO one "}})
            update(sid, {"sessionUpdate": "agent_message_chunk",
                         "content": {"type": "text", "text": "PRIVATE-ECHO two"}})
            call = "call-private-%d" % count
            perm = "perm-private-%d" % count
            perm_id = perm
            request_permission(sid, perm, call, "write_file",
                               {"tool": "write_file", "path": "private-secret.txt"},
                               "path: private-secret.txt")
            pending = {"kind": "private", "sid": sid, "prompt_id": prompt_id,
                       "perm": perm, "call": call, "name": "write_file"}
        elif text.startswith("T4_LONG"):
            count += 1
            call_proxy(text)
            for index in (1, 2, 3, 5):
                name = "file.read" if index <= 2 else ("file.write" if index == 3 else "shell")
                call = "call-long-%d" % index
                tool(sid, call, name, {"path": "notes-%d.txt" % index},
                     "path: notes-%d.txt" % index)
                tool_done(sid, call, name, "ok")
            failed = "call-long-4"
            tool(sid, failed, "shell", {"command": "false"}, "command: false")
            tool_done(sid, failed, "shell", "failed in proof", True)
            update(sid, {"sessionUpdate": "agent_message_chunk",
                         "content": {"type": "text", "text": "Long run working."}})
            call = "call-long-park"
            perm = "perm-long-%d" % count
            perm_id = perm
            request_permission(sid, perm, call, "write_file",
                               {"tool": "write_file", "path": "parked-notes.txt"},
                               "path: parked-notes.txt")
            pending = {"kind": "long", "sid": sid, "prompt_id": prompt_id,
                       "perm": perm, "call": call, "name": "write_file"}
        elif text.startswith("T4_STREAM"):
            chunks = ["T4CHUNK%d " % index for index in range(1, 9)]
            for chunk in chunks:
                update(sid, {"sessionUpdate": "agent_message_chunk",
                             "content": {"type": "text", "text": chunk}})
                time.sleep(0.12)
            reply(prompt_id, sid, "".join(chunks))
    elif method is None and request_id == perm_id and pending is not None and request_id == pending.get("perm"):
        option = (message.get("result") or {}).get("outcome", {}).get("optionId", "")
        finish_pending(option)
    elif method == "session/cancel":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
'''

FAKE_OPENCODE = r'''#!/usr/bin/env python3
import json
import os
import sys

if "--version" in sys.argv:
    print("t4-fake-opencode")
    sys.exit(0)

def emit(value):
    print(json.dumps(value), flush=True)

session = None
prompt_id = None
perm_id = None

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
              "result": {"protocolVersion": 1,
                         "agentInfo": {"name": "OpenCode", "version": "t4-fake"}}})
    elif method == "session/new":
        session = "sess-%s" % request_id
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
    elif method == "session/prompt":
        prompt_id = request_id
        emit({"jsonrpc": "2.0", "method": "session/update",
              "params": {"sessionId": session, "update": {
                  "sessionUpdate": "agent_message_chunk",
                  "content": {"type": "text", "text": "Fixed "}}}})
        emit({"jsonrpc": "2.0", "method": "session/update",
              "params": {"sessionId": session, "update": {
                  "sessionUpdate": "tool_call", "toolCallId": "call-edit-1",
                  "name": "edit", "title": "edit calculator.py", "kind": "edit",
                  "status": "pending", "rawInput": {"cwd": "."}}}})
        perm_id = "perm-1"
        emit({"jsonrpc": "2.0", "id": perm_id, "method": "session/request_permission",
              "params": {"sessionId": session,
                         "options": [{"optionId": "allow-once", "kind": "allow_once"},
                                     {"optionId": "allow-always", "kind": "allow_always"},
                                     {"optionId": "reject-once", "kind": "reject_once"}],
                         "toolCall": {
                             "toolCallId": "call-edit-1", "name": "edit",
                             "title": "edit calculator.py", "kind": "edit",
                             "status": "pending",
                             "rawInput": {"path": "calculator.py",
                                          "oldString": "    return a - b",
                                          "newString": "    return a + b"},
                             "content": [{"type": "content", "content": {
                                 "type": "text", "text": "path: calculator.py"}}]}}})
    elif method is None and request_id == perm_id:
        option = (message.get("result") or {}).get("outcome", {}).get("optionId", "")
        perm_id = None
        if option.startswith("allow"):
            path = os.path.join(os.getcwd(), "calculator.py")
            with open(path, "r", encoding="utf-8") as handle:
                text = handle.read()
            with open(path, "w", encoding="utf-8") as handle:
                handle.write(text.replace("    return a - b", "    return a + b"))
            status, output = "completed", "applied"
        else:
            status, output = "failed", "Denied by user"
        emit({"jsonrpc": "2.0", "method": "session/update",
              "params": {"sessionId": session, "update": {
                  "sessionUpdate": "tool_call_update", "toolCallId": "call-edit-1",
                  "status": status, "name": "edit", "rawOutput": output,
                  "content": [{"type": "content", "content": {
                      "type": "text", "text": output}}]}}})
        emit({"jsonrpc": "2.0", "method": "session/update",
              "params": {"sessionId": session, "update": {
                  "sessionUpdate": "usage_update", "used": 1234, "size": 1000000,
                  "cost": {"amount": 0.01, "currency": "USD"}}}})
        emit({"jsonrpc": "2.0", "method": "session/update",
              "params": {"sessionId": session, "update": {
                  "sessionUpdate": "agent_message_chunk",
                  "content": {"type": "text", "text": "the bug."}}}})
        emit({"jsonrpc": "2.0", "id": prompt_id, "result": {
            "sessionId": session, "stopReason": "end_turn", "content": "Fixed the bug.",
            "usage": {"input_tokens": 100, "output_tokens": 10, "total_tokens": 110}}})
        prompt_id = None
    elif method == "session/close":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        break
'''

