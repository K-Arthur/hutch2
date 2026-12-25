"""Test doubles for the TUI smoke: a counting TCP proxy in front of the daemon and
a mock Ollama, so first-run setup can finish without a real provider."""

from __future__ import annotations

import http.server
import json
import socket
import threading
import time


class CountingProxy:
    """Forwards TCP to the daemon and records the request line of each connection."""

    def __init__(self, target_port: int) -> None:
        self.target = target_port
        self.lines: list[tuple[float, str]] = []
        self.sock = socket.socket()
        self.sock.bind(("127.0.0.1", 0))
        self.sock.listen(32)
        self.port = self.sock.getsockname()[1]
        threading.Thread(target=self._accept, daemon=True).start()

    def _accept(self) -> None:
        while True:
            try:
                client, _ = self.sock.accept()
            except OSError:
                return
            threading.Thread(target=self._serve, args=(client,), daemon=True).start()

    def _serve(self, client: socket.socket) -> None:
        upstream = socket.create_connection(("127.0.0.1", self.target))
        first = [True]

        def pump(src: socket.socket, dst: socket.socket, record: bool) -> None:
            try:
                while True:
                    data = src.recv(65536)
                    if not data:
                        break
                    if record and first[0]:
                        first[0] = False
                        self.lines.append((time.time(), data.split(b"\r\n", 1)[0].decode("latin1")))
                    dst.sendall(data)
            except OSError:
                pass
            finally:
                for s in (src, dst):
                    try:
                        s.shutdown(socket.SHUT_RDWR)
                    except OSError:
                        pass

        threading.Thread(target=pump, args=(upstream, client, False), daemon=True).start()
        pump(client, upstream, True)

    def since(self, moment: float) -> list[str]:
        return [line for at, line in self.lines if at >= moment]


class MockOllama(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args) -> None:  # noqa: D401
        return

    def _reply(self, body: dict) -> None:
        data = json.dumps(body).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self) -> None:  # noqa: N802
        self._reply({"models": [{"name": "tiny:latest", "details": {"context_length": 4096}}]})

    def do_POST(self) -> None:  # noqa: N802
        self.rfile.read(int(self.headers.get("Content-Length") or 0))
        self._reply({
            "id": "c", "model": "tiny:latest",
            "choices": [{"message": {"role": "assistant", "content": "OK"}}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 1},
        })
