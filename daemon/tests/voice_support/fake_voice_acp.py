#!/usr/bin/env python3
"""Fake ACP agent that streams two sentences and ends the turn after a delay.

If a cancel arrives before completion it immediately returns stopReason
"cancelled" for the pending prompt, which drives the daemon's barge-in path.
"""
import json
import os
import sys
import threading
import time
from pathlib import Path

LOCK = threading.Lock()
STATE = {"session": None, "prompt_id": None, "cancelled": False, "finished": True}


def emit(value):
    with LOCK:
        print(json.dumps(value), flush=True)


def turn_delay():
    config_dir = os.environ.get("ZEROCLAW_CONFIG_DIR")
    if not config_dir:
        return 0.5
    app_data = Path(config_dir).parent
    path = app_data / "voice" / "test_config.json"
    if path.is_file():
        try:
            return json.loads(path.read_text(encoding="utf-8")).get("acp_turn_delay_ms", 500) / 1000.0
        except Exception:
            pass
    return 0.5


def finish_delayed(text, delay):
    time.sleep(delay)
    with LOCK:
        if STATE["cancelled"] or STATE["finished"] or STATE["prompt_id"] is None:
            return
        STATE["finished"] = True
        emit({
            "jsonrpc": "2.0",
            "id": STATE["prompt_id"],
            "result": {"sessionId": STATE["session"], "stopReason": "end_turn", "content": text},
        })
        STATE["prompt_id"] = None


def main():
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
            STATE["session"] = "sess-%s" % request_id
            emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": STATE["session"]}})
        elif method == "session/prompt":
            sid = message.get("params", {}).get("sessionId", STATE["session"])
            with LOCK:
                STATE["session"] = sid
                STATE["prompt_id"] = request_id
                STATE["cancelled"] = False
                STATE["finished"] = False
            for chunk in ("Hello there. ", "How are you today?"):
                emit({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": sid,
                        "update": {
                            "sessionUpdate": "agent_message_chunk",
                            "content": {"type": "text", "text": chunk},
                        },
                    },
                })
                time.sleep(0.02)
            threading.Thread(
                target=finish_delayed,
                args=("Hello there. How are you today?", turn_delay()),
                daemon=True,
            ).start()
        elif method == "session/cancel":
            sid = message.get("params", {}).get("sessionId", STATE["session"])
            emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
            with LOCK:
                STATE["cancelled"] = True
                prompt_id = STATE["prompt_id"]
                STATE["finished"] = True
                STATE["prompt_id"] = None
            if prompt_id is not None:
                emit({
                    "jsonrpc": "2.0",
                    "id": prompt_id,
                    "result": {"sessionId": sid, "stopReason": "cancelled", "content": "Hello there. "},
                })
        elif method == "session/stop":
            emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})


if __name__ == "__main__":
    main()
