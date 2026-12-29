#!/usr/bin/env python3
"""Phase 0 scripted model: an OpenAI-compatible endpoint for runtime spikes.

The phase 0 spikes test ZeroClaw's session machinery (agents, workspaces,
session/load, concurrency, cancel), not a model. This server answers
`/chat/completions` with scripted, deterministic replies so every spike can
run without a paid provider key, and it records the headers and message
counts ZeroClaw sends so attribution and history replay can be checked.

It is test harness only and is never shipped or started by Hutch.

Scripts, keyed on the last user message:
  FETCH <url>   first call returns a `web_fetch` call for the URL; the
                follow up returns TOOL_RESULT, as for READ.
  READ <path>   first call returns a `file_read` call in ZeroClaw's
                prompt-guided <tool_call> form (the custom provider sends no
                native tools); the follow up carrying <tool_result> returns
                "TOOL_RESULT <ok|error> ...".
  SLOW <n>      streams n words with 0.25 s between them.
  COUNT         replies "USER_TURNS <n>" with the number of user messages.
  DELEGATE <agent> <task>
                first call returns a `delegate` call for the agent with the
                task as its prompt; the follow up returns TOOL_RESULT. With
                <agent> as a,b,c the call asks for those agents in parallel.
  BROWSE <url> [<button label>]
                one browser tool call per turn through Hutch's bridge:
                hutch__computer_open, then hutch__computer_snapshot, then
                (with a label) hutch__computer_click on the button with that
                label in the snapshot; then TOOL_RESULT as for READ.
  BROWSE_TAKEOVER <url>
                hutch__computer_open, then one hutch__computer_snapshot that
                waits while the person has control; then TOOL_RESULT.
  RELAY <id>    replies "PASSING TO @<id>", so an agent in a group mentions
                another. A line may carry a "<speaker>: " prefix, as group
                prompts quote messages that way.
  anything else replies "ACK <first eight words>".
"""

from __future__ import annotations

import json
import re
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

SLOW_STEP = 0.25


class Recorder:
    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.calls: list[dict] = []

    def add(self, entry: dict) -> None:
        with self.lock:
            self.calls.append(entry)

    def snapshot(self) -> list[dict]:
        with self.lock:
            return list(self.calls)


def _text(content) -> str:
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return " ".join(part.get("text", "") for part in content if isinstance(part, dict))
    return ""


def _last_user(messages: list[dict]) -> str:
    for message in reversed(messages):
        if message.get("role") == "user":
            return _text(message.get("content")).strip()
    return ""


KEYWORDS = {"READ", "FETCH", "SLOW", "COUNT", "RELAY", "DELEGATE", "BROWSE", "BROWSE_TAKEOVER"}
TOOL_LINE = re.compile(r"^- \*\*([A-Za-z0-9_.:-]+)\*\*:", re.MULTILINE)


def _offered_tools(body: dict) -> list[str]:
    """Tool names the runtime offered: native specs, or the prompt's tool list."""
    names = [t.get("function", {}).get("name", "") for t in body.get("tools") or []]
    for message in body.get("messages", []):
        if message.get("role") == "system":
            names += TOOL_LINE.findall(_text(message.get("content")))
    return sorted({name for name in names if name})


def _script_line(text: str) -> str:
    """The prompt arrives with persona and memory layers; use its last line."""
    lines = text.splitlines()
    if lines and lines[-1].partition(": ")[2].split(" ", 1)[0] in KEYWORDS:
        return lines[-1].partition(": ")[2].strip()
    for line in reversed(lines):
        word = line.strip().split(" ", 1)[0] if line.strip() else ""
        if word in KEYWORDS:
            return line.strip()
    return text.strip().splitlines()[-1].strip() if text.strip() else ""


