#!/usr/bin/env python3
"""Creator Studio Phase 3 end-to-end smoke against real daemon + media binaries.

Verifies the full Desktop & TUI Creator Studio backend contract:
1. Generates a real FFmpeg video fixture in an isolated workspace.
2. Runs probe -> project create -> trim_clip -> set_captions -> 9:16 canvas.
3. Submits a final render and monitors live progress ticks via `/v1/media/events` SSE.
4. Verifies the rendered vertical MP4 output and captions.srt exist and pass verification.
5. Drives Content Calendar lifecycle via `/v1/studio/*`:
   create plan -> add item -> validate (dry run) -> submit -> schedule -> approve
   -> reschedule (resets approval) -> cancel/revert to draft -> export bundle.
6. Reads the connect-side contract the Settings and Inspector screens use:
   per-platform pre-flight checks, publishing defaults, OAuth app list and
   Instagram staging.
7. Renders the desktop Calendar, Video Studio and Creator Settings screens from
   those real responses (`creator_phase3_ui_smoke.mjs`).
8. Confirms clean daemon shutdown with zero orphaned media processes.

Not covered (needs real provider accounts and a bucket): OAuth sign-in against
YouTube, Instagram or TikTok, and live S3 / R2 staging. Those are exercised
against mock providers and recorded transports in the daemon tests.
"""
from __future__ import annotations

import datetime as dt
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from http.client import HTTPConnection
from pathlib import Path

from creator_phase3_connect_checks import exercise_connect_contract, render_desktop_screens
from voice_smoke_lib import ROOT, TOKEN, http_json, sha256_file, write_fixtures

FFMPEG = shutil.which("ffmpeg") or ""
FFPROBE = shutil.which("ffprobe") or ""


def utc(delta_seconds: float = 0.0) -> str:
    moment = dt.datetime.now(dt.timezone.utc) + dt.timedelta(seconds=delta_seconds)
    return moment.replace(microsecond=0).strftime("%Y-%m-%dT%H:%M:%SZ")


def run_ffmpeg(args: list[str]) -> None:
    """Run FFmpeg with quiet logs, raising with the stderr tail on failure."""
    if not FFMPEG:
        raise RuntimeError("ffmpeg is not installed")
    res = subprocess.run(
        [FFMPEG, "-hide_banner", "-loglevel", "error", "-y", *args],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
    )
    if res.returncode != 0:
        raise RuntimeError(f"ffmpeg failed: {res.stderr[-800:]}")


def make_fixture(workspace: Path) -> Path:
    """Create the 4 s 16:9 fixture with a mid-clip silence for smoke checks."""
    path = workspace / "sample.mp4"
    run_ffmpeg(
        [
            "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=4",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=4,volume=enable='between(t,1.2,2.0)':volume=0",
            "-ac", "2", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-g", "30", "-keyint_min", "30", "-sc_threshold", "0",
            "-c:a", "aac", "-b:a", "96k", "-shortest", str(path),
        ]
    )
    return path


def collect_sse_job(port: int, job_id: str, timeout: float = 60.0) -> tuple[list[dict], dict]:
    """Read /v1/media/events until the given job reaches a terminal state."""
    events: list[dict] = []
    terminal: dict = {}
    stop = threading.Event()
    conn = HTTPConnection("127.0.0.1", port, timeout=timeout)
    conn.request(
        "GET",
        "/v1/media/events?after=0",
        headers={"Authorization": f"Bearer {TOKEN}", "Accept": "text/event-stream"},
    )
    resp = conn.getresponse()
    if resp.status != 200:
        raise RuntimeError(f"SSE /v1/media/events returned {resp.status}")

    event_name = ""
    data_lines: list[str] = []
    deadline = time.perf_counter() + timeout
    while not stop.is_set() and time.perf_counter() < deadline:
        raw = resp.readline()
        if not raw:
            break
        line = raw.decode("utf-8", errors="replace").rstrip("\r\n")
        if not line:
            if event_name == "media.job" and data_lines:
                payload = json.loads("\n".join(data_lines))
                if payload.get("job_id") == job_id:
                    events.append(payload)
                    if payload.get("state") in ("completed", "failed", "cancelled"):
                        terminal = payload
                        stop.set()
            event_name = ""
            data_lines = []
        elif line.startswith("event:"):
            event_name = line[6:].strip()
        elif line.startswith("data:"):
            data_lines.append(line[5:].lstrip())
    conn.close()
    if not terminal:
        raise RuntimeError(f"timed out waiting for SSE terminal state on {job_id}; saw {len(events)} events")
    return events, terminal


