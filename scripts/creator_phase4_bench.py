#!/usr/bin/env python3
"""Creator Phase 4 release-binary benchmarks: probe, silence cut, lossless
trim, caption burn-in, 1080p/vertical CPU vs hardware re-encode, /healthz
during an active render, and live cancellation orphan/scratch cleanup."""
from __future__ import annotations

import argparse
import json
import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from media_bench import summarize, timed_render
from media_bench_lib import (
    FFMPEG,
    TERMINAL,
    Daemon,
    HealthSampler,
    Stream,
    ffmpeg,
    ffmpeg_processes_for,
    make_fixture,
    stats,
    wait_gone,
)

HD = {"width": 1920, "height": 1080, "fps": "30/1"}
CUT = [{"type": "trim_clip", "clip_id": "clip_1", "source_in_us": 2_000_000, "source_out_us": 10_000_000}]
WORDS = [
    {"text": f"w{i}", "start_us": i * 500_000, "end_us": i * 500_000 + 400_000}
    for i in range(16)
]
CPU = {"hw": "cpu", "stream_copy": "never", "captions": "none"}
COPY = {"hw": "cpu", "stream_copy": "auto", "captions": "none"}


def make_silence_fixture(path: Path) -> None:
    """Generate an 8 s 1080p clip with a 2 s silent gap."""
    ffmpeg(
        "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=30:duration=8",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=3",
        "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo:d=2",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=3",
        "-filter_complex", "[1:a][2:a][3:a]concat=n=3:v=0:a=1[a]",
        "-map", "0:v", "-map", "[a]", "-t", "8",
        "-c:v", "libx264", "-preset", "veryfast", "-crf", "23",
        "-pix_fmt", "yuv420p", "-g", "30", "-keyint_min", "30",
        "-sc_threshold", "0", "-c:a", "aac", "-b:a", "128k", "-ac", "2",
        str(path),
    )


def timed_call(daemon, method: str, path: str, body, runs: int = 5):
    """Time one HTTP call `runs` times and return samples plus the last response."""
    samples = []
    value = None
    for _ in range(runs):
        started = time.perf_counter()
        status, value = daemon.call(method, path, body)
        samples.append((time.perf_counter() - started) * 1000.0)
        assert status == 200, (status, value)
    return samples, value


def custom_project(daemon, asset: str, canvas=None, ops=None) -> str:
    """Create a project from one asset and apply optional timeline ops."""
    body = {"name": "phase4-bench", "assets": [{"path": asset}]}
    if canvas:
        body["canvas"] = canvas
    status, doc = daemon.call("POST", "/v1/media/projects", body)
    assert status == 201, doc
    for revision, op in enumerate(ops or [], start=1):
        status, applied = daemon.call(
            "POST",
            f"/v1/media/projects/{doc['project_id']}/ops",
            {"expected_revision": revision, "op": op},
        )
        assert status == 200, applied
    return doc["project_id"]


def silence_bench(daemon, stream, runs: int):
    """Benchmark silence analysis, removal timeline op and the resulting render."""
    analyze_samples, report = timed_call(
        daemon, "POST", "/v1/media/analyze", {"path": "silence.mp4"}, runs
    )
    silences = report.get("silences") or []
    assert silences, "silence fixture must detect a silence"
    started = time.perf_counter()
    project = custom_project(
        daemon,
        "silence.mp4",
        HD,
        [{"type": "remove_silence", "silences": silences, "margin_us": 50_000}],
    )
    op_ms = (time.perf_counter() - started) * 1000.0
    renders = [timed_render(daemon, stream, project, "final", COPY) for _ in range(max(1, runs - 2))]
    return {
        "analyze_ms": stats(analyze_samples),
        "silence_count": len(silences),
        "timeline_op_ms": round(op_ms, 1),
        "project_id": project,
        "render": summarize(renders),
    }


def render_matrix(daemon, stream, runs: int):
    """Build project ids and option variants for the Phase 4 render matrix."""
    cut_id = daemon.project(CUT, HD)
    vertical_id = daemon.project(
        CUT + [{"type": "set_canvas", "width": 1080, "height": 1920},
               {"type": "set_captions", "words": WORDS}],
        None,
    )
    caption_hd_id = daemon.project(CUT + [{"type": "set_captions", "words": WORDS}], HD)
    variants = [
        ("lossless_trim_copy", cut_id, "final", COPY),
        ("silence_cut_8s", None, "final", COPY),
        ("caption_burn_1080p_cpu", caption_hd_id, "final", {**CPU, "captions": "burn"}),
        ("vertical_9x16_captions_cpu", vertical_id, "final", {**CPU, "captions": "burn"}),
        ("reencode_1080p_cpu", cut_id, "final", CPU),
        ("reencode_1080p_hw_auto", cut_id, "final", {**CPU, "hw": "auto"}),
        ("vertical_9x16_captions_hw_auto", vertical_id, "final", {**CPU, "hw": "auto", "captions": "burn"}),
    ]
    return variants


