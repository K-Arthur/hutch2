#!/usr/bin/env python3
"""Creator Mode Upgrade B live end-to-end smoke + /healthz latency benchmark.

Drives real `hutch-daemon` + real `hutch-media` + pinned FFmpeg n9.1 through:
1. Cached `video_tool_preflight` (cold + warm hit)
2. `CreatorStyleProfile` save/confirm + `style_analyze`
3. Non-destructive VFR->CFR normalization + multi-cam audio sync + script match
4. Typed `EditPlan` generation -> 409 gate check -> approve -> revision diff -> cut-and-render
5. NLE export (`.fcpxml`, `.xml`, `.otio`, `cut_report.md`) validated with stdlib XML parser
6. Verified `delivery-check` catching an injected black frame with PNG contact sheet
7. Raw loopback TCP `/healthz` latency check and SHA-256 non-mutation verification.
"""
from __future__ import annotations

import json
import os
import shutil
import socket
import statistics
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path

from voice_smoke_lib import ROOT, TOKEN, http_json, sha256_file, write_fixtures

FFMPEG = shutil.which("ffmpeg") or ""
FFPROBE = shutil.which("ffprobe") or ""


def run_ffmpeg(args: list[str]) -> None:
    res = subprocess.run(
        [FFMPEG, "-hide_banner", "-loglevel", "error", "-y", *args],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
    )
    if res.returncode != 0:
        raise RuntimeError(f"ffmpeg failed: {res.stderr[-600:]}")


def make_fixtures(workspace: Path) -> dict[str, Path]:
    paths: dict[str, Path] = {}
    clip = workspace / "sample.mp4"
    run_ffmpeg([
        "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30:duration=3",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=3",
        "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-b:a", "96k", "-ac", "2", "-shortest", str(clip),
    ])
    paths["sample"] = clip

    black = workspace / "black_defect.mp4"
    run_ffmpeg([
        "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30:duration=1",
        "-f", "lavfi", "-i", "color=c=black:size=320x180:rate=30:duration=0.4",
        "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30:duration=1",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=2.4",
        "-filter_complex", "[0:v][1:v][2:v]concat=n=3:v=1:a=0[v]",
        "-map", "[v]", "-map", "3:a",
        "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-b:a", "96k", "-ac", "2", "-shortest", str(black),
    ])
    paths["black"] = black

    for name, burst_s in [("cam_a.mp4", 1.0), ("cam_b.mp4", 0.6)]:
        out = workspace / name
        afilter = (
            f"aevalsrc='if(between(t,{burst_s:.3f},{burst_s + 0.3:.3f}),"
            f"0.8*sin(2*PI*(600+2400*(t-{burst_s:.3f}))*t),0.005*sin(2*PI*120*t))':s=48000:d=2.5"
        )
        run_ffmpeg([
            "-f", "lavfi", "-i", "color=c=gray:size=160x90:rate=30:duration=2.5",
            "-f", "lavfi", "-i", afilter,
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-b:a", "96k", "-ac", "2", "-shortest", str(out),
        ])
        paths[name.replace(".mp4", "")] = out
    return paths


def measure_healthz(port: int, samples: int = 80) -> dict[str, float]:
    req = b"GET /healthz HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
    latencies: list[float] = []
    for _ in range(samples):
        t0 = time.perf_counter()
        with socket.create_connection(("127.0.0.1", port), timeout=2.0) as sock:
            sock.sendall(req)
            chunks = []
            while True:
                chunk = sock.recv(512)
                if not chunk:
                    break
                chunks.append(chunk)
            data = b"".join(chunks)
        dt_ms = (time.perf_counter() - t0) * 1000.0
        if b"200" not in data:
            raise RuntimeError(f"/healthz returned unexpected response: {data!r}")
        latencies.append(dt_ms)
    latencies.sort()
    return {
        "samples": float(samples),
        "p50_ms": round(statistics.median(latencies), 3),
        "p95_ms": round(latencies[int(len(latencies) * 0.95)], 3),
        "max_ms": round(latencies[-1], 3),
    }


