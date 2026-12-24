#!/usr/bin/env python3
"""Live Creator Studio Phase 1 media smoke + benchmarks against real binaries.

Runs the real hutch-daemon + real hutch-media host + pinned FFmpeg on tiny
synthetic fixtures: probe, silence trim, splice, caption burn-in, aspect
reframe, proxy/preview, final render, verification, stream-copy vs transcode,
hardware auto fallback, mid-render cancellation, temp cleanup and /healthz
latency under active render load.
"""
from __future__ import annotations

import http.client
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from voice_smoke_lib import ROOT, TOKEN, http_json, sha256_file, wait_for, write_fixtures

FFMPEG = shutil.which("ffmpeg") or ""
FFPROBE = shutil.which("ffprobe") or ""


def run_ffmpeg(args):
    if not FFMPEG:
        raise RuntimeError("ffmpeg is not installed")
    result = subprocess.run(
        [FFMPEG, "-hide_banner", "-loglevel", "error", "-y", *args],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
    )
    if result.returncode != 0:
        raise RuntimeError(f"ffmpeg failed: {result.stderr[-800:]}")


def generate_fixtures(workspace: Path):
    run_ffmpeg([
        "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30:duration=2",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=2",
        "-ac", "2", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
        "-g", "30", "-keyint_min", "30", "-sc_threshold", "0",
        "-c:a", "aac", "-b:a", "96k", "-shortest", str(workspace / "clip_a.mp4"),
    ])
    run_ffmpeg([
        "-f", "lavfi", "-i", "color=c=blue:size=320x180:rate=30:duration=1.5",
        "-f", "lavfi", "-i", "sine=frequency=660:sample_rate=48000:duration=1.5",
        "-ac", "2", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-b:a", "96k", "-shortest", str(workspace / "clip_b.mp4"),
    ])
    run_ffmpeg([
        "-f", "lavfi", "-i", "testsrc2=size=160x90:rate=30:duration=2",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=0.6",
        "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=0.8",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=0.6",
        "-filter_complex", "[1:a][2:a][3:a]concat=n=3:v=0:a=1[a]",
        "-map", "0:v", "-map", "[a]", "-c:v", "libx264", "-preset", "ultrafast",
        "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "96k", "-ac", "2",
        "-shortest", str(workspace / "silence.mp4"),
    ])
    run_ffmpeg([
        "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=24",
        "-f", "lavfi", "-i", "sine=frequency=330:sample_rate=48000:duration=24",
        "-ac", "2", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "30",
        "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "96k", "-shortest",
        str(workspace / "long.mp4"),
    ])


def health_latency(port: int):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    started = time.perf_counter()
    conn.request("GET", "/healthz")
    response = conn.getresponse()
    response.read()
    elapsed = (time.perf_counter() - started) * 1000.0
    conn.close()
    if response.status != 200:
        raise RuntimeError(f"/healthz returned {response.status}")
    return elapsed


def create_project(port: int, assets, canvas=None):
    body = {"name": "media-smoke", "assets": [{"path": path} for path in assets]}
    if canvas:
        body["canvas"] = canvas
    status, doc, _ = http_json(port, "POST", "/v1/media/projects", body)
    if status != 201:
        raise RuntimeError(f"create project failed: {status} {doc}")
    return doc


def apply_op(port: int, project_id: str, revision: int, op: dict):
    status, doc, _ = http_json(
        port,
        "POST",
        f"/v1/media/projects/{project_id}/ops",
        {"expected_revision": revision, "op": op},
    )
    if status != 200:
        raise RuntimeError(f"op {op.get('type')} failed: {status} {doc}")
    return doc


def wait_job(port: int, job_id: str, timeout: float):
    deadline = time.perf_counter() + timeout
    last = None
    while time.perf_counter() < deadline:
        _, last, _ = http_json(port, "GET", f"/v1/media/jobs/{job_id}")
        if last and last.get("state") in ("completed", "failed", "cancelled"):
            return last
        time.sleep(0.01)
    raise RuntimeError(f"job {job_id} did not finish: {last}")


def submit_and_wait(port: int, project_id: str, body: dict, timeout: float = 60.0):
    started = time.perf_counter()
    status, job, _ = http_json(port, "POST", f"/v1/media/projects/{project_id}/render", body)
    if status != 202:
        raise RuntimeError(f"render submit failed: {status} {job}")
    terminal = wait_job(port, job["job_id"], timeout)
    elapsed = (time.perf_counter() - started) * 1000.0
    return terminal, elapsed