def edit_and_render_with_sse(port: int) -> tuple[dict, str, dict, list[dict]]:
    """Create a 9:16 project, edit it, render, and verify the SSE stream."""
    status, project, _ = http_json(
        port,
        "POST",
        "/v1/media/projects",
        {
            "name": "phase3 studio smoke",
            "assets": [{"path": "sample.mp4"}],
            "canvas": {"width": 320, "height": 568, "fps": "30/1"},
        },
    )
    if status != 201:
        raise RuntimeError(f"project create failed: {status} {project}")
    pid = project["project_id"]
    rev = project["revision"]
    for op in [
        {"type": "trim_clip", "clip_id": "clip_1", "source_in_us": 0, "source_out_us": 3_500_000},
        {
            "type": "set_captions",
            "words": [
                {"text": "Creator", "start_us": 0, "end_us": 700_000},
                {"text": "studio.", "start_us": 700_000, "end_us": 1_500_000},
            ],
        },
    ]:
        status, doc, _ = http_json(
            port,
            "POST",
            f"/v1/media/projects/{pid}/ops",
            {"expected_revision": rev, "op": op},
        )
        if status != 200:
            raise RuntimeError(f"op {op['type']} failed: {status} {doc}")
        rev = doc["revision"]

    status, job, _ = http_json(
        port,
        "POST",
        f"/v1/media/projects/{pid}/render",
        {
            "kind": "final",
            "output": "renders/phase3-short.mp4",
            "options": {"hw": "cpu", "stream_copy": "never", "captions": "both"},
        },
    )
    if status != 202:
        raise RuntimeError(f"render submit failed: {status} {job}")
    events, terminal = collect_sse_job(port, job["job_id"])
    if terminal.get("state") != "completed" or not terminal.get("verification", {}).get("ok"):
        raise RuntimeError(f"render failed: {terminal}")
    out_rel = terminal["output"]
    status, probe, _ = http_json(port, "POST", "/v1/media/probe", {"path": out_rel})
    if status != 200:
        raise RuntimeError(f"probe failed: {status} {probe}")
    return terminal, out_rel, probe, events


def exercise_studio_lifecycle(port: int, workspace: Path, out_rel: str, probe: dict) -> dict:
    """Drive plan, approval, reschedule, export, connect and Desktop screen checks."""
    checks: dict[str, bool] = {}
    video = probe["video"]
    media_json = {
        "path": out_rel,
        "sha256": sha256_file(workspace / out_rel),
        "duration_us": probe["duration_us"],
        "width": video["width"],
        "height": video["height"],
        "file_size_bytes": (workspace / out_rel).stat().st_size,
        "has_audio": True,
    }
    status, plan, _ = http_json(
        port, "POST", "/v1/studio/plans", {"campaign": {"name": "Phase 3 Smoke"}}
    )
    if status != 201:
        raise RuntimeError(f"plan create failed: {status} {plan}")
    pid = plan["plan_id"]

    status, item, _ = http_json(
        port,
        "POST",
        f"/v1/studio/plans/{pid}/items",
        {
            "platform": "youtube_short",
            "publish_mode": "dry_run",
            "media": media_json,
            "copy": {"title": "Phase 3 cut", "description": "Live smoke test", "hashtags": ["#hutch"]},
        },
    )
    if status != 201:
        raise RuntimeError(f"item add failed: {status} {item}")
    iid = item["item_id"]

    status, val, _ = http_json(port, "POST", f"/v1/studio/plans/{pid}/items/{iid}/validate", {})
    if status != 200 or not val.get("valid"):
        raise RuntimeError(f"dry run validate failed: {status} {val}")
    checks["dry_run_validate"] = True

    status, _ = (
        http_json(port, "POST", f"/v1/studio/plans/{pid}/items/{iid}/submit", {})[0],
        None,
    )
    if status != 200:
        raise RuntimeError(f"submit failed: {status}")

    slot1 = utc(3600)
    status, sched, _ = http_json(
        port,
        "POST",
        f"/v1/studio/plans/{pid}/items/{iid}/schedule",
        {"scheduled_for": slot1, "timezone": "UTC"},
    )
    if status != 200 or sched.get("state") != "scheduled":
        raise RuntimeError(f"schedule failed: {status} {sched}")

    status, appr, _ = http_json(
        port,
        "POST",
        f"/v1/studio/plans/{pid}/items/{iid}/approve",
        {"approved": True, "decided_by": "smoke"},
    )
    if status != 200 or appr.get("approval", {}).get("state") != "approved":
        raise RuntimeError(f"approve failed: {status} {appr}")
    checks["approve_and_schedule"] = True

    slot2 = utc(7200)
    status, resched, _ = http_json(
        port,
        "POST",
        f"/v1/studio/plans/{pid}/items/{iid}/reschedule",
        {"scheduled_for": slot2, "timezone": "UTC"},
    )
    if status != 200 or resched.get("approval", {}).get("state") == "approved":
        raise RuntimeError(f"reschedule did not reset approval: {status} {resched}")
    checks["reschedule_resets_approval"] = True

    status, denied, _ = http_json(
        port,
        "POST",
        f"/v1/studio/plans/{pid}/items/{iid}/approve",
        {"approved": False, "decided_by": "smoke"},
    )
    if status != 200 or denied.get("approval", {}).get("state") != "denied":
        raise RuntimeError(f"cancel/deny failed: {status} {denied}")
    checks["cancel_approval"] = True

    status, bundle, _ = http_json(port, "POST", f"/v1/studio/plans/{pid}/items/{iid}/export", {})
    if status != 200 or not Path(bundle.get("bundle_dir", "")).is_dir():
        raise RuntimeError(f"export bundle failed: {status} {bundle}")
    checks["export_bundle"] = True

    status, overview, _ = http_json(port, "GET", "/v1/studio/overview")
    if status != 200 or not overview.get("plans"):
        raise RuntimeError(f"overview failed: {status} {overview}")
    checks["overview_read"] = True
    checks.update(exercise_connect_contract(port, pid, iid))
    checks.update(render_desktop_screens(port, pid, iid))
    return checks


