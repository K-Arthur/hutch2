#!/usr/bin/env python3
"""Fixture Telegram Bot API speaking the real HTTP getUpdates/sendMessage protocol."""

from __future__ import annotations

import json
import socket
import threading
from urllib.parse import parse_qs


class TelegramFixture:
    def __init__(self, token: str):
        self.token = token
        self.sock = socket.socket()
        self.sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.sock.bind(("127.0.0.1", 0))
        self.sock.listen(16)
        self.port = self.sock.getsockname()[1]
        self.lock = threading.Lock()
        self.updates: list[dict] = []
        self.sent: list[dict] = []
        self.next_update = 1
        self.next_message = 1
        threading.Thread(target=self._serve, daemon=True).start()

    def _serve(self) -> None:
        while True:
            try:
                conn, _ = self.sock.accept()
            except OSError:
                return
            threading.Thread(target=self._handle, args=(conn,), daemon=True).start()

    def _handle(self, conn: socket.socket) -> None:
        conn.settimeout(3)
        data = b""
        try:
            while b"\r\n\r\n" not in data:
                chunk = conn.recv(65536)
                if not chunk:
                    return
                data += chunk
            head, body = data.split(b"\r\n\r\n", 1)
            lines = head.decode(errors="replace").split("\r\n")
            method, path, _ = lines[0].split(" ", 2)
            headers = {}
            for line in lines[1:]:
                if ":" in line:
                    name, value = line.split(":", 1)
                    headers[name.strip().lower()] = value.strip()
            length = int(headers.get("content-length", "0"))
            while len(body) < length:
                chunk = conn.recv(65536)
                if not chunk:
                    break
                body += chunk
            self._respond(conn, method, path, body[:length])
        except OSError:
            pass
        finally:
            try:
                conn.close()
            except OSError:
                pass

    def _respond(self, conn: socket.socket, method: str, path: str, body: bytes) -> None:
        path_only, _, query = path.partition("?")
        prefix = f"/bot{self.token}/"
        if not path_only.startswith(prefix):
            self._send(conn, 404, {"ok": False, "description": "unknown bot"})
            return
        action = path_only[len(prefix):]
        if action == "getUpdates":
            offset = int(parse_qs(query).get("offset", ["0"])[0])
            with self.lock:
                result = [item for item in self.updates if item["update_id"] >= offset]
            self._send(conn, 200, {"ok": True, "result": result})
        elif action == "sendMessage":
            payload = json.loads(body.decode("utf-8") or "{}")
            with self.lock:
                self.sent.append({
                    "chat_id": str(payload.get("chat_id", "")),
                    "text": str(payload.get("text", "")),
                })
                message_id = self.next_message
                self.next_message += 1
            self._send(conn, 200, {
                "ok": True,
                "result": {"message_id": message_id, "chat": {"id": payload.get("chat_id")}},
            })
        else:
            self._send(conn, 404, {"ok": False, "description": "unknown method"})

    @staticmethod
    def _send(conn: socket.socket, status: int, payload: dict) -> None:
        data = json.dumps(payload).encode("utf-8")
        reason = "OK" if status == 200 else "Not Found"
        head = (
            f"HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\n"
            f"Content-Length: {len(data)}\r\nConnection: close\r\n\r\n"
        ).encode("ascii")
        conn.sendall(head + data)

    def push(self, sender: int, chat_id: int, text: str, message_id: int | None = None) -> int:
        with self.lock:
            update_id = self.next_update
            self.next_update += 1
            if message_id is None:
                message_id = update_id
            self.updates.append({
                "update_id": update_id,
                "message": {
                    "message_id": message_id,
                    "from": {"id": sender},
                    "chat": {"id": chat_id, "type": "private"},
                    "text": text,
                },
            })
            return update_id

    def sent_texts(self, chat_id: int | None = None) -> list[str]:
        with self.lock:
            return [
                item["text"]
                for item in self.sent
                if chat_id is None or item["chat_id"] == str(chat_id)
            ]

    def stop(self) -> None:
        try:
            self.sock.close()
        except OSError:
            pass