def benchmark_job(port: int, project_id: str, body: dict, runs: int = 3):
    samples = []
    terminal = None
    for _ in range(runs):
        terminal, elapsed = submit_and_wait(port, project_id, body)
        assert_completed(terminal, "benchmark render")
        samples.append(elapsed)
    samples.sort()
    return terminal, samples, samples[len(samples) // 2]


def probe_output(port: int, relative: str):
    status, report, _ = http_json(port, "POST", "/v1/media/probe", {"path": relative})
    if status != 200:
        raise RuntimeError(f"probe {relative} failed: {status} {report}")
    return report


def assert_completed(terminal, label):
    if terminal.get("state") != "completed":
        raise RuntimeError(f"{label} failed: {json.dumps(terminal)}")
    verification = terminal.get("verification")
    if not (isinstance(verification, dict) and verification.get("ok") is True):
        raise RuntimeError(f"{label} verification failed: {verification}")


def main():
    out_path = None
    args = sys.argv[1:]
    if "--out" in args:
        out_path = Path(args[args.index("--out") + 1])
    daemon_bin = ROOT / "target/debug/hutch-daemon"
    media_bin = ROOT / "target/debug/hutch-media"
    if not daemon_bin.is_file() or not media_bin.is_file():
        print("build binaries first: cargo build -p hutch-daemon -p hutch-media", file=sys.stderr)
        return 1
    app_data = Path(tempfile.mkdtemp(prefix="hutch-media-smoke-"))
    receipt = {"phase": "CREATOR_PHASE1", "checks": {}, "benchmarks": {}}
    stderr_log = app_data / "daemon.stderr.log"
    daemon = None
    try:
        acp_path = write_fixtures(app_data)
        workspace = app_data / "workspace"
        generate_fixtures(workspace)
        media_config = {
            "ffmpeg": FFMPEG,
            "ffprobe": FFPROBE,
            "max_jobs": 1,
            "queue_limit": 8,
            "timeout_ms": 120000,
            "no_progress_timeout_ms": 60000,
            "hw": "cpu",
            "stream_copy": "auto",
            "relaxed_pin": False,
        }
        media_dir = app_data / "media"
        media_dir.mkdir(parents=True, exist_ok=True)
        (media_dir / "config.json").write_text(json.dumps(media_config), encoding="utf-8")
        size = acp_path.stat().st_size
        digest = sha256_file(acp_path)
        env = dict(os.environ)
        env["HUTCH_MEDIA_BIN"] = str(media_bin)
        env["HUTCH_FFMPEG_BIN"] = FFMPEG
        env["HUTCH_FFPROBE_BIN"] = FFPROBE
        boot_started = time.perf_counter()
        with open(stderr_log, "wb") as log_handle:
            daemon = subprocess.Popen(
                [
                    str(daemon_bin), "serve", "--app-data", str(app_data),
                    "--port", "0", "--token", TOKEN, "--source", str(acp_path),
                    "--reinstall", "--no-health", "--version", "0.9.0",
                    "--commit", "media-smoke", "--size", str(size), "--sha256", digest,
                ],
                stdout=subprocess.PIPE, stderr=log_handle, text=True, env=env,
            )
            line = daemon.stdout.readline()
            listening = json.loads(line)
            port = int(listening["port"])
        receipt["benchmarks"]["daemon_boot_ms"] = round((time.perf_counter() - boot_started) * 1000.0, 2)

        baseline = sorted(health_latency(port) for _ in range(7))
        receipt["benchmarks"]["healthz_baseline_ms"] = [round(v, 2) for v in baseline]
        receipt["benchmarks"]["healthz_baseline_median_ms"] = round(baseline[3], 2)

        status, view, _ = http_json(port, "GET", "/v1/media/status")
        assert status == 200 and view["available"] is True, view
        engine = view["engine"]
        assert engine["pin"]["pinned"] is True, engine["pin"]
        receipt["benchmarks"]["ffmpeg_version"] = engine["ffmpeg"]["version"]
        receipt["benchmarks"]["ffmpeg_sha256"] = engine["ffmpeg"]["sha256"]
        receipt["benchmarks"]["hardware_candidates"] = engine.get("hardware_candidates", [])
        receipt["checks"]["pinned_engine_detected"] = True

        status, tool_list, _ = http_json(port, "GET", "/v1/media/tools")
        assert status == 200 and len(tool_list) >= 11, tool_list
        status, probe, _ = http_json(port, "POST", "/v1/media/probe", {"path": "clip_a.mp4"})
        assert status == 200, probe
        video = probe["video"]
        assert (video["width"], video["height"]) == (320, 180), probe
        receipt["checks"]["probe"] = True

        status, analysis, _ = http_json(port, "POST", "/v1/media/analyze", {"path": "silence.mp4"})
        assert status == 200 and analysis["silences"], analysis
        receipt["benchmarks"]["silence_intervals_detected"] = len(analysis["silences"])

        splice = create_project(port, ["clip_a.mp4", "clip_b.mp4"])
        splice_id = splice["project_id"]
        doc = apply_op(port, splice_id, 1, {
            "type": "set_captions",
            "words": [
                {"text": "Hello", "start_us": 0, "end_us": 400000},
                {"text": "hutch.", "start_us": 400000, "end_us": 800000},
            ],
        })
        doc = apply_op(port, splice_id, 2, {"type": "set_canvas", "width": 180, "height": 320})
        vertical, final_ms = submit_and_wait(port, splice_id, {
            "kind": "final", "options": {"hw": "cpu", "stream_copy": "never", "captions": "both"},
        })
        assert_completed(vertical, "vertical splice final")
        output_rel = vertical["output"]
        output_probe = probe_output(port, output_rel)
        assert (output_probe["video"]["width"], output_probe["video"]["height"]) == (180, 320), output_probe
        srt_path = workspace / output_rel.replace(".mp4", ".srt")
        ass_path = workspace / output_rel.replace(".mp4", ".ass")
        assert srt_path.is_file() and "Hello" in srt_path.read_text(encoding="utf-8")
        assert ass_path.is_file() and "Script Info" in ass_path.read_text(encoding="utf-8")
        status, verify_report, _ = http_json(port, "GET", f"/v1/media/jobs/{vertical['job_id']}/verify")
        assert status == 200 and verify_report["ok"] is True, verify_report
        receipt["benchmarks"]["final_9x16_polish_ms"] = round(final_ms, 2)
        receipt["benchmarks"]["final_9x16_host_elapsed_ms"] = vertical.get("elapsed_ms")
        receipt["checks"]["splice_caption_burn_reframe_verify"] = True

        proxy, proxy_ms = submit_and_wait(port, splice_id, {
            "kind": "proxy", "options": {"hw": "cpu", "preview_max_width": 160, "captions": "none"},
        })
        assert_completed(proxy, "proxy render")
        proxy_probe = probe_output(port, proxy["output"])
        assert proxy_probe["video"]["width"] == 160, proxy_probe
        final_size = (workspace / output_rel).stat().st_size
        proxy_size = (workspace / proxy["output"]).stat().st_size
        assert proxy_size < final_size, (proxy_size, final_size)
        receipt["benchmarks"]["proxy_ms"] = round(proxy_ms, 2)
        receipt["benchmarks"]["proxy_host_elapsed_ms"] = proxy.get("elapsed_ms")
        receipt["benchmarks"]["proxy_bytes"] = proxy_size
        receipt["benchmarks"]["final_bytes"] = final_size
        receipt["checks"]["proxy_generation"] = True

        trimmed_project = create_project(port, ["clip_a.mp4"], canvas={"width": 320, "height": 180, "fps": "30/1"})
        trimmed_id = trimmed_project["project_id"]
        apply_op(port, trimmed_id, 1, {"type": "trim_clip", "clip_id": "clip_1", "source_in_us": 1000000, "source_out_us": 2000000})
        copy_job, copy_ms = submit_and_wait(port, trimmed_id, {
            "kind": "final", "options": {"hw": "cpu", "stream_copy": "auto", "captions": "none"},
        })
        assert_completed(copy_job, "stream copy")
        assert copy_job["summary"]["mode"] == "stream_copy", copy_job["summary"]
        mid_project = create_project(port, ["clip_a.mp4"], canvas={"width": 320, "height": 180, "fps": "30/1"})
        mid_id = mid_project["project_id"]
        apply_op(port, mid_id, 1, {"type": "trim_clip", "clip_id": "clip_1", "source_in_us": 500000, "source_out_us": 1500000})
        transcode_job, transcode_ms = submit_and_wait(port, mid_id, {
            "kind": "final", "options": {"hw": "cpu", "stream_copy": "never", "captions": "none"},
        })
        assert_completed(transcode_job, "cpu transcode")
        assert transcode_job["summary"]["mode"] == "transcode", transcode_job["summary"]
        receipt["benchmarks"]["stream_copy_ms"] = round(copy_ms, 2)
        receipt["benchmarks"]["stream_copy_host_elapsed_ms"] = copy_job.get("elapsed_ms")
        receipt["benchmarks"]["transcode_cpu_ms"] = round(transcode_ms, 2)
        receipt["benchmarks"]["transcode_cpu_host_elapsed_ms"] = transcode_job.get("elapsed_ms")
        receipt["benchmarks"]["stream_copy_faster"] = copy_ms < transcode_ms
        receipt["benchmarks"]["stream_copy_vs_transcode_ratio"] = round(transcode_ms / max(copy_ms, 0.01), 2)
        receipt["checks"]["stream_copy_and_cpu_transcode"] = True

        hw_job, hw_ms = submit_and_wait(port, trimmed_id, {
            "kind": "final", "options": {"hw": "auto", "stream_copy": "never", "captions": "none"},
        })
        assert_completed(hw_job, "hw auto")
        receipt["benchmarks"]["hw_auto_ms"] = round(hw_ms, 2)
        receipt["benchmarks"]["hw_auto_encoder"] = hw_job.get("encoder")
        receipt["benchmarks"]["hw_auto_fallbacks"] = hw_job.get("fallbacks", [])
        receipt["checks"]["hardware_auto_or_cpu_fallback"] = True

        silence_project = create_project(port, ["silence.mp4"], canvas={"width": 160, "height": 90, "fps": "30/1"})
        silence_id = silence_project["project_id"]
        first_silence = analysis["silences"][0]
        apply_op(port, silence_id, 1, {
            "type": "remove_silence",
            "silences": [{"start_us": first_silence["start_us"], "end_us": first_silence["end_us"]}],
            "margin_us": 0,
        })
        cut_job, cut_ms = submit_and_wait(port, silence_id, {
            "kind": "preview", "options": {"hw": "cpu", "stream_copy": "never", "captions": "none"},
        })
        assert_completed(cut_job, "silence cut preview")
        cut_probe = probe_output(port, cut_job["output"])
        assert cut_probe["duration_us"] < 1_900_000, cut_probe
        receipt["benchmarks"]["silence_trim_preview_ms"] = round(cut_ms, 2)
        receipt["benchmarks"]["silence_trim_duration_us"] = cut_probe["duration_us"]
        receipt["checks"]["silence_trim"] = True

        long_project = create_project(port, ["long.mp4"], canvas={"width": 1280, "height": 720, "fps": "30/1"})
        long_id = long_project["project_id"]
        status, long_job, _ = http_json(port, "POST", f"/v1/media/projects/{long_id}/render", {
            "kind": "final", "options": {"hw": "cpu", "stream_copy": "never", "captions": "none"},
        })
        assert status == 202, long_job
        long_job_id = long_job["job_id"]
        rendering = wait_for(
            lambda: (lambda s: s if s.get("state") == "rendering" else None)(
                http_json(port, "GET", f"/v1/media/jobs/{long_job_id}")[1]
            ),
            timeout=5.0,
        )
        assert rendering, "long render never started"
        temp_dir = app_data / "media" / "tmp" / long_job_id
        assert temp_dir.exists(), temp_dir
        active = sorted(health_latency(port) for _ in range(12))
        receipt["benchmarks"]["healthz_active_ms"] = [round(v, 2) for v in active]
        receipt["benchmarks"]["healthz_active_median_ms"] = round(active[6], 2)
        assert active[6] < 20.0, active
        cancel_started = time.perf_counter()
        status, cancelled, _ = http_json(port, "POST", f"/v1/media/jobs/{long_job_id}/cancel", {})
        assert status == 202, cancelled
        cancel_terminal = wait_job(port, long_job_id, 10.0)
        cancel_ms = (time.perf_counter() - cancel_started) * 1000.0
        assert cancel_terminal["state"] == "cancelled", cancel_terminal
        assert cancel_ms < 2000.0, cancel_ms
        assert not temp_dir.exists(), "temp dir survived cancellation"
        assert not (workspace / "media-out" / long_id).exists() or not any(
            p.name.endswith(".mp4") for p in (workspace / "media-out" / long_id).iterdir()
        )
        receipt["benchmarks"]["cancel_to_terminal_ms"] = round(cancel_ms, 2)
        receipt["checks"]["mid_render_cancel_healthz_temp_cleanup"] = True

        for job_check in [vertical, proxy, copy_job, transcode_job, hw_job, cut_job]:
            job_dir = app_data / "media" / "tmp" / job_check["job_id"]
            assert not job_dir.exists(), f"temp dir left for {job_check['job_id']}"

        shutdown_started = time.perf_counter()
        http_json(port, "POST", "/v1/daemon/shutdown", {})
        exit_code = daemon.wait(timeout=5)
        receipt["benchmarks"]["daemon_shutdown_ms"] = round((time.perf_counter() - shutdown_started) * 1000.0, 2)
        assert exit_code == 0, exit_code
        receipt["checks"]["clean_daemon_shutdown"] = True
        receipt["status"] = "passed"
    except Exception as error:  # noqa: BLE001 - smoke script reports failure details
        receipt["status"] = "failed"
        receipt["error"] = f"{type(error).__name__}: {error}"
        if stderr_log.is_file():
            receipt["daemon_stderr_tail"] = stderr_log.read_text(encoding="utf-8", errors="replace")[-2000:]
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