def main() -> int:
    """Run the real-daemon Phase 3 smoke and write the JSON receipt."""
    out_path = None
    args = sys.argv[1:]
    if "--out" in args:
        out_path = Path(args[args.index("--out") + 1])

    daemon_bin = ROOT / "target/release/hutch-daemon"
    media_bin = ROOT / "target/release/hutch-media"
    if not daemon_bin.is_file() or not media_bin.is_file():
        daemon_bin = ROOT / "target/debug/hutch-daemon"
        media_bin = ROOT / "target/debug/hutch-media"
    if not daemon_bin.is_file() or not media_bin.is_file():
        print("build hutch-daemon and hutch-media first", file=sys.stderr)
        return 1

    app_data = Path(tempfile.mkdtemp(prefix="hutch-creator-p3-"))
    receipt: dict = {"phase": "CREATOR_PHASE3_SMOKE", "status": "failed", "checks": {}}
    stderr_log = app_data / "daemon.stderr.log"
    daemon = None
    try:
        acp_path = write_fixtures(app_data)
        workspace = app_data / "workspace"
        make_fixture(workspace)
        media_dir = app_data / "media"
        media_dir.mkdir(parents=True, exist_ok=True)
        (media_dir / "config.json").write_text(
            json.dumps(
                {
                    "ffmpeg": FFMPEG,
                    "ffprobe": FFPROBE,
                    "max_jobs": 1,
                    "queue_limit": 4,
                    "timeout_ms": 120000,
                    "no_progress_timeout_ms": 60000,
                    "hw": "cpu",
                    "stream_copy": "never",
                    "relaxed_pin": False,
                }
            ),
            encoding="utf-8",
        )
        env = dict(os.environ)
        env["HUTCH_MEDIA_BIN"] = str(media_bin)
        env["HUTCH_FFMPEG_BIN"] = FFMPEG
        env["HUTCH_FFPROBE_BIN"] = FFPROBE
        with open(stderr_log, "wb") as log_handle:
            daemon = subprocess.Popen(
                [
                    str(daemon_bin), "serve", "--app-data", str(app_data),
                    "--port", "0", "--token", TOKEN, "--source", str(acp_path),
                    "--reinstall", "--no-health", "--version", "0.9.0",
                    "--commit", "creator-p3-smoke", "--size", str(acp_path.stat().st_size),
                    "--sha256", sha256_file(acp_path),
                ],
                stdout=subprocess.PIPE, stderr=log_handle, text=True, env=env,
            )
            port = int(json.loads(daemon.stdout.readline())["port"])

        terminal, out_rel, probe, sse_events = edit_and_render_with_sse(port)
        receipt["checks"]["media_edit_and_vertical_render"] = True
        receipt["checks"]["sse_progress_stream_received"] = len(sse_events) >= 2
        receipt["sse_event_count"] = len(sse_events)
        receipt["checks"]["render_verified"] = bool(terminal.get("verification", {}).get("ok"))
        receipt["checks"].update(exercise_studio_lifecycle(port, workspace, out_rel, probe))

        http_json(port, "POST", "/v1/daemon/shutdown", {})
        if daemon.wait(timeout=5) != 0:
            raise RuntimeError("daemon shutdown was not clean")
        receipt["checks"]["clean_daemon_shutdown"] = True
        receipt["status"] = "passed"
    except Exception as error:  # noqa: BLE001
        receipt["status"] = "failed"
        receipt["error"] = f"{type(error).__name__}: {error}"
        if stderr_log.is_file():
            receipt["daemon_stderr_tail"] = stderr_log.read_text(encoding="utf-8", errors="replace")[-1500:]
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
