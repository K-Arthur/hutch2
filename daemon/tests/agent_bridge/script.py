#!/usr/bin/env python3
# A protocol-faithful stand-in for ZeroClaw: at session/new it reads config.toml,
# starts the configured MCP server over stdio with its own environment (as the
# real ZeroClaw does) and lists its tools; on session/prompt it runs one scripted
# step ("CALL name {json}", "FORCE name {json}" or "RAW name {json}") and logs
# what happened to $ZEROCLAW_CONFIG_DIR/bridge-log.jsonl for the test to read.
import json
import os
import re
import subprocess
import sys

CONFIG = os.environ["ZEROCLAW_CONFIG_DIR"]
LOG = os.path.join(CONFIG, "bridge-log.jsonl")
shim = None
offered = []
counter = 0


def log(**fields):
    with open(LOG, "a") as handle:
        handle.write(json.dumps(fields) + "\n")


def emit(value):
    print(json.dumps(value), flush=True)


def rpc(message):
    shim.stdin.write(json.dumps(message) + "\n")
    shim.stdin.flush()
    if "id" not in message:
        return None
    line = shim.stdout.readline()
    return json.loads(line) if line else None


def start_bridge():
    global shim, offered
    text = open(os.path.join(CONFIG, "config.toml")).read()
    block = re.search(r"\[\[mcp\.servers\]\](.*?)(?=\n\[|\Z)", text, re.S)
    if not block:
        log(event="no_mcp_config")
        return
    command = re.search(r'command = "(.*?)"', block.group(1)).group(1)
    args = json.loads(re.search(r"args = (\[.*?\])", block.group(1)).group(1))
    log(event="config", has_token_in_file=("HUTCH_BRIDGE" in text), name=re.search(r'name = "(.*?)"', block.group(1)).group(1))
    shim = subprocess.Popen(
        [command] + args,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        bufsize=1,
    )
    init = rpc({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": {"name": "fake-zeroclaw", "version": "0"}}})
    log(event="initialize", ok=bool(init and "result" in init), error=(init or {}).get("error"))
    rpc({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}})
    listed = rpc({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
    offered = sorted(tool["name"] for tool in ((listed or {}).get("result") or {}).get("tools", []))
    log(event="offered", tools=offered, error=(listed or {}).get("error"))


def read_response(wanted):
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        message = json.loads(line)
        if message.get("method") is None and message.get("id") == wanted:
            return message
    return None


def permission(session, name, summary):
    global counter
    counter += 1
    perm_id = "perm-%d" % counter
    emit({"jsonrpc": "2.0", "id": perm_id, "method": "session/request_permission", "params": {
        "sessionId": session,
        "options": [
            {"kind": "allow_once", "name": "Allow once", "optionId": "allow-once"},
            {"kind": "allow_always", "name": "Always allow", "optionId": "allow-always"},
            {"kind": "reject_once", "name": "Reject", "optionId": "reject-once"},
        ],
        "toolCall": {"toolCallId": "approval-%d" % counter, "kind": "execute", "status": "pending",
                     "title": "Approve hutch__%s?" % name,
                     "rawInput": {"tool": "hutch__%s" % name},
                     "content": [{"type": "content", "content": {"type": "text", "text": summary}}]},
    }})
    response = read_response(perm_id)
    return (((response or {}).get("result") or {}).get("outcome") or {}).get("optionId")


def call_tool(session, name, arguments, ask):
    global counter
    counter += 1
    call_id = "tc-%d" % counter
    emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": {
        "sessionUpdate": "tool_call", "toolCallId": call_id, "name": "hutch__%s" % name,
        "title": "hutch__%s" % name, "rawInput": arguments, "status": "pending", "kind": "other"}}})
    if ask:
        outcome = permission(session, name, "args: %s" % json.dumps(arguments)[:60])
        log(event="permission", tool=name, outcome=outcome)
        if outcome != "allow-once":
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": {
                "sessionUpdate": "tool_call_update", "toolCallId": call_id, "name": "hutch__%s" % name,
                "status": "failed", "rawOutput": "Denied by user"}}})
            return
    result = rpc({"jsonrpc": "2.0", "id": 100 + counter, "method": "tools/call", "params": {"name": name, "arguments": arguments}})
    body = (result or {}).get("result") or {}
    text = "".join(part.get("text", "") for part in body.get("content", []))
    log(event="call_result", tool=name, is_error=bool(body.get("isError")), error=(result or {}).get("error"), text=text[:600])
    emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": {
        "sessionUpdate": "tool_call_update", "toolCallId": call_id, "name": "hutch__%s" % name,
        "status": "failed" if body.get("isError") else "completed", "rawOutput": text[:600]}}})


def run_step(session, text):
    match = re.match(r"(CALL|FORCE|RAW) (\S+) (\{.*\})", text.strip())
    if not match:
        return
    verb, name, raw = match.groups()
    arguments = json.loads(raw)
    if verb == "CALL" and name not in offered:
        log(event="not_offered", tool=name)
        return
    call_tool(session, name, arguments, ask=(verb != "RAW"))


session_id = None
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    message = json.loads(line)
    method = message.get("method")
    request_id = message.get("id")
    if method == "initialize":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"agentCapabilities": {}}})
    elif method == "session/new":
        start_bridge()
        session_id = "sess-%s" % request_id
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session_id}})
    elif method == "session/prompt":
        params = message.get("params", {})
        sid = params.get("sessionId", session_id)
        prompt = params.get("prompt", "")
        if isinstance(prompt, list):
            prompt = " ".join(part.get("text", "") for part in prompt)
        run_step(sid, prompt)
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": sid, "stopReason": "end_turn", "content": "done"}})
    elif method == "session/stop":
        if shim:
            shim.kill()
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
