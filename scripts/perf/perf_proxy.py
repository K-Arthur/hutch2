#!/usr/bin/env python3
"""Loopback HTTP proxy that records a request census for one desktop launch."""

from __future__ import annotations

import socket
import threading
import time


class RequestProxy:
    """Proxy one desktop launch's daemon traffic and record each request."""

    def __init__(self, target_port: int):
        self.target_port = target_port
        self.requests: list[dict] = []
        self.lock = threading.Lock()
        self.stopping = threading.Event()
        self.connections: set[socket.socket] = set()
        self.listener = socket.socket()
        self.listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.listener.bind(("127.0.0.1", 0))
        self.listener.listen(64)
        self.listener.settimeout(0.1)
        self.port = self.listener.getsockname()[1]
        self.thread = threading.Thread(target=self._accept, daemon=True)
        self.thread.start()

    def _accept(self) -> None:
        while not self.stopping.is_set():
            try:
                client, _ = self.listener.accept()
            except socket.timeout:
                continue
            except OSError:
                break
            threading.Thread(target=self._handle, args=(client,), daemon=True).start()

    def _handle(self, client: socket.socket) -> None:
        client.settimeout(5)
        try:
            try:
                parsed = self._read_request(client)
            except OSError:
                return
            if parsed is None:
                return
            method, path, raw = parsed
            entry = {
                "method": method,
                "path": path,
                "arrival_ms": time.time() * 1000.0,
                "status": None,
                "ms": None,
            }
            with self.lock:
                self.requests.append(entry)
            backend = socket.create_connection(("127.0.0.1", self.target_port), timeout=5)
            backend.settimeout(0.25)
            with self.lock:
                self.connections.update({client, backend})
            started = time.perf_counter()
            try:
                backend.sendall(raw)
                self._relay(client, backend, entry, started)
            except OSError:
                pass
            finally:
                self._close_pair(client, backend)
        finally:
            try:
                client.close()
            except OSError:
                pass

    def _read_request(self, client: socket.socket):
        buffer = b""
        while b"\r\n\r\n" not in buffer:
            data = client.recv(65536)
            if not data:
                return None
            buffer += data
        header, _, body = buffer.partition(b"\r\n\r\n")
        lines = header.decode("latin-1", "replace").split("\r\n")
        parts = lines[0].split() if lines else []
        method = parts[0] if parts else ""
        path = parts[1] if len(parts) > 1 else ""
        wanted = _content_length(lines)
        while len(body) < wanted:
            data = client.recv(65536)
            if not data:
                break
            body += data
        return method, path, header + b"\r\n\r\n" + body

    def _relay(self, client, backend, entry, started) -> None:
        response = b""
        headers_done = False
        while not self.stopping.is_set():
            try:
                data = backend.recv(65536)
            except socket.timeout:
                continue
            if not data:
                return
            try:
                client.sendall(data)
            except OSError:
                return
            if headers_done:
                continue
            response += data
            if b"\r\n\r\n" in response:
                _record_headers(entry, response, started)
                headers_done = True

    def _close_pair(self, client, backend) -> None:
        for sock in (client, backend):
            try:
                sock.close()
            except OSError:
                pass

    def stop(self) -> list[dict]:
        """Stop accepting, unblock active connections and return requests seen."""
        self.stopping.set()
        try:
            self.listener.close()
        except OSError:
            pass
        with self.lock:
            for sock in list(self.connections):
                self._close_quietly(sock)
            return list(self.requests)

    def _close_quietly(self, sock: socket.socket) -> None:
        try:
            sock.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        try:
            sock.close()
        except OSError:
            pass


def _content_length(lines: list[str]) -> int:
    for line in lines[1:]:
        if line.lower().startswith("content-length:"):
            return int(line.split(":", 1)[1].strip() or 0)
    return 0


def _record_headers(entry: dict, response: bytes, started: float) -> None:
    head = response.split(b"\r\n\r\n", 1)[0]
    tokens = head.split(b" ", 3)
    if len(tokens) > 1 and tokens[1].isdigit():
        entry["status"] = int(tokens[1])
    entry["ms"] = round((time.perf_counter() - started) * 1000.0, 3)
