#!/usr/bin/env python3
"""Creator Phase 1 media benchmarks against real release binaries.

Real hutch-daemon + hutch-media host + the pinned FFmpeg, 1080p synthetic
fixtures, job completion awaited on the SSE stream (no polling). Measures:
stream-copy vs CPU vs hardware render latency, /healthz latency idle vs under
a saturating render, real-FFmpeg SSE progress fields, cancel latency, and
orphan/crash recovery (daemon shutdown and SIGKILL mid-render).

Load on a shared machine is the dominant noise, so every comparison is run as
interleaved rounds (rotating order) across daemons that are all alive at once,
and the receipt records load averages. Variants: `before` (baseline binaries),
`after` (candidate), `after_nice0` (candidate with nice disabled).

  python3 scripts/media_bench.py --daemon D --media M --out receipt.json \
      [--baseline-daemon D0 --baseline-media M0] [--runs 5]
"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from media_bench_lib import (FFMPEG, TERMINAL, Daemon, HealthSampler, Stream, ffmpeg_processes_for,
                             healthz_once, make_fixture, stats, wait_gone)

def timed_render(daemon, stream, project_id, kind, options):
    started = time.perf_counter()
    job_id = daemon.submit(project_id, kind, options)
    events = stream.until(job_id, lambda data: data["state"] in TERMINAL)
    final, finished = events[-1]
    assert final["state"] == "completed" and (final.get("verification") or {}).get("ok"), final
    progress = [(d, t) for d, t in events if d["state"] == "rendering" and d.get("fps") is not None]
    rendering_at = next((t for d, t in events if d["state"] == "rendering"), None)
    out = daemon.app_data / "workspace" / final["output"]
    return {
        "wall_ms": (finished - started) * 1000.0, "host_ms": final.get("elapsed_ms"),
        "first_progress_ms": (progress[0][1] - started) * 1000.0 if progress else None,
        "to_rendering_ms": (rendering_at - started) * 1000.0 if rendering_at else None,
        "progress_events": len(progress), "fps": progress[-1][0]["fps"] if progress else None,
        "speed": progress[-1][0]["speed"] if progress else None, "encoder": final["encoder"],
        "mode": final["mode"], "fallbacks": final["fallbacks"], "bytes": out.stat().st_size,
        "states": list(dict.fromkeys(d["state"] for d, _ in events)),
        "sse_fields": all(k in events[-1][0] for k in ("percent", "fps", "eta_seconds")),
    }


def summarize(results):
    wall = [r["wall_ms"] for r in results]
    last = results[-1]
    ready = [r["to_rendering_ms"] for r in results if r["to_rendering_ms"] is not None]
    return {"runs": len(results), "wall_ms_median": round(statistics.median(wall), 1),
            "wall_ms_min": round(min(wall), 1), "wall_ms_max": round(max(wall), 1),
            "to_rendering_ms_median": round(statistics.median(ready), 1) if ready else None,
            "fps_last": last["fps"], "speed_last": last["speed"], "encoder": last["encoder"],
            "mode": last["mode"], "fallbacks": last["fallbacks"], "bytes": last["bytes"],
            "states": last["states"], "progress_events_last": last["progress_events"],
            "sse_fields": all(r["sse_fields"] for r in results)}


def rotated(items, round_index):
    shift = round_index % len(items)
    return items[shift:] + items[:shift]


def render_benchmarks(daemon, stream, runs, hardware):
    """Interleaved rounds over every variant so load drift hits all of them."""
    hd = {"width": 1920, "height": 1080, "fps": "30/1"}
    cut = [{"type": "trim_clip", "clip_id": "clip_1", "source_in_us": 2_000_000, "source_out_us": 10_000_000}]
    cut_id = daemon.project(cut, hd)
    words = [{"text": f"w{i}", "start_us": i * 500_000, "end_us": i * 500_000 + 400_000} for i in range(16)]
    vertical = daemon.project(cut + [{"type": "set_canvas", "width": 1080, "height": 1920},
                                     {"type": "set_captions", "words": words}], None)
    cpu = {"hw": "cpu", "stream_copy": "never", "captions": "none"}
    variants = [("cut_8s_stream_copy", cut_id, "final", {"hw": "cpu", "stream_copy": "auto", "captions": "none"}),
                ("cut_8s_transcode_cpu", cut_id, "final", cpu),
                ("vertical_9x16_captions_cpu", vertical, "final", {**cpu, "captions": "burn"}),
                ("proxy_640w_cpu", cut_id, "proxy", {"hw": "cpu", "preview_max_width": 640})]
    if hardware:
        variants += [("cut_8s_transcode_hw_auto", cut_id, "final", {**cpu, "hw": "auto"}),
                     ("vertical_9x16_captions_hw_auto", vertical, "final", {**cpu, "hw": "auto", "captions": "burn"})]
    cold = timed_render(daemon, stream, *variants[0][1:])  # first render on a fresh app-data
    for _, project_id, kind, options in variants:
        timed_render(daemon, stream, project_id, kind, options)  # warm-up
    samples = {name: [] for name, *_ in variants}
    for round_index in range(runs):
        for name, project_id, kind, options in rotated(variants, round_index):
            samples[name].append(timed_render(daemon, stream, project_id, kind, options))
    out = {name: summarize(results) for name, results in samples.items()}
    out["cold_first_render"] = {"wall_ms": round(cold["wall_ms"], 1), "to_rendering_ms": round(cold["to_rendering_ms"], 1)}
    copy, cpu_ms = out["cut_8s_stream_copy"]["wall_ms_median"], out["cut_8s_transcode_cpu"]["wall_ms_median"]
    out["ratios"] = {"transcode_cpu_over_stream_copy": round(cpu_ms / copy, 2)}
    if hardware:
        out["ratios"]["transcode_cpu_over_hw_auto"] = round(cpu_ms / out["cut_8s_transcode_hw_auto"]["wall_ms_median"], 2)
    return out


def healthz_under_render(daemon, stream, project_id):
    sampler = HealthSampler(daemon.port)
    job_id = daemon.submit(project_id, "final", {"hw": "cpu", "stream_copy": "never", "captions": "none"})
    stream.until(job_id, lambda d: d["state"] == "rendering" and d.get("fps") is not None)
    sampler.start()
    stream.until(job_id, lambda d: d["state"] in TERMINAL)
    return sampler.finish()


def compare(variants, rounds, copies=3):
    """Before/after, interleaved: startup latency and /healthz idle vs under a saturating render.

    Raw per-round values are kept so consistency across rounds can be checked."""
    hd = {"width": 1920, "height": 1080, "fps": "30/1"}
    cut = [{"type": "trim_clip", "clip_id": "clip_1", "source_in_us": 2_000_000, "source_out_us": 10_000_000}]
    copy_options = {"hw": "cpu", "stream_copy": "auto", "captions": "none"}
    state = {}
    for label, daemon in variants:
        stream = Stream(daemon.port)
        copy_id, full_id = daemon.project(cut, hd), daemon.project([], hd)
        timed_render(daemon, stream, copy_id, "final", copy_options)  # fills the engine cache
        state[label] = {"daemon": daemon, "stream": stream, "copy": copy_id, "full": full_id,
                        "ready": [], "wall": [], "idle": [], "loaded": [], "rounds": []}
    for round_index in range(rounds):
        for label, _ in rotated(variants, round_index):
            v = state[label]
            for _ in range(50):
                healthz_once(v["daemon"].port)
            idle = HealthSampler(v["daemon"].port)
            idle.start()
            time.sleep(0.4)
            idle_samples = idle.finish()
            runs = [timed_render(v["daemon"], v["stream"], v["copy"], "final", copy_options) for _ in range(copies)]
            loaded_samples = healthz_under_render(v["daemon"], v["stream"], v["full"])
            v["ready"] += [r["to_rendering_ms"] for r in runs]
            v["wall"] += [r["wall_ms"] for r in runs]
            v["idle"] += idle_samples
            v["loaded"] += loaded_samples
            v["rounds"].append({"load_avg_1m": round(os.getloadavg()[0], 1), "idle_p50_ms": stats(idle_samples)["p50_ms"],
                                "loaded_p50_ms": stats(loaded_samples)["p50_ms"], "loaded_p99_ms": stats(loaded_samples)["p99_ms"],
                                "to_rendering_ms_median": round(statistics.median(r["to_rendering_ms"] for r in runs), 1)})
    out = {}
    for label, v in state.items():
        out[label] = {"stream_copy_8s_to_rendering_ms_median": round(statistics.median(v["ready"]), 1),
                      "stream_copy_8s_to_rendering_ms_samples": [round(x, 1) for x in v["ready"]],
                      "stream_copy_8s_wall_ms_median": round(statistics.median(v["wall"]), 1),
                      "healthz_idle": stats(v["idle"]), "healthz_during_cpu_render": stats(v["loaded"]),
                      "per_round": v["rounds"]}
    return out


def lifecycle_checks(daemon_bin, media_bin, workdir: Path):
    """Real-FFmpeg cancel, graceful shutdown and SIGKILL-the-daemon recovery."""
    receipt = {}
    app_data = workdir / "lifecycle"
    app_data.mkdir()
    daemon = Daemon(daemon_bin, media_bin, app_data)
    make_fixture(app_data / "workspace" / "hd.mp4", 20)
    stream = Stream(daemon.port)
    project = daemon.project([], {"width": 1920, "height": 1080, "fps": "30/1"})
    slow = {"hw": "cpu", "stream_copy": "never", "captions": "none"}

    job = daemon.submit(project, "final", slow)
    stream.until(job, lambda d: d["state"] == "rendering" and d.get("fps") is not None)
    receipt["ffmpeg_running_before_cancel"] = len(ffmpeg_processes_for(app_data)) > 0
    began = time.perf_counter()
    daemon.call("POST", f"/v1/media/jobs/{job}/cancel", {})
    stream.until(job, lambda d: d["state"] in TERMINAL)
    receipt["cancel_to_terminal_ms"] = round((time.perf_counter() - began) * 1000.0, 1)
    receipt["cancel_orphan_ffmpeg"] = wait_gone(app_data)
    receipt["cancel_scratch_removed"] = not (app_data / "media" / "tmp" / job).exists()

    job = daemon.submit(project, "final", slow)
    stream.until(job, lambda d: d["state"] == "rendering" and d.get("fps") is not None)
    began = time.perf_counter()
    daemon.stop()
    receipt["shutdown_while_rendering_ms"] = round((time.perf_counter() - began) * 1000.0, 1)
    receipt["shutdown_exit_code"] = daemon.proc.returncode
    receipt["shutdown_orphan_ffmpeg"] = wait_gone(app_data)
    receipt["shutdown_scratch_removed"] = not (app_data / "media" / "tmp" / job).exists()

    daemon = Daemon(daemon_bin, media_bin, app_data)
    stream = Stream(daemon.port)
    job = daemon.submit(project, "final", slow)
    stream.until(job, lambda d: d["state"] == "rendering" and d.get("fps") is not None)
    daemon.stop(kill=True)
    receipt["sigkill_daemon_orphan_ffmpeg"] = wait_gone(app_data)
    left = (app_data / "media" / "tmp" / job).exists()
    daemon = Daemon(daemon_bin, media_bin, app_data)  # restart on the same app-data
    stream = Stream(daemon.port)
    tiny = daemon.project([{"type": "trim_clip", "clip_id": "clip_1", "source_in_us": 0, "source_out_us": 1_000_000}],
                          {"width": 1920, "height": 1080, "fps": "30/1"})
    stream.until(daemon.submit(tiny, "preview", {"hw": "cpu"}), lambda d: d["state"] in TERMINAL)
    receipt["sigkill_scratch_left_before_restart"] = left
    receipt["sigkill_scratch_swept_after_restart"] = not (app_data / "media" / "tmp" / job).exists()
    daemon.stop()
    return receipt


def verdict(receipt):
    life = receipt["lifecycle"]
    orphans = life["cancel_orphan_ffmpeg"] or life["shutdown_orphan_ffmpeg"] or life["sigkill_daemon_orphan_ffmpeg"]
    return (not orphans and life["cancel_scratch_removed"] and life["shutdown_scratch_removed"]
            and life["sigkill_scratch_swept_after_restart"] and life["shutdown_exit_code"] == 0)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--daemon", required=True)
    parser.add_argument("--media", required=True)
    parser.add_argument("--baseline-daemon")
    parser.add_argument("--baseline-media")
    parser.add_argument("--out", required=True)
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--compare-rounds", type=int, default=6)
    args = parser.parse_args()
    workdir = Path(tempfile.mkdtemp(prefix="hutch-media-bench-", dir=os.environ.get("HUTCH_BENCH_DIR")))
    receipt = {"host": {"cpus": os.cpu_count(), "load_avg_start": os.getloadavg(),
                        "ffmpeg": subprocess.run([FFMPEG, "-version"], capture_output=True, text=True).stdout.split("\n")[0]},
               "status": "failed"}
    daemons = []
    try:
        variants = [("after", Daemon(args.daemon, args.media, workdir / "after")),
                    ("after_nice0", Daemon(args.daemon, args.media, workdir / "after_nice0", {"nice": 0}))]
        if args.baseline_daemon:
            variants.insert(0, ("before", Daemon(args.baseline_daemon, args.baseline_media, workdir / "before")))
        daemons = [daemon for _, daemon in variants]
        for daemon in daemons:
            make_fixture(daemon.app_data / "workspace" / "hd.mp4", 20)
        main_daemon = dict(variants)["after"]
        status, view = main_daemon.call("GET", "/v1/media/status")
        hardware = view["engine"].get("hardware_candidates", [])
        receipt["engine"] = {"pinned": view["engine"]["pin"]["pinned"], "hardware_candidates": hardware,
                             "child_priority": view["engine"].get("child_priority")}
        receipt["render"] = render_benchmarks(main_daemon, Stream(main_daemon.port), args.runs, bool(hardware))
        receipt["before_after"] = compare(variants, args.compare_rounds)
        for daemon in daemons:
            daemon.stop()
        daemons = []
        receipt["lifecycle"] = lifecycle_checks(args.daemon, args.media, workdir)
        receipt["status"] = "passed" if verdict(receipt) else "failed"
    except Exception as error:  # noqa: BLE001 - report, don't hide
        receipt["error"] = f"{type(error).__name__}: {error}"
    finally:
        for daemon in daemons:
            if daemon.proc.poll() is None:
                daemon.proc.kill()
        shutil.rmtree(workdir, ignore_errors=True)
    receipt["host"]["load_avg_end"] = os.getloadavg()
    text = json.dumps(receipt, indent=2)
    print(text)
    Path(args.out).parent.mkdir(parents=True, exist_ok=True)
    Path(args.out).write_text(text + "\n", encoding="utf-8")
    return 0 if receipt["status"] == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())
