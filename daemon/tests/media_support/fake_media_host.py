#!/usr/bin/env python3
"""Deterministic fake hutch-media RPC host for daemon integration tests.

Reads behaviour from <app-data>/media/test_config.json derived from this
script's installed path (<app-data>/media/bin/hutch-media).
"""
import json
import os
import sys
import threading
import time
from pathlib import Path

WRITE_LOCK = threading.Lock()


def emit(value):
    with WRITE_LOCK:
        sys.stdout.write(json.dumps(value) + "\n")
        sys.stdout.flush()


def app_data_dir():
    here = Path(__file__).resolve()
    return here.parents[2]


def load_config():
    path = app_data_dir() / "media" / "test_config.json"
    if path.is_file():
        try:
            return json.loads(path.read_text(encoding="utf-8"))
        except json.JSONDecodeError:
            return {}
    return {}


def default_probe(path):
    return {
        "path": path,
        "format_name": "mov,mp4,m4a,3gp,3g2,mj2",
        "duration_us": 2000000,
        "size_bytes": 1234,
        "bit_rate": 512000,
        "aspect_ratio": "16:9",
        "vfr": False,
        "video": {
            "codec": "h264",
            "width": 320,
            "height": 180,
            "fps": "30/1",
            "fps_value": 30.0,
            "pix_fmt": "yuv420p",
            "duration_us": 2000000,
            "frame_count": 60,
        },
        "audio": {
            "codec": "aac",
            "sample_rate": 48000,
            "channels": 2,
            "duration_us": 2000000,
        },
        "streams": [
            {"index": 0, "kind": "video", "codec": "h264", "duration_us": 2000000},
            {"index": 1, "kind": "audio", "codec": "aac", "duration_us": 2000000},
        ],
        "codecs": ["h264", "aac"],
    }


def default_verification():
    return {
        "ok": True,
        "checks": [{"name": "video_stream", "passed": True, "detail": "fake"}],
        "duration_us": 2000000,
        "width": 320,
        "height": 180,
        "has_audio": True,
        "loudness_lufs": None,
        "probe": None,
    }


def handle_one_shot(request, config):
    cmd = request.get("cmd", "")
    if cmd == "capabilities":
        if "capabilities_error" in config:
            return {"ok": False, "error": config["capabilities_error"]}
        result = config.get(
            "capabilities",
            {
                "ffmpeg": {"path": "fake", "version": "n9.1", "sha256": "0" * 64},
                "ffprobe": {"path": "fake", "version": "n9.1", "sha256": "0" * 64},
                "pin": {"expected_version": "n9.1", "pinned": True},
                "encoders": ["libx264", "aac"],
                "hwaccels": [],
            },
        )
        return {"ok": True, "result": result}
    if cmd == "probe":
        if "probe_error" in config:
            return {"ok": False, "error": config["probe_error"]}
        name = Path(request.get("path", "")).name
        probe = config.get("probe_map", {}).get(name, config.get("probe"))
        if probe is None:
            probe = default_probe(request.get("path", ""))
        else:
            probe = dict(probe)
            probe.setdefault("path", request.get("path", ""))
        return {"ok": True, "result": probe}
    if cmd == "analyze":
        if "analyze_error" in config:
            return {"ok": False, "error": config["analyze_error"]}
        result = config.get(
            "analyze",
            {
                "probe": default_probe(request.get("path", "")),
                "silences": [],
                "scenes": [],
                "transcript": {
                    "available": False,
                    "source": "none",
                    "words": [],
                    "cues": [],
                    "reason": "whisper_not_configured",
                },
            },
        )
        return {"ok": True, "result": result}
    if cmd == "verify":
        if "verify_error" in config:
            return {"ok": False, "error": config["verify_error"]}
        report = config.get("verify", default_verification())
        if "verify_ok" in config and config["verify_ok"] is False:
            report = dict(report)
            report["ok"] = False
            report["checks"] = [{"name": "duration", "passed": False, "detail": "fake mismatch"}]
        return {"ok": True, "result": report}
    if cmd == "thumbnail":
        if "thumbnail_error" in config:
            return {"ok": False, "error": config["thumbnail_error"]}
        output = Path(request["output_path"])
        output.parent.mkdir(parents=True, exist_ok=True)
        payload = b"\x89PNG\r\n\x1a\n" + b"fake-frame-" * 24
        output.write_bytes(payload)
        return {
            "ok": True,
            "result": {
                "path": request["output_path"],
                "at_us": request.get("at_us", 0),
                "size_bytes": len(payload),
                "duration_us": 2000000,
                "width": 320,
                "height": 180,
            },
        }
    if cmd == "otio":
        if request.get("direction") == "export":
            if "otio_error" in config:
                return {"ok": False, "error": config["otio_error"]}
            return {
                "ok": True,
                "result": config.get(
                    "otio_export",
                    {
                        "OTIO_SCHEMA": "Timeline.1",
                        "name": "fake",
                        "tracks": {"OTIO_SCHEMA": "Stack.1", "name": "tracks", "children": []},
                        "metadata": {"hutch": {"project_id": "prj_fake", "revision": 1}},
                    },
                ),
            }
        if "otio_import_result" in config:
            return {"ok": True, "result": config["otio_import_result"]}
        return {
            "ok": False,
            "error": {"code": "invalid_otio", "message": "fake import unsupported", "retryable": False},
        }
    return {
        "ok": False,
        "error": {"code": "unknown_command", "message": f"unknown {cmd}", "retryable": False},
    }


