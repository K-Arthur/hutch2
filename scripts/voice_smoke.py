#!/usr/bin/env python3
"""Live voice Phase 1 smoke test against the real daemon + voice host binaries.

Exercises: daemon boot -> lazy status -> start session -> synthetic speech ->
agent turn (fake ACP) -> streamed sentence-chunked TTS audio -> VAD barge-in
interrupt -> run cancel -> clean stop -> shutdown. Emits a JSON receipt with
measured latencies and process RSS.
"""
import hashlib
import http.client
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from voice_smoke_lib import (
    ROOT,
    TOKEN,
    SseCollector,
    child_rss_kb,
    http_json,
    sha256_file,
    wait_for,
    write_fixtures,
)



def main():
    out_path = None
    args = sys.argv[1:]
    if "--out" in args:
        out_path = Path(args[args.index("--out") + 1])
    daemon_bin = ROOT / "target/debug/hutch-daemon"
    voice_bin = ROOT / "target/debug/hutch-voice"
    if not daemon_bin.is_file() or not voice_bin.is_file():
        print("build binaries first: cargo build -p hutch-daemon -p hutch-voice", file=sys.stderr)
        return 1
    app_data = Path(tempfile.mkdtemp(prefix="hutch-voice-smoke-"))
    receipt = {"checks": {}, "benchmarks": {}, "events": []}
    stderr_log = app_data / "daemon.stderr.log"
    daemon = None
    try:
        acp_path = write_fixtures(app_data)
        size = acp_path.stat().st_size
        digest = sha256_file(acp_path)
        env = dict(os.environ)
        env.update(
            {
                "HUTCH_VOICE_BIN": str(voice_bin),
                "HUTCH_VOICE_SYNTHETIC": "1",
                "HUTCH_VOICE_SYNTHETIC_UTTERANCE": "hello hutch",
                "HUTCH_VOICE_SYNTHETIC_DELAY_MS": "250",
                "HUTCH_VOICE_SYNTHETIC_BARGE_AFTER_MS": "140",
                "HUTCH_VOICE_AEC": "off",
            }
        )
        boot_started = time.perf_counter()
        with open(stderr_log, "wb") as log_handle:
            daemon = subprocess.Popen(
                [
                    str(daemon_bin),
                    "serve",
                    "--app-data",
                    str(app_data),
                    "--port",
                    "0",
                    "--token",
                    TOKEN,
                    "--source",
                    str(acp_path),
                    "--reinstall",
                    "--no-health",
                    "--version",
                    "0.9.0",
                    "--commit",
                    "voice-smoke",
                    "--size",
                    str(size),
                    "--sha256",
                    digest,
                ],
                stdout=subprocess.PIPE,
                stderr=log_handle,
                text=True,
                env=env,
            )
            line = daemon.stdout.readline()
            boot_ms = (time.perf_counter() - boot_started) * 1000.0
            listening = json.loads(line)
            port = int(listening["port"])
            receipt["benchmarks"]["daemon_boot_ms"] = round(boot_ms, 2)

            health_latencies = []
            for _ in range(7):
                conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
                started = time.perf_counter()
                conn.request("GET", "/healthz")
                response = conn.getresponse()
                response.read()
                health_latencies.append((time.perf_counter() - started) * 1000.0)
                conn.close()
                assert response.status == 200
            health_latencies.sort()
            receipt["benchmarks"]["healthz_ms"] = [
                round(value, 2) for value in health_latencies
            ]
            receipt["benchmarks"]["healthz_median_ms"] = round(health_latencies[3], 2)

            status, view, status_ms = http_json(port, "GET", "/v1/voice/status")
            assert status == 200, view
            assert view["engine_running"] is False, view
            assert view["active_session"] is None, view
            assert child_rss_kb(daemon.pid) == 0, "voice host spawned before a session"
            receipt["checks"]["lazy_boot_no_host"] = True
            receipt["benchmarks"]["status_ms"] = round(status_ms, 2)

            session_started = time.perf_counter()
            status, created, session_ms = http_json(
                port, "POST", "/v1/voice/sessions", {"bot_id": "default"}
            )
            assert status == 201, created
            session_id = created["session_id"]
            assert created["state"] == "listening", created
            receipt["benchmarks"]["session_start_ms"] = round(session_ms, 2)
            collector = SseCollector(
                port, f"/v1/voice/sessions/{session_id}/events?after=0"
            )
            collector.start()
            time.sleep(0.05)

            states = []
            thinking_at = speaking_at = None
            deadline = time.perf_counter() + 6.0
            while time.perf_counter() < deadline:
                status, snap, _ = http_json(port, "GET", f"/v1/voice/sessions/{session_id}")
                assert status == 200, snap
                state = snap["state"]
                if not states or states[-1] != state:
                    states.append(state)
                if state == "thinking" and thinking_at is None:
                    thinking_at = (time.perf_counter() - session_started) * 1000.0
                if state == "speaking":
                    speaking_at = (time.perf_counter() - session_started) * 1000.0
                    break
                time.sleep(0.005)
            assert speaking_at is not None, f"never reached speaking: {states}"
            receipt["benchmarks"]["session_to_speaking_ms"] = round(speaking_at, 2)
            receipt["benchmarks"]["thinking_observed_ms"] = (
                round(thinking_at, 2) if thinking_at is not None else None
            )
            receipt["benchmarks"]["voice_host_rss_kb"] = child_rss_kb(daemon.pid)
            assert receipt["benchmarks"]["voice_host_rss_kb"] > 0

            recovered = wait_for(
                lambda: (lambda s: s if s["state"] == "listening" and s["epoch"] == 2 else None)(
                    http_json(port, "GET", f"/v1/voice/sessions/{session_id}")[1]
                ),
                timeout=5.0,
            )
            assert recovered, http_json(port, "GET", f"/v1/voice/sessions/{session_id}")[1]
            barge_recovered_at = (time.perf_counter() - session_started) * 1000.0
            receipt["benchmarks"]["barge_to_listening_ms"] = round(
                barge_recovered_at, 2
            )
            time.sleep(0.1)
            collector.close()
            receipt["events"] = [
                {
                    "event": item["event"],
                    "seq": item["data"].get("seq"),
                    "state": item["data"].get("state"),
                    "recv_ms": item["recv_ms"],
                }
                for item in collector.events
            ]
            names = [item["event"] for item in collector.events]
            for expected in ("voice.partial", "voice.final", "voice.state"):
                assert expected in names, names
            state_events = [
                (item["data"].get("state"), item["recv_ms"], item["data"].get("seq"))
                for item in collector.events
                if item["event"] == "voice.state"
            ]
            for expected in ("listening", "thinking", "speaking", "interrupted"):
                assert any(state == expected for state, _, _ in state_events), state_events
            seqs = [item["data"].get("seq") for item in collector.events]
            assert seqs == sorted(seqs), seqs
            receipt["checks"]["sse_state_and_transcripts"] = True

            # Speaker state to first audio / barge / recovery timing from SSE.
            def event_ms(state):
                for state_name, recv_ms, _ in state_events:
                    if state_name == state:
                        return recv_ms
                return None

            receipt["benchmarks"]["sse_first_speaking_ms"] = event_ms("speaking")
            receipt["benchmarks"]["sse_interrupted_ms"] = event_ms("interrupted")
            assert event_ms("interrupted") is not None
            assert event_ms("speaking") is not None
            assert event_ms("interrupted") >= event_ms("speaking")
            receipt["checks"]["barge_in_interrupt"] = True

            status, runs, _ = http_json(port, "GET", "/v1/runs?limit=5")
            assert status == 200
            assert runs and runs[0]["terminal"] is True, runs
            assert runs[0]["state"] in ("cancelled", "interrupted"), runs[0]["state"]
            receipt["checks"]["run_cancelled_on_barge_in"] = True

            stop_started = time.perf_counter()
            status, stopped, stop_ms = http_json(
                port, "DELETE", f"/v1/voice/sessions/{session_id}"
            )
            assert status == 202, stopped
            receipt["benchmarks"]["session_stop_ms"] = round(stop_ms, 2)
            assert wait_for(lambda: child_rss_kb(daemon.pid) == 0, timeout=3.0)
            status, view, _ = http_json(port, "GET", "/v1/voice/status")
            assert status == 200
            assert view["engine_running"] is False, view
            assert view["active_session"] is None, view
            receipt["checks"]["clean_host_release"] = True

            health_after = []
            for _ in range(5):
                conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
                started = time.perf_counter()
                conn.request("GET", "/healthz")
                response = conn.getresponse()
                response.read()
                health_after.append((time.perf_counter() - started) * 1000.0)
                conn.close()
            health_after.sort()
            receipt["benchmarks"]["healthz_after_voice_median_ms"] = round(
                health_after[2], 2
            )

            shutdown_started = time.perf_counter()
            http_json(port, "POST", "/v1/daemon/shutdown", {})
            exit_code = daemon.wait(timeout=5)
            receipt["benchmarks"]["daemon_shutdown_ms"] = round(
                (time.perf_counter() - shutdown_started) * 1000.0, 2
            )
            assert exit_code == 0, exit_code
            receipt["checks"]["clean_daemon_shutdown"] = True
            receipt["status"] = "passed"
    except Exception as error:  # noqa: BLE001 - smoke script reports failure details
        receipt["status"] = "failed"
        receipt["error"] = f"{type(error).__name__}: {error}"
        if stderr_log.is_file():
            receipt["daemon_stderr_tail"] = stderr_log.read_text(
                encoding="utf-8", errors="replace"
            )[-2000:]
        if daemon is not None and daemon.poll() is None:
            daemon.kill()
            daemon.wait(timeout=5)
    finally:
        if daemon is not None and daemon.poll() is None:
            daemon.kill()
            daemon.wait(timeout=5)
        shutil.rmtree(app_data, ignore_errors=True)

    text = json.dumps(receipt, indent=2)
    print(text)
    if out_path is not None:
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(text + "\n", encoding="utf-8")
    return 0 if receipt.get("status") == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())