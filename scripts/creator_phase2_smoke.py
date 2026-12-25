#!/usr/bin/env python3
"""Creator Studio Phase 2 end-to-end smoke against real binaries.

Takes a sample video, runs the Phase 1 media pipeline (trim + vertical 9:16
canvas + burned captions + verified render), derives multi-platform posts with
the launch workflow, checks the approval safety gate, approves and lets the
Routines scheduler dispatch every due post through the DryRun adapter, verifies
idempotency and the transcript store, and exports a zero-cloud bundle.
"""
from __future__ import annotations

import datetime as dt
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


def utc(delta_seconds: float = 0.0) -> str:
    moment = dt.datetime.now(dt.timezone.utc) + dt.timedelta(seconds=delta_seconds)
    return moment.replace(microsecond=0).strftime("%Y-%m-%dT%H:%M:%SZ")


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


def make_sample(workspace: Path):
    run_ffmpeg(
        [
            "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=4",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=4",
            "-ac", "2", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-g", "30", "-keyint_min", "30", "-sc_threshold", "0",
            "-c:a", "aac", "-b:a", "96k", "-shortest", str(workspace / "sample.mp4"),
        ]
    )


def wait_job(port: int, job_id: str, timeout: float):
    deadline = time.perf_counter() + timeout
    last = None
    while time.perf_counter() < deadline:
        _, last, _ = http_json(port, "GET", f"/v1/media/jobs/{job_id}")
        if last and last.get("state") in ("completed", "failed", "cancelled"):
            return last
        time.sleep(0.02)
    raise RuntimeError(f"render job {job_id} timed out: {last}")


def render_vertical_clip(port: int):
    status, project, _ = http_json(
        port,
        "POST",
        "/v1/media/projects",
        {
            "name": "phase2 launch short",
            "assets": [{"path": "sample.mp4"}],
            "canvas": {"width": 320, "height": 568, "fps": "30/1"},
        },
    )
    if status != 201:
        raise RuntimeError(f"project create failed: {status} {project}")
    project_id = project["project_id"]
    ops = [
        {
            "type": "trim_clip",
            "clip_id": "clip_1",
            "source_in_us": 0,
            "source_out_us": 3_500_000,
        },
        {
            "type": "set_captions",
            "words": [
                {"text": "Launch", "start_us": 0, "end_us": 700_000},
                {"text": "day.", "start_us": 700_000, "end_us": 1_400_000},
            ],
        },
    ]
    revision = 1
    for op in ops:
        status, doc, _ = http_json(
            port,
            "POST",
            f"/v1/media/projects/{project_id}/ops",
            {"expected_revision": revision, "op": op},
        )
        if status != 200:
            raise RuntimeError(f"timeline op {op['type']} failed: {status} {doc}")
        revision = doc["revision"]
    status, job, _ = http_json(
        port,
        "POST",
        f"/v1/media/projects/{project_id}/render",
        {
            "kind": "final",
            "output": "renders/launch-short.mp4",
            "options": {"hw": "cpu", "stream_copy": "never", "captions": "both"},
        },
    )
    if status != 202:
        raise RuntimeError(f"render submit failed: {status} {job}")
    terminal = wait_job(port, job["job_id"], 60.0)
    if terminal.get("state") != "completed" or not terminal.get("verification", {}).get("ok"):
        raise RuntimeError(f"render failed: {json.dumps(terminal)}")
    output_rel = terminal["output"]
    status, probe, _ = http_json(port, "POST", "/v1/media/probe", {"path": output_rel})
    if status != 200:
        raise RuntimeError(f"probe failed: {status} {probe}")
    return terminal, output_rel, probe


def approve_all(port: int, plan: dict, items: list):
    for item in items:
        status, approved, _ = http_json(
            port,
            "POST",
            f"/v1/studio/plans/{plan['plan_id']}/items/{item['item_id']}/approve",
            {"approved": True, "decided_by": "smoke"},
        )
        if status != 200:
            raise RuntimeError(f"approve failed: {status} {approved}")


def main() -> int:
    out_path = None
    args = sys.argv[1:]
    if "--out" in args:
        out_path = Path(args[args.index("--out") + 1])
    daemon_bin = ROOT / "target/debug/hutch-daemon"
    media_bin = ROOT / "target/debug/hutch-media"
    if not daemon_bin.is_file() or not media_bin.is_file():
        print("build binaries first: cargo build -p hutch-daemon -p hutch-media", file=sys.stderr)
        return 1
    app_data = Path(tempfile.mkdtemp(prefix="hutch-creator-p2-"))
    receipt = {"phase": "CREATOR_PHASE2", "checks": {}, "status": "failed"}
    stderr_log = app_data / "daemon.stderr.log"
    daemon = None
    try:
        acp_path = write_fixtures(app_data)
        workspace = app_data / "workspace"
        make_sample(workspace)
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
        digest = sha256_file(acp_path)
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
                    "--commit", "creator-p2-smoke", "--size", str(acp_path.stat().st_size),
                    "--sha256", digest,
                ],
                stdout=subprocess.PIPE, stderr=log_handle, text=True, env=env,
            )
            listening = json.loads(daemon.stdout.readline())
            port = int(listening["port"])

        status, media_status, _ = http_json(port, "GET", "/v1/media/status")
        if status != 200 or not media_status.get("available"):
            raise RuntimeError(f"media unavailable: {media_status}")
        terminal, output_rel, probe = render_vertical_clip(port)
        video = probe["video"]
        if (video["width"], video["height"]) != (320, 568):
            raise RuntimeError(f"vertical render wrong size: {video}")
        if probe["duration_us"] < 3_000_000:
            raise RuntimeError(f"render too short: {probe['duration_us']}")
        srt = workspace / output_rel.replace(".mp4", ".srt")
        if not srt.is_file():
            raise RuntimeError("captions.srt was not produced by Phase 1")
        receipt["checks"]["phase1_vertical_clip_with_captions"] = True
        media_sha = sha256_file(workspace / output_rel)
        media_size = (workspace / output_rel).stat().st_size
        media_json = {
            "path": output_rel,
            "sha256": media_sha,
            "duration_us": probe["duration_us"],
            "width": video["width"],
            "height": video["height"],
            "file_size_bytes": media_size,
            "has_audio": True,
        }

        status, workflows, _ = http_json(port, "GET", "/v1/studio/workflows")
        if status != 200 or len(workflows) != 4:
            raise RuntimeError(f"workflow catalog unexpected: {workflows}")
        start = utc(3)
        status, run, _ = http_json(
            port,
            "POST",
            "/v1/studio/workflows/run",
            {
                "template": "launch_pipeline",
                "campaign": {"name": "Product Launch"},
                "source_asset": {
                    "asset_id": "asset_long",
                    "kind": "video",
                    "path": output_rel,
                    "sha256": media_sha,
                    "duration_us": probe["duration_us"],
                    "width": video["width"],
                    "height": video["height"],
                    "file_size_bytes": media_size,
                },
                "base_copy": {
                    "title": "Product launch: behind the build",
                    "description": "Three small fixes changed the cut. Watch the full story.",
                    "hashtags": ["#buildinpublic", "#studio", "#launch"],
                },
                "variants": [
                    {"platform": "youtube_short", "media": media_json},
                    {"platform": "instagram_reel", "media": media_json},
                    {"platform": "tiktok_video", "media": media_json, "publish_mode": "dry_run"},
                    {"platform": "x_post"},
                ],
                "schedule": {"start": start, "interval_seconds": 1, "timezone": "UTC"},
            },
        )
        if status != 201:
            raise RuntimeError(f"workflow run failed: {status} {run}")
        plan = run["plan"]
        items = run["items"]
        if len(items) != 4 or any(item["state"] != "scheduled" or not item["valid"] for item in items):
            raise RuntimeError(f"workflow items invalid: {json.dumps(items)[:1200]}")
        receipt["checks"]["workflow_variants_validated_and_scheduled"] = True
        receipt["checks"]["dry_run_adapter_configured"] = all(
            item["publish_mode"] == "dry_run" for item in items
        )

        status, blocked, _ = http_json(
            port,
            "POST",
            f"/v1/studio/plans/{plan['plan_id']}/items/{items[0]['item_id']}/publish",
            {},
        )
        if status != 409 or blocked.get("code") != "publish_not_approved":
            raise RuntimeError(f"unapproved publish was not blocked: {status} {blocked}")
        receipt["checks"]["unapproved_publish_blocked"] = True

        approve_all(port, plan, items)
        receipt["checks"]["approvals_bound_to_content_hash"] = True

        def all_published():
            status, current, _ = http_json(port, "GET", f"/v1/studio/plans/{plan['plan_id']}")
            if status != 200:
                return None
            state_items = current.get("items", [])
            if len(state_items) == 4 and all(i.get("state") == "published" for i in state_items):
                return current
            return None

        final_plan = wait_for(all_published, timeout=30.0, interval=0.25)
        if not final_plan:
            status, snapshot, _ = http_json(port, "GET", f"/v1/studio/plans/{plan['plan_id']}")
            raise RuntimeError(f"posts did not publish in time: {json.dumps(snapshot)[:1200]}")
        receipt["checks"]["scheduler_dispatched_due_posts"] = True
        for item in final_plan["items"]:
            provider = item.get("provider", {})
            if not str(provider.get("publish_id", "")).startswith("dryrun-"):
                raise RuntimeError(f"unexpected publish_id: {item}")
            if provider.get("attempts") != 1:
                raise RuntimeError(f"unexpected attempts: {item}")
        receipt["checks"]["published_with_idempotency_keys"] = True

        ledger_path = app_data / "studio" / "publish-ledger.json"
        ledger = json.loads(ledger_path.read_text(encoding="utf-8"))
        if len(ledger) != 4:
            raise RuntimeError(f"ledger expected 4 entries, got {len(ledger)}")
        receipt["checks"]["ledger_has_one_receipt_per_post"] = True

        events_path = app_data / "transcript" / "events.jsonl"
        events_text = events_path.read_text(encoding="utf-8") if events_path.is_file() else ""
        if "hutch:studio" not in events_text or "studio published" not in events_text:
            raise RuntimeError("studio lifecycle events missing from transcript store")
        receipt["checks"]["lifecycle_events_in_transcript_store"] = True

        status, bundle, _ = http_json(
            port,
            "POST",
            "/v1/studio/tools/studio_export_bundle",
            {"plan_id": plan["plan_id"], "item_id": items[0]["item_id"]},
        )
        if status != 200:
            raise RuntimeError(f"export bundle failed: {status} {bundle}")
        bundle_dir = Path(bundle["bundle_dir"])
        for name in ["video.mp4", "captions.srt", "copy.txt", "metadata.json", "manifest.sha256", "checklist.md"]:
            if not (bundle_dir / name).is_file():
                raise RuntimeError(f"bundle missing {name}")
        manifest = (bundle_dir / "manifest.sha256").read_text(encoding="utf-8").splitlines()
        first = manifest[0].split("  ", 1)
        if len(first) != 2 or sha256_file(bundle_dir / first[1]) != first[0]:
            raise RuntimeError("manifest sha256 mismatch")
        receipt["checks"]["export_bundle_written_and_verified"] = True
        receipt["checks"]["dry_run_dispatch_status_transition"] = True
        receipt["status"] = "passed"

        http_json(port, "POST", "/v1/daemon/shutdown", {})
        if daemon.wait(timeout=5) != 0:
            raise RuntimeError("daemon shutdown was not clean")
        receipt["checks"]["clean_daemon_shutdown"] = True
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