def write_render_outputs(request, cfg, terminal_state):
    if terminal_state != "completed":
        return [], None
    temp_dir = Path(request["temp_dir"])
    temp_dir.mkdir(parents=True, exist_ok=True)
    output = Path(request["output_path"])
    output.parent.mkdir(parents=True, exist_ok=True)
    if cfg.get("write_output", True):
        output.write_bytes(b"FAKE-MP4-" * 64)
    artifacts = []
    for artifact in cfg.get("artifacts", []):
        path = temp_dir / artifact.get("name", "captions.srt")
        path.write_text(artifact.get("content", "fake"), encoding="utf-8")
        artifacts.append({"kind": artifact.get("kind", "srt"), "path": str(path)})
    if cfg.get("missing_artifact"):
        artifacts.append({"kind": "srt", "path": str(temp_dir / "missing.srt")})
    return artifacts, str(output)


def handle_render(request):
    config = load_config()
    cfg = config.get("render", {})
    job_id = request.get("job_id", "job")
    total = int(cfg.get("total_us", request.get("project", {}).get("total_us", 2000000)))
    encoder = cfg.get("encoder", "libx264")
    mode = cfg.get("mode", "transcode")
    state_lock = threading.Lock()

    def cancel_reader():
        for line in sys.stdin:
            text = line.strip()
            if not text:
                continue
            try:
                message = json.loads(text)
            except json.JSONDecodeError:
                message = {}
            if message.get("cmd") == "cancel":
                if cfg.get("hang_on_cancel", False):
                    while True:
                        time.sleep(0.2)
                with state_lock:
                    emit({
                        "v": 1,
                        "job_id": job_id,
                        "ev": "terminal",
                        "state": "cancelled",
                        "error": None,
                        "verification": None,
                        "artifacts": [],
                        "fallbacks": [],
                        "elapsed_ms": int(time.time() * 1000) % 1000,
                        "output_path": None,
                        "summary": None,
                    })
                    os._exit(0)

    threading.Thread(target=cancel_reader, daemon=True).start()
    emit({"v": 1, "job_id": job_id, "ev": "state", "state": "probing"})
    if cfg.get("delay_probe_ms"):
        time.sleep(cfg["delay_probe_ms"] / 1000.0)
    emit({
        "v": 1,
        "job_id": job_id,
        "ev": "state",
        "state": "rendering",
        "encoder": encoder,
        "encoder_type": "software",
        "mode": mode,
        "total_us": total,
        "width": cfg.get("width", 320),
        "height": cfg.get("height", 180),
        "captions": cfg.get("captions", "none"),
        "loudnorm_lufs": cfg.get("loudnorm_lufs"),
    })
    if cfg.get("spawn_child"):
        # Stand-in for FFmpeg: a long-lived grandchild whose pid the test checks.
        import subprocess
        # Like the real host, give the child its own stdio so it never holds
        # the host's stdout pipe open.
        grandchild = subprocess.Popen(
            ["sleep", "60"],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        Path(app_data_dir(), cfg["spawn_child"]).write_text(str(grandchild.pid))
    if cfg.get("create_partial", False):
        temp_dir = Path(request["temp_dir"])
        temp_dir.mkdir(parents=True, exist_ok=True)
        (temp_dir / "partial.tmp").write_bytes(b"partial")
        output = Path(request["output_path"])
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_bytes(b"partial")
    if cfg.get("hang_forever", False):
        while True:
            time.sleep(0.2)
    steps = int(cfg.get("progress_steps", 2))
    interval = cfg.get("progress_interval_ms", 10) / 1000.0
    for index in range(1, steps + 1):
        time.sleep(interval)
        progress = int(total * index / max(steps + 1, 1))
        elapsed = max(interval * index, 0.001)
        speed = 1.2
        eta = max(total - progress, 0) / 1_000_000.0 / speed
        emit({
            "v": 1,
            "job_id": job_id,
            "ev": "progress",
            "state": "rendering",
            "progress_us": progress,
            "total_us": total,
            "percent": round(progress * 100.0 / max(total, 1), 1),
            "fps": round(index / elapsed, 1),
            "speed": speed,
            "eta_seconds": round(eta, 2),
            "encoder": encoder,
            "mode": mode,
        })
    if cfg.get("delay_terminal_ms"):
        time.sleep(cfg["delay_terminal_ms"] / 1000.0)
    terminal_state = cfg.get("terminal_state", "completed")
    artifacts, output_path = write_render_outputs(request, cfg, terminal_state)
    error = None
    if terminal_state == "failed":
        error = cfg.get(
            "error",
            {"code": "render_failed", "message": "fake render failure", "retryable": False},
        )
    verification = cfg.get("verification", default_verification()) if terminal_state == "completed" else None
    emit({
        "v": 1,
        "job_id": job_id,
        "ev": "terminal",
        "state": terminal_state,
        "error": error,
        "verification": verification,
        "artifacts": artifacts,
        "fallbacks": cfg.get("fallbacks", []),
        "elapsed_ms": cfg.get("elapsed_ms", 12),
        "output_path": output_path,
        "summary": {"fake": True, "encoder": encoder, "mode": mode},
    })


def main():
    line = sys.stdin.readline()
    if not line:
        return
    request = json.loads(line)
    if request.get("cmd") == "render":
        handle_render(request)
        return
    config = load_config()
    response = handle_one_shot(request, config)
    emit(response)


if __name__ == "__main__":
    main()
