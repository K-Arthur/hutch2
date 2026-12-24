#!/usr/bin/env python3
"""Helpers for scripts/media_bench.py: fixtures, /healthz sampler, a blocking SSE
reader, real-daemon lifecycle and FFmpeg orphan detection."""
from __future__ import annotations

import http.client
import json
import os
import shutil
import socket
import subprocess
import threading
import time
from pathlib import Path

from voice_smoke_lib import TOKEN, http_json, parse_sse_block, sha256_file, write_fixtures

FFMPEG = shutil.which("ffmpeg") or ""
FFPROBE = shutil.which("ffprobe") or ""
TERMINAL = ("completed", "failed", "cancelled")


def ffmpeg(*args):
    done = subprocess.run([FFMPEG, "-hide_banner", "-loglevel", "error", "-y", *args],
                          capture_output=True, text=True)
    if done.returncode:
        raise RuntimeError(done.stderr[-600:])


def make_fixture(path: Path, seconds: int):
    ffmpeg("-f", "lavfi", "-i", f"testsrc2=size=1920x1080:rate=30:duration={seconds}",
           "-f", "lavfi", "-i", f"sine=frequency=440:sample_rate=48000:duration={seconds}",
           "-ac", "2", "-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-pix_fmt", "yuv420p",
           "-g", "30", "-keyint_min", "30", "-sc_threshold", "0", "-c:a", "aac", "-b:a", "128k",
           "-shortest", str(path))


def stats(samples):
    ordered = sorted(samples)
    pick = lambda q: ordered[min(len(ordered) - 1, int(q * len(ordered)))]  # noqa: E731
    return {"n": len(ordered), "p50_ms": round(pick(0.50), 3), "p95_ms": round(pick(0.95), 3),
            "p99_ms": round(pick(0.99), 3), "max_ms": round(ordered[-1], 3)}


def healthz_once(port):
    started = time.perf_counter()
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    conn.request("GET", "/healthz")
    response = conn.getresponse()
    response.read()
    conn.close()
    if response.status != 200:
        raise RuntimeError(f"/healthz {response.status}")
    return (time.perf_counter() - started) * 1000.0


class HealthSampler(threading.Thread):
    """Samples /healthz on fresh connections until stopped; no sleep-polling of job state."""

    def __init__(self, port):
        super().__init__(daemon=True)
        self.port, self.samples, self.halt = port, [], threading.Event()

    def run(self):
        while not self.halt.is_set():
            self.samples.append(healthz_once(self.port))
            self.halt.wait(0.001)

    def finish(self):
        self.halt.set()
        self.join(timeout=5)
        return self.samples


class Stream:
    """One global SSE connection; blocks on the socket, never on a timer."""

    def __init__(self, port):
        self.sock = socket.create_connection(("127.0.0.1", port), timeout=120)
        self.sock.sendall((f"GET /v1/media/events HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {TOKEN}\r\n"
                           "Connection: close\r\n\r\n").encode())
        self.buffer = b""

    def next_event(self):
        while b"\n\n" not in self.buffer:
            chunk = self.sock.recv(65536)
            if not chunk:
                raise RuntimeError("SSE stream closed")
            self.buffer += chunk
        block, self.buffer = self.buffer.split(b"\n\n", 1)
        return parse_sse_block(block.decode("utf-8", "replace")), time.perf_counter()

    def until(self, job_id, stop):
        """Collect (event, t) for job_id until stop(data) is true."""
        seen = []
        while True:
            event, at = self.next_event()
            if event and event["data"].get("job_id") == job_id:
                seen.append((event["data"], at))
                if stop(event["data"]):
                    return seen


class Daemon:
    def __init__(self, daemon_bin, media_bin, app_data: Path, extra_config=None):
        self.app_data = app_data
        app_data.mkdir(parents=True, exist_ok=True)
        acp = write_fixtures(app_data)
        (app_data / "media").mkdir(exist_ok=True)
        (app_data / "media" / "config.json").write_text(json.dumps({
            "ffmpeg": FFMPEG, "ffprobe": FFPROBE, "max_jobs": 1, "queue_limit": 8,
            "timeout_ms": 300000, "no_progress_timeout_ms": 120000, "hw": "auto",
            "stream_copy": "auto", "relaxed_pin": False, **(extra_config or {})}), encoding="utf-8")
        env = dict(os.environ, HUTCH_MEDIA_BIN=str(media_bin), HUTCH_FFMPEG_BIN=FFMPEG, HUTCH_FFPROBE_BIN=FFPROBE)
        started = time.perf_counter()
        self.proc = subprocess.Popen(
            [str(daemon_bin), "serve", "--app-data", str(app_data), "--port", "0", "--token", TOKEN,
             "--source", str(acp), "--reinstall", "--no-health", "--version", "0.9.0",
             "--commit", "media-bench", "--size", str(acp.stat().st_size), "--sha256", sha256_file(acp)],
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, env=env)
        self.port = int(json.loads(self.proc.stdout.readline())["port"])
        self.boot_ms = (time.perf_counter() - started) * 1000.0

    def call(self, method, path, body=None):
        status, doc, _ = http_json(self.port, method, path, body, timeout=30)
        return status, doc

    def project(self, ops, canvas=None):
        body = {"name": "bench", "assets": [{"path": "hd.mp4"}]}
        if canvas:
            body["canvas"] = canvas
        status, doc = self.call("POST", "/v1/media/projects", body)
        assert status == 201, doc
        for revision, op in enumerate(ops, start=1):
            status, applied = self.call("POST", f"/v1/media/projects/{doc['project_id']}/ops",
                                        {"expected_revision": revision, "op": op})
            assert status == 200, applied
        return doc["project_id"]

    def submit(self, project_id, kind, options):
        status, job = self.call("POST", f"/v1/media/projects/{project_id}/render", {"kind": kind, "options": options})
        assert status == 202, job
        return job["job_id"]

    def stop(self, kill=False):
        if self.proc.poll() is None:
            self.proc.kill() if kill else self.call("POST", "/v1/daemon/shutdown", {})
        self.proc.wait(timeout=15)


def ffmpeg_processes_for(app_data: Path):
    marker = str(app_data).encode()
    found = []
    for entry in Path("/proc").iterdir():
        if entry.name.isdigit():
            try:
                cmdline = (entry / "cmdline").read_bytes()
            except OSError:
                continue
            if marker in cmdline and b"ffmpeg" in cmdline.split(b"\0")[0]:
                found.append(int(entry.name))
    return found


def wait_gone(app_data: Path, seconds=3.0):
    deadline = time.perf_counter() + seconds
    while time.perf_counter() < deadline and ffmpeg_processes_for(app_data):
        time.sleep(0.02)
    return ffmpeg_processes_for(app_data)
