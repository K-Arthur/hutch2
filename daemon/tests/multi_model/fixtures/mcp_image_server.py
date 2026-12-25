#!/usr/bin/env python3
"""Stdio MCP fixture returning image, notice and invalid-image tool results."""

import base64
import json
import struct
import sys
import zlib


def png_bytes(width, height):
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    raw = b"".join(b"\x00" + bytes([200, 80, 40]) * width for _ in range(height))
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def emit(value):
    print(json.dumps(value), flush=True)


def reply(request_id, result):
    emit({"jsonrpc": "2.0", "id": request_id, "result": result})


def main():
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
                "serverInfo": {"name": "image-fixture", "version": "1.0.0"},
            })
        elif method == "notifications/initialized":
            continue
        elif method == "tools/list":
            reply(request_id, {"tools": [
                {"name": "snapshot", "description": "Return a contact sheet", "inputSchema": {"type": "object"}},
            ]})
        elif method == "tools/call":
            name = params.get("name", "")
            if name == "snapshot":
                encoded = base64.b64encode(png_bytes(32, 18)).decode("ascii")
                reply(request_id, {
                    "content": [
                        {"type": "text", "text": "delivery_check: contact sheet attached."},
                        {"type": "image", "mimeType": "image/png", "data": encoded, "alt": "contact sheet"},
                    ],
                    "isError": False,
                })
            elif name == "notice":
                reply(request_id, {
                    "content": [{"type": "audio", "mimeType": "audio/wav", "data": "AAAA"}],
                    "isError": False,
                })
            elif name == "broken":
                reply(request_id, {
                    "content": [{"type": "image", "mimeType": "image/svg+xml", "data": "PHN2Zz4="}],
                    "isError": False,
                })
            else:
                reply(request_id, {"content": [{"type": "text", "text": "unknown tool"}], "isError": True})


if __name__ == "__main__":
    main()