def plan(messages: list[dict]) -> dict:
    """Decide the scripted reply: a word list streamed with a delay."""
    last_user = max((i for i, m in enumerate(messages) if m.get("role") == "user"), default=-1)
    results = [_text(m.get("content")) for m in messages[last_user:] if "<tool_result" in _text(m.get("content"))]
    results += [_text(m.get("content")) for m in messages[last_user + 1:] if m.get("role") == "tool"]
    browse = _browse_turn(messages)
    if browse is not None:
        return browse
    if results:
        body = results[-1]
        lowered = body.lower()
        status = "error" if ("not allowed" in lowered or "denied" in lowered or "error" in lowered) else "ok"
        return {"words": ["TOOL_RESULT", status] + body.split()[:16], "delay": 0.0}
    line = _script_line(_last_user(messages))
    head, _, rest = line.partition(" ")
    if head == "READ":
        call = json.dumps({"name": "file_read", "arguments": {"path": rest.strip()}})
        return {"words": [f"<tool_call>{call}</tool_call>"], "delay": 0.0}
    if head == "FETCH":
        call = json.dumps({"name": "web_fetch", "arguments": {"url": rest.strip()}})
        return {"words": [f"<tool_call>{call}</tool_call>"], "delay": 0.0}
    if head == "DELEGATE":
        agent, _, task = rest.strip().partition(" ")
        arguments = {"agent": agent.split(",")[0], "prompt": task}
        if "," in agent:
            arguments["parallel"] = agent.split(",")
        call = json.dumps({"name": "delegate", "arguments": arguments})
        return {"words": [f"<tool_call>{call}</tool_call>"], "delay": 0.0}
    if head == "SLOW":
        count = int(rest.strip() or "20")
        return {"words": [f"w{i}" for i in range(count)], "delay": SLOW_STEP}
    if head == "RELAY":
        return {"words": ["PASSING", "TO", "@" + rest.strip()], "delay": 0.0}
    if head == "COUNT":
        users = sum(1 for m in messages if m.get("role") == "user")
        return {"words": ["USER_TURNS", str(users)], "delay": 0.0}
    return {"words": ["ACK"] + line.split()[:8], "delay": 0.0}


def _browse_turn(messages: list[dict]) -> dict | None:
    """BROWSE spans several tool results, which come back as user messages, so
    the script line is the last user message that is not a tool result."""
    asked = [i for i, m in enumerate(messages)
             if m.get("role") == "user" and "<tool_result" not in _text(m.get("content"))]
    if not asked:
        return None
    line = _script_line(_text(messages[asked[-1]].get("content")))
    results = [_text(m.get("content")) for m in messages[asked[-1] + 1:]
               if m.get("role") == "tool" or "<tool_result" in _text(m.get("content"))]
    if line.startswith("BROWSE_TAKEOVER "):
        return _browse_takeover(line, results)
    if not line.startswith("BROWSE "):
        return None
    return _browse(line, results)


def _browse_takeover(line: str, results: list[str]) -> dict | None:
    """Open the page, then one snapshot that waits out a person's take over."""
    _, url = (line.split(" ", 1) + [""])[:2]
    step = len(results)
    if step == 0:
        call = {"name": "hutch__computer_open", "arguments": {"url": url.strip()}}
    elif step == 1:
        call = {"name": "hutch__computer_snapshot", "arguments": {}}
    else:
        return None
    return {"words": [f"<tool_call>{json.dumps(call)}</tool_call>"], "delay": 0.0}


def _browse(line: str, results: list[str]) -> dict | None:
    """The next browser step for BROWSE, or None once the steps are done."""
    _, url, label = (line.split(" ", 2) + ["", ""])[:3]
    step = len(results)
    if step == 0:
        call = {"name": "hutch__computer_open", "arguments": {"url": url}}
    elif step == 1:
        call = {"name": "hutch__computer_snapshot", "arguments": {}}
    elif step == 2 and label:
        found = re.search(r'button [\\"]*' + re.escape(label) + r'[\\"]* \[ref=(e[0-9]+)', results[-1])
        call = {"name": "hutch__computer_click", "arguments": {"ref": found.group(1) if found else "e0"}}
    else:
        return None
    return {"words": [f"<tool_call>{json.dumps(call)}</tool_call>"], "delay": 0.0}


