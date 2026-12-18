#!/usr/bin/env python3
"""Load sampling and fresh-connection loopback timers for the baseline."""

from __future__ import annotations

import json
import os
import socket
import statistics
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def load_state() -> dict:
    """Sample load averages and CPU busy fraction for the pollution gate."""
    load = os.getloadavg()
    busy = _cpu_busy()
    return {
        "load1": round(load[0], 3),
        "load5": round(load[1], 3),
        "load15": round(load[2], 3),
        "load_per_cpu": round(load[0] / max(os.cpu_count() or 1, 1), 3),
        "cpu_busy_fraction": round(busy, 3),
    }


def _cpu_sample() -> tuple[int, int]:
    fields = Path("/proc/stat").read_text(encoding="utf-8").splitlines()[0].split()[1:]
    values = [int(value) for value in fields]
    idle = values[3] + (values[4] if len(values) > 4 else 0)
    return sum(values), idle


def _cpu_busy(interval: float = 0.3) -> float:
    total, idle = _cpu_sample()
    time.sleep(interval)
    total2, idle2 = _cpu_sample()
    delta = total2 - total
    return 0.0 if delta <= 0 else (delta - (idle2 - idle)) / delta


def median_p95(values: list[float]) -> dict:
    """Summarise samples with median and nearest-rank p95."""
    ordered = sorted(values)
    if not ordered:
        return {"median": None, "p95": None, "min": None, "max": None, "n": 0}
    rank = max(1, min(len(ordered), int(0.95 * len(ordered) + 0.9999)))
    return {
        "median": round(statistics.median(ordered), 3),
        "p95": round(ordered[rank - 1], 3),
        "min": round(ordered[0], 3),
        "max": round(ordered[-1], 3),
        "n": len(ordered),
    }


def request_json(
    port: int, token: str, method: str, path: str, timeout: float = 180.0, body: dict | None = None
):
    """Make a fresh loopback JSON request and return status, elapsed ms and body."""
    started = time.perf_counter()
    sock = socket.create_connection(("127.0.0.1", port), timeout=timeout)
    sock.settimeout(timeout)
    encoded = json.dumps(body).encode() if body is not None else b""
    head = (
        f"{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n"
        f"Authorization: Bearer {token}\r\nIdempotency-Key: perf-{time.time_ns()}\r\n"
        f"Content-Type: application/json\r\nContent-Length: {len(encoded)}\r\n"
        "Accept: application/json\r\nConnection: close\r\n\r\n"
    )
    try:
        sock.sendall(head.encode() + encoded)
        chunks = []
        while True:
            data = sock.recv(65536)
            if not data:
                break
            chunks.append(data)
    finally:
        sock.close()
    elapsed = (time.perf_counter() - started) * 1000.0
    raw = b"".join(chunks)
    header, _, body_bytes = raw.partition(b"\r\n\r\n")
    status = int(header.split(b" ", 2)[1]) if header else 0
    return status, elapsed, body_bytes


def sse_first_event(port: int, token: str, path: str, timeout: float = 120.0) -> float:
    """Measure time until the first complete SSE event on a fresh connection."""
    started = time.perf_counter()
    sock = socket.create_connection(("127.0.0.1", port), timeout=timeout)
    sock.settimeout(timeout)
    request = (
        f"GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n"
        f"Authorization: Bearer {token}\r\nAccept: text/event-stream\r\n"
        "Connection: close\r\n\r\n"
    )
    sock.sendall(request.encode())
    buffer = b""
    try:
        while b"\n\n" not in buffer:
            data = sock.recv(65536)
            if not data:
                break
            buffer += data
    finally:
        sock.close()
    return (time.perf_counter() - started) * 1000.0
