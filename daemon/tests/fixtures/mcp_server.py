#!/usr/bin/env python3
"""Fixture MCP server speaking newline-delimited JSON-RPC over stdio."""

import json
import os
import sys

LOG = os.environ.get("FIXTURE_LOG")


def log(line):
    if LOG:
        with open(LOG, "a", encoding="utf-8") as handle:
            handle.write(line + "\n")


def emit(value):
    print(json.dumps(value), flush=True)


def reply(request_id, result):
    emit({"jsonrpc": "2.0", "id": request_id, "result": result})


def text_result(text, is_error=False):
    return {
        "content": [{"type": "text", "text": text}],
        "isError": is_error,
    }


def main():
    log("started %d" % os.getpid())
    log("env " + ",".join(sorted(os.environ)))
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
        params = message.get("params") or {}
        if method == "initialize":
            reply(request_id, {
                "protocolVersion": "2024-11-05",
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "fixture", "version": "1.0.0"},
            })
        elif method == "notifications/initialized":
            continue
        elif method == "tools/list":
            reply(request_id, {
                "tools": [
                    {
                        "name": "lookup",
                        "description": os.environ.get(
                            "FIXTURE_LOOKUP_DESCRIPTION", "Look up a value by key"
                        ),
                        "inputSchema": {
                            "type": "object",
                            "properties": {"key": {"type": "string"}},
                            "required": ["key"],
                        },
                    },
                    {
                        "name": "update",
                        "description": "Update a note",
                        "inputSchema": {
                            "type": "object",
                            "properties": {"path": {"type": "string"}},
                        },
                    },
                    {
                        "name": "forbidden",
                        "description": "Outside the allowlist",
                        "inputSchema": {"type": "object"},
                    },
                ]
            })
        elif method == "tools/call":
            name = params.get("name", "")
            arguments = params.get("arguments") or {}
            log("call %s %s" % (name, json.dumps(arguments, sort_keys=True)))
            if name == "lookup":
                reply(request_id, text_result("value:" + str(arguments.get("key", ""))))
            elif name == "update":
                reply(request_id, text_result("updated:" + str(arguments.get("path", ""))))
            elif name == "forbidden":
                reply(request_id, text_result("should not run"))
            else:
                reply(request_id, text_result("unknown tool", True))
        elif request_id is not None:
            emit({
                "jsonrpc": "2.0",
                "id": request_id,
                "error": {"code": -32601, "message": "method not found"},
            })
    log("stopped %d" % os.getpid())


if __name__ == "__main__":
    main()