def _chunk(delta: dict, finish: str | None) -> bytes:
    payload = {
        "id": "chatcmpl-p0",
        "object": "chat.completion.chunk",
        "created": int(time.time()),
        "model": "p0-stub",
        "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
    }
    return f"data: {json.dumps(payload)}\n\n".encode()


class Handler(BaseHTTPRequestHandler):
    recorder: Recorder

    def log_message(self, *_args) -> None:  # keep stderr quiet
        return

    def do_GET(self) -> None:  # noqa: N802
        if self.path.endswith("/models"):
            self._json(200, {"object": "list", "data": [{"id": "p0-stub", "object": "model"}]})
            return
        self._json(404, {"error": "no route"})

    def do_POST(self) -> None:  # noqa: N802
        length = int(self.headers.get("Content-Length") or 0)
        body = json.loads(self.rfile.read(length) or b"{}")
        messages = body.get("messages", [])
        reply = plan(messages)
        self.recorder.add(
            {
                "at": time.monotonic(),
                "authorization": self.headers.get("Authorization", ""),
                "agent_header": self.headers.get("X-Hutch-Agent", ""),
                "messages": len(messages),
                "user_messages": sum(1 for m in messages if m.get("role") == "user"),
                "last_user": _script_line(_last_user(messages)),
                "stream": bool(body.get("stream")),
                "tools": len(body.get("tools") or []),
                "tool_names": _offered_tools(body),
                "roles": [m.get("role") for m in messages[-4:]],
                "reply": " ".join(reply["words"][:3])[:80],
            }
        )
        if body.get("stream"):
            self._stream(reply)
        else:
            self._complete(reply)

    def _json(self, status: int, payload: dict) -> None:
        data = json.dumps(payload).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def _complete(self, reply: dict) -> None:
        time.sleep(reply["delay"] * len(reply["words"]))
        message = {"role": "assistant", "content": " ".join(reply["words"])}
        finish = "stop"
        self._json(
            200,
            {
                "id": "chatcmpl-p0",
                "object": "chat.completion",
                "model": "p0-stub",
                "choices": [{"index": 0, "message": message, "finish_reason": finish}],
                "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15},
            },
        )

    def _stream(self, reply: dict) -> None:
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-cache")
        self.end_headers()
        try:
            for index, word in enumerate(reply["words"]):
                text = word if index == 0 else " " + word
                self.wfile.write(_chunk({"content": text}, None))
                self.wfile.flush()
                if reply["delay"]:
                    time.sleep(reply["delay"])
            self.wfile.write(_chunk({}, "stop"))
            self.wfile.write(b"data: [DONE]\n\n")
            self.wfile.flush()
        except (BrokenPipeError, ConnectionResetError):
            return


def start(port: int = 0) -> tuple[ThreadingHTTPServer, Recorder]:
    recorder = Recorder()
    handler = type("BoundHandler", (Handler,), {"recorder": recorder})
    server = ThreadingHTTPServer(("127.0.0.1", port), handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    return server, recorder


def serve_forever_cli() -> None:
    """`python3 p0_stub_model.py --serve`: print the port, serve until killed.

    The recorder is written to `--log` as one JSON line per model call, so a
    test in another language can read what the runtime sent.
    """
    import argparse
    import sys

    parser = argparse.ArgumentParser()
    parser.add_argument("--serve", action="store_true", required=True)
    parser.add_argument("--log", required=True)
    args = parser.parse_args()
    server, recorder = start()
    original = recorder.add

    def add(entry: dict) -> None:
        original(entry)
        with open(args.log, "a", encoding="utf-8") as handle:
            handle.write(json.dumps(entry) + "\n")

    recorder.add = add  # type: ignore[method-assign]
    print(server.server_address[1], flush=True)
    sys.stdin.read()
    server.shutdown()


if __name__ == "__main__":
    serve_forever_cli()
