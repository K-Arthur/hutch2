#!/usr/bin/env python3
"""Fake ZeroClaw for the session pool tests.

Sessions persist in sessions.json beside this script, so they survive a child
restart and can be reopened with session/load, which replays each saved turn
as a user and an agent update before its response, as ZeroClaw does. At most
ten sessions may be open; session/close frees one. Every request is logged to
calls.jsonl. A prompt of HOLD waits for session/cancel; any other prompt is
answered "ACK <n>" where n counts the session's turns, history included,
followed by " @<id>" for each "RELAY:<id>" in the prompt, so a test can make
an agent in a group mention another.
"""
import json
import os
import re
import sys
import threading

HERE = os.path.dirname(os.path.abspath(__file__))
STORE = os.path.join(HERE, "sessions.json")
CALLS = os.path.join(HERE, "calls.jsonl")
lock = threading.Lock()
holding = {}
open_sessions = set()


def emit(value):
    with lock:
        print(json.dumps(value), flush=True)


def log(method, params):
    with open(CALLS, "a") as handle:
        handle.write(json.dumps({"method": method, "params": params}) + "\n")


def load_store():
    if not os.path.exists(STORE):
        return {}
    with open(STORE) as handle:
        return json.load(handle)


def save_store(store):
    with open(STORE, "w") as handle:
        json.dump(store, handle)


def update(sid, body):
    emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": body}})


def text_of(prompt):
    if isinstance(prompt, list):
        return "".join(block.get("text", "") for block in prompt)
    return prompt or ""


def answer(rid, sid, text):
    store = load_store()
    turns = store.setdefault(sid, {"agent": "", "turns": []})["turns"]
    reply = "ACK %d" % (len(turns) + 1)
    for target in re.findall(r"RELAY:([A-Za-z0-9_-]+)", text):
        reply += " @" + target
    turns.append([text, reply])
    save_store(store)
    update(sid, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": reply}})
    emit({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": sid, "stopReason": "end_turn", "content": reply}})


counter = [0]
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        message = json.loads(line)
    except json.JSONDecodeError:
        continue
    method = message.get("method")
    rid = message.get("id")
    params = message.get("params") or {}
    if method != "initialize":
        log(method, params)
    if method == "initialize":
        emit({"jsonrpc": "2.0", "id": rid, "result": {"agentCapabilities": {"loadSession": True}}})
    elif method == "session/new":
        if len(open_sessions) >= 10:
            emit({"jsonrpc": "2.0", "id": rid, "error": {"code": -32001, "message": "Maximum session limit reached (10)"}})
            continue
        counter[0] += 1
        sid = "sess-%d-%d" % (os.getpid(), counter[0])
        store = load_store()
        store[sid] = {"agent": params.get("agentAlias", ""), "turns": []}
        save_store(store)
        open_sessions.add(sid)
        emit({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": sid}})
    elif method == "session/load":
        sid = params.get("sessionId")
        store = load_store()
        if sid not in store:
            emit({"jsonrpc": "2.0", "id": rid, "error": {"code": -32002, "message": "Session not found"}})
            continue
        for user, reply in store[sid]["turns"]:
            update(sid, {"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": user}})
            update(sid, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": reply}})
        open_sessions.add(sid)
        emit({"jsonrpc": "2.0", "id": rid, "result": {}})
    elif method == "session/close":
        sid = params.get("sessionId")
        if sid in open_sessions:
            open_sessions.discard(sid)
            emit({"jsonrpc": "2.0", "id": rid, "result": {}})
        else:
            emit({"jsonrpc": "2.0", "id": rid, "error": {"code": -32002, "message": "Session not found"}})
    elif method == "session/prompt":
        sid = params.get("sessionId")
        text = text_of(params.get("prompt"))
        if text == "HOLD":
            holding[sid] = rid
            continue
        answer(rid, sid, text)
    elif method == "session/cancel":
        sid = params.get("sessionId")
        held = holding.pop(sid, None)
        if held is not None:
            emit({"jsonrpc": "2.0", "id": held, "result": {"sessionId": sid, "stopReason": "cancelled"}})
        if rid is not None:
            emit({"jsonrpc": "2.0", "id": rid, "result": {}})
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": rid, "result": {"stopped": True}})
