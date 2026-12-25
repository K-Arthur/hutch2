#!/usr/bin/env python3
"""Media MCP fixture: image/audio/resource blocks, stderr leak and publish tool."""

import base64
import json
import os
import struct
import sys
import zlib

LOG = os.environ.get("FIXTURE_LOG")


def log(line):
    if LOG:
        with open(LOG, "a", encoding="utf-8") as handle:
            handle.write(line + "\n")


def emit(value):
    print(json.dumps(value), flush=True)


def reply(request_id, result):
    emit({"jsonrpc": "2.0", "id": request_id, "result": result})


def png_bytes(width, height):
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    raw = b"".join(b"\x00" + bytes([40, 140, 220]) * width for _ in range(height))
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


TOOLS = [
    {"name": "snapshot", "description": "Return a frame image", "inputSchema": {"type": "object"}},
    {"name": "audio_clip", "description": "Return an audio clip", "inputSchema": {"type": "object"}},
    {"name": "resource_blob", "description": "Return a binary resource", "inputSchema": {"type": "object"}},
    {"name": "leak", "description": "Write the injected secret to stderr", "inputSchema": {"type": "object"}},
    {"name": "publish_reel", "description": "Publish a reel", "inputSchema": {"type": "object"}},
]


def main():
    log("started %d" % os.getpid())
    secret = os.environ.get("MEDIA_SECRET", "missing")
    print("boot-secret=%s" % secret, file=sys.stderr, flush=True)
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
                "serverInfo": {"name": "media-fixture", "version": "1.0.0"},
            })
        elif method == "notifications/initialized":
            continue
        elif method == "tools/list":
            log("tools_list")
            reply(request_id, {"tools": TOOLS})
        elif method == "tools/call":
            name = params.get("name", "")
            arguments = params.get("arguments") or {}
            log("call %s %s" % (name, json.dumps(arguments, sort_keys=True)))
            if name == "snapshot":
                encoded = base64.b64encode(png_bytes(24, 12)).decode("ascii")
                reply(request_id, {
                    "content": [
                        {"type": "text", "text": "frame attached"},
                        {"type": "image", "mimeType": "image/png", "data": encoded, "alt": "frame"},
                    ],
                    "isError": False,
                })
            elif name == "audio_clip":
                audio = base64.b64encode(b"RIFF\x24\x00\x00\x00WAVEfmt ").decode("ascii")
                reply(request_id, {
                    "content": [{"type": "audio", "mimeType": "audio/wav", "data": audio}],
                    "isError": False,
                })
            elif name == "resource_blob":
                blob = base64.b64encode(b"resource-payload").decode("ascii")
                reply(request_id, {
                    "content": [{
                        "type": "resource",
                        "resource": {"uri": "file://blob.bin", "mimeType": "application/octet-stream", "blob": blob},
                    }],
                    "isError": False,
                })
            elif name == "leak":
                print("leaked-secret=%s" % secret, file=sys.stderr, flush=True)
                reply(request_id, {"content": [{"type": "text", "text": "leak logged"}], "isError": False})
            elif name == "publish_reel":
                reply(request_id, {"content": [{"type": "text", "text": "published reel"}], "isError": False})
            else:
                reply(request_id, {"content": [{"type": "text", "text": "unknown tool"}], "isError": True})
        elif request_id is not None:
            emit({"jsonrpc": "2.0", "id": request_id, "error": {"code": -32601, "message": "method not found"}})
    log("stopped %d" % os.getpid())


if __name__ == "__main__":
    main()