def run_matrix(daemon, stream, runs: int, silence_project: str):
    """Warm up then run the render matrix in rotating order and summarize."""
    variants = render_matrix(daemon, stream, runs)
    fixed = []
    for name, project, kind, options in variants:
        project = project or silence_project
        timed_render(daemon, stream, project, kind, options)  # warm-up / cache fill
        fixed.append((name, project, kind, options))
    samples = {name: [] for name, *_ in fixed}
    for round_index in range(runs):
        shift = round_index % len(fixed)
        for name, project, kind, options in fixed[shift:] + fixed[:shift]:
            samples[name].append(timed_render(daemon, stream, project, kind, options))
    return {name: summarize(results) for name, results in samples.items()}


def health_under_render(daemon, stream):
    """Sample /healthz idle and during an active CPU render."""
    project = daemon.project([], HD)
    idle = HealthSampler(daemon.port)
    idle.start()
    time.sleep(0.6)
    idle_samples = idle.finish()
    job = daemon.submit(project, "final", CPU)
    stream.until(job, lambda data: data["state"] == "rendering" and data.get("fps") is not None)
    sampler = HealthSampler(daemon.port)
    sampler.start()
    stream.until(job, lambda data: data["state"] in TERMINAL)
    loaded = sampler.finish()
    return {"idle": stats(idle_samples), "during_render": stats(loaded)}


def cancel_check(daemon, stream, app_data: Path):
    """Cancel a live render and verify prompt exit with no orphan or scratch."""
    project = daemon.project([], HD)
    job = daemon.submit(project, "final", CPU)
    stream.until(job, lambda data: data["state"] == "rendering" and data.get("fps") is not None)
    ffmpeg_alive = len(ffmpeg_processes_for(app_data)) > 0
    started = time.perf_counter()
    status, _ = daemon.call("POST", f"/v1/media/jobs/{job}/cancel", {})
    assert status == 202
    stream.until(job, lambda data: data["state"] in TERMINAL)
    cancel_ms = (time.perf_counter() - started) * 1000.0
    return {
        "ffmpeg_running_before_cancel": ffmpeg_alive,
        "cancel_to_terminal_ms": round(cancel_ms, 1),
        "orphan_ffmpeg_after_cancel": wait_gone(app_data),
        "scratch_removed": not (app_data / "media" / "tmp" / job).exists(),
    }


def collect_benchmarks(daemon, workdir: Path, runs: int, receipt: dict) -> None:
    """Run every Phase 4 media benchmark and fill `receipt`."""
    workspace = daemon.app_data / "workspace"
    make_fixture(workspace / "hd.mp4", 20)
    make_silence_fixture(workspace / "silence.mp4")
    stream = Stream(daemon.port)
    _, view = daemon.call("GET", "/v1/media/status")
    receipt["engine"] = {
        "pinned": view["engine"]["pin"]["pinned"],
        "hardware_candidates": view["engine"].get("hardware_candidates", []),
        "child_priority": view["engine"].get("child_priority"),
        "scratch_dir": view.get("config", {}).get("scratch_dir"),
    }
    probe_samples, _ = timed_call(daemon, "POST", "/v1/media/probe", {"path": "hd.mp4"}, 7)
    receipt["probe_ms"] = stats(probe_samples[2:])
    silence = silence_bench(daemon, stream, runs)
    receipt["silence_cut"] = silence
    silence_project = silence.pop("project_id")
    receipt["renders"] = run_matrix(daemon, stream, runs, silence_project)
    receipt["healthz"] = health_under_render(daemon, stream)
    receipt["cancel"] = cancel_check(daemon, stream, daemon.app_data)
    receipt["status"] = "passed"


def main() -> int:
    """Run all Phase 4 video benchmarks and write the JSON receipt."""
    parser = argparse.ArgumentParser()
    parser.add_argument("--daemon", default="target/release/hutch-daemon")
    parser.add_argument("--media", default="target/release/hutch-media")
    parser.add_argument("--out", required=True)
    parser.add_argument("--runs", type=int, default=3)
    args = parser.parse_args()
    workdir = Path(tempfile.mkdtemp(prefix="hutch-phase4-bench-", dir=os.environ.get("HUTCH_BENCH_DIR")))
    receipt = {"status": "failed", "host": {
        "cpus": os.cpu_count(), "load_avg_start": os.getloadavg(), "ffmpeg": FFMPEG}}
    daemon = None
    try:
        daemon = Daemon(args.daemon, args.media, workdir / "app")
        collect_benchmarks(daemon, workdir, args.runs, receipt)
    except Exception as error:  # noqa: BLE001 - report, do not hide
        receipt["error"] = f"{type(error).__name__}: {error}"
    finally:
        if daemon is not None and daemon.proc.poll() is None:
            daemon.proc.kill()
        shutil.rmtree(workdir, ignore_errors=True)
    receipt["host"]["load_avg_end"] = os.getloadavg()
    text = json.dumps(receipt, indent=2)
    Path(args.out).parent.mkdir(parents=True, exist_ok=True)
    Path(args.out).write_text(text + "\n", encoding="utf-8")
    print(text)
    return 0 if receipt["status"] == "passed" else 1


if __name__ == "__main__":
    raise SystemExit(main())