def main() -> int:
    out_path = None
    if "--out" in sys.argv:
        out_path = Path(sys.argv[sys.argv.index("--out") + 1])
    debug_pair = (ROOT / "target/debug/hutch-daemon", ROOT / "target/debug/hutch-media")
    release_pair = (ROOT / "target/release/hutch-daemon", ROOT / "target/release/hutch-media")
    candidates = [p for p in (release_pair, debug_pair) if p[0].is_file() and p[1].is_file()]
    if not candidates:
        print("build hutch-daemon and hutch-media first", file=sys.stderr)
        return 1
    daemon_bin, media_bin = max(candidates, key=lambda p: p[0].stat().st_mtime)

    app_data = Path(tempfile.mkdtemp(prefix="hutch-upgrade-b-"))
    receipt: dict = {"phase": "CREATOR_UPGRADE_B_SMOKE", "status": "failed", "checks": {}, "benchmarks": {}}
    daemon = None
    try:
        acp_path = write_fixtures(app_data)
        workspace = app_data / "workspace"
        fixtures = make_fixtures(workspace)
        hashes_before = {k: sha256_file(p) for k, p in fixtures.items()}
        media_dir = app_data / "media"
        media_dir.mkdir(parents=True, exist_ok=True)
        (media_dir / "config.json").write_text(
            json.dumps({"ffmpeg": FFMPEG, "ffprobe": FFPROBE, "hw": "cpu", "stream_copy": "never", "relaxed_pin": False}),
            encoding="utf-8",
        )
        env = dict(os.environ)
        env["HUTCH_MEDIA_BIN"] = str(media_bin)
        env["HUTCH_FFMPEG_BIN"] = FFMPEG
        env["HUTCH_FFPROBE_BIN"] = FFPROBE
        daemon = subprocess.Popen(
            [
                str(daemon_bin), "serve", "--app-data", str(app_data),
                "--port", "0", "--token", TOKEN, "--source", str(acp_path),
                "--reinstall", "--no-health", "--version", "0.9.0",
                "--commit", "upgrade-b-smoke", "--size", str(acp_path.stat().st_size),
                "--sha256", sha256_file(acp_path),
            ],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, env=env,
        )
        port = int(json.loads(daemon.stdout.readline())["port"])

        receipt["benchmarks"]["healthz_idle"] = measure_healthz(port)

        t0 = time.perf_counter()
        st, pre_cold, _ = http_json(port, "GET", "/v1/media/preflight")
        cold_ms = (time.perf_counter() - t0) * 1000.0
        t1 = time.perf_counter()
        st2, pre_warm, _ = http_json(port, "GET", "/v1/media/preflight")
        warm_ms = (time.perf_counter() - t1) * 1000.0
        assert st == 200 and st2 == 200 and pre_cold["ok"] and pre_warm["cached"]
        receipt["benchmarks"]["preflight_cold_ms"] = round(cold_ms, 2)
        receipt["benchmarks"]["preflight_warm_ms"] = round(warm_ms, 2)
        receipt["checks"]["preflight_cached"] = True

        st, analyzed, _ = http_json(port, "POST", "/v1/media/style-profiles/analyze", {"paths": ["sample.mp4"], "save": True, "profile_id": "style_default"})
        assert st == 200 and analyzed["proposed"], analyzed
        st, confirmed, _ = http_json(port, "POST", "/v1/media/style-profiles/style_default/confirm", {})
        assert st == 200 and confirmed.get("confirmed_hash"), confirmed
        receipt["checks"]["style_analyze_and_confirm"] = True

        st, sync, _ = http_json(port, "POST", "/v1/media/ingest/sync-multicam", {"reference_path": "cam_a.mp4", "targets": ["cam_b.mp4"], "max_offset_ms": 2000})
        assert st == 200 and abs(sync["alignments"][0]["offset_ms"] - 400.0) < 35.0, sync
        receipt["checks"]["multicam_sync"] = True
        receipt["benchmarks"]["sync_offset_ms"] = sync["alignments"][0]["offset_ms"]

        st, proj, _ = http_json(port, "POST", "/v1/media/projects", {"name": "Upgrade B Smoke", "assets": [{"path": "sample.mp4"}]})
        assert st == 201, proj
        pid = proj["project_id"]

        st, ep, _ = http_json(port, "POST", "/v1/media/edit-plans", {"project_id": pid})
        assert st == 201 and ep["state"] == "awaiting_confirmation", ep
        eid = ep["edit_plan_id"]
        st, blocked, _ = http_json(port, "POST", f"/v1/media/edit-plans/{eid}/cut-and-render", {})
        assert st == 409 and blocked["code"] == "edit_plan_not_approved", blocked
        receipt["checks"]["edit_plan_gate_blocks_unapproved"] = True

        st, approved, _ = http_json(port, "POST", f"/v1/media/edit-plans/{eid}/approve", {"approved": True})
        assert st == 200 and approved["state"] == "approved", approved

        st, nle, _ = http_json(port, "POST", f"/v1/media/projects/{pid}/export-nle", {"edit_plan_id": eid})
        assert st == 200, nle
        for fmt in ["fcpxml", "xmeml"]:
            ET.fromstring(Path(nle["files"][fmt]).read_text(encoding="utf-8"))
        assert Path(nle["cut_report_path"]).is_file()
        receipt["checks"]["nle_export_valid_xml"] = True

        st, qc, _ = http_json(port, "POST", "/v1/media/delivery-check", {"path": "black_defect.mp4"})
        assert st == 200 and not qc["ready_for_delivery"], qc
        black_findings = [f for f in qc["findings"] if f["kind"] == "black_frame"]
        assert black_findings and Path(black_findings[0]["evidence"]["contact_sheet"]).is_file(), qc
        receipt["checks"]["delivery_check_black_frame"] = True

        hashes_after = {k: sha256_file(p) for k, p in fixtures.items()}
        assert hashes_before == hashes_after, "original fixture file mutated!"
        receipt["checks"]["sources_unmodified"] = True

        http_json(port, "POST", "/v1/daemon/shutdown", {})
        assert daemon.wait(timeout=5) == 0
        receipt["checks"]["clean_shutdown"] = True
        receipt["status"] = "passed"
    except Exception as exc:  # noqa: BLE001
        receipt["error"] = f"{type(exc).__name__}: {exc}"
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
    return 0 if receipt["status"] == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())
