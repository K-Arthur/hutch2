#!/usr/bin/env python3
"""Creator Studio Phase 3 TUI smoke: the real `hutch-tui` binary in a PTY against
a real `hutch-daemon`.

What it proves, from the keyboard down to the daemon:
1. `/studio` opens Creator Studio and a render started elsewhere shows up with
   live progress over SSE, then completes as verified.
2. Once nothing is rendering the TUI makes zero daemon requests (a counting TCP
   proxy sits between them).
3. The queue filters by platform and by state (YouTube / Instagram / TikTok).
4. `a` walks a post idea -> draft -> review -> scheduled -> approved, `a` on a
   post that fails pre-flight is refused before any state change, `v` reports
   pre-flight, `x` releases a scheduled slot or deletes a draft, and `e` writes
   an export bundle.

The daemon is set up with a throwaway local mock model only so first-run is
complete; no real provider, account or network is used.
"""
from __future__ import annotations

import fcntl
import http.server
import json
import os
import pty
import select
import shutil
import struct
import subprocess
import sys
import tempfile
import termios
import threading
import time
from pathlib import Path

from creator_phase3_smoke import FFMPEG, FFPROBE, run_ffmpeg, utc
from voice_smoke_lib import ROOT, TOKEN, http_json, sha256_file, write_fixtures
from creator_phase3_proxy import CountingProxy, MockOllama
from vt_screen import Screen

COLS, ROWS = 120, 40


class Tui:
    def __init__(self, env: dict[str, str]) -> None:
        self.master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", ROWS, COLS, 0, 0))
        binary = ROOT / "target/release/hutch-tui"
        if not binary.is_file():
            binary = ROOT / "target/debug/hutch-tui"
        self.proc = subprocess.Popen(
            [str(binary)], stdin=slave, stdout=slave, stderr=slave, env=env,
            close_fds=True, start_new_session=True,
        )
        os.close(slave)
        self.screen = Screen(COLS, ROWS)

    def pump(self, seconds: float) -> None:
        end = time.time() + seconds
        while time.time() < end:
            ready, _, _ = select.select([self.master], [], [], 0.05)
            if ready:
                try:
                    self.screen.feed(os.read(self.master, 65536))
                except OSError:
                    return

    def send(self, text: str, settle: float = 0.25) -> None:
        os.write(self.master, text.encode())
        self.pump(settle)

    def wait_for(self, needle: str, timeout: float = 10.0) -> bool:
        end = time.time() + timeout
        while time.time() < end:
            self.pump(0.1)
            if needle in self.screen.text():
                return True
        return False

    def seen_while(self, needle: str, timeout: float) -> bool:
        return self.wait_for(needle, timeout)

    def select_row(self, title: str) -> bool:
        marker = f"· {title} ·"
        if marker in self.screen.text():
            return True
        for key in ("k", "j"):
            for _ in range(12):
                self.send(key, 0.15)
                if marker in self.screen.text():
                    return True
        return False

    def close(self) -> None:
        try:
            self.proc.terminate()
            self.proc.wait(timeout=5)
        except Exception:  # noqa: BLE001
            self.proc.kill()
        os.close(self.master)


def start_daemon(app_data: Path) -> tuple[subprocess.Popen, int]:
    acp = write_fixtures(app_data)
    media = app_data / "media"
    media.mkdir(parents=True, exist_ok=True)
    (media / "config.json").write_text(json.dumps({
        "ffmpeg": FFMPEG, "ffprobe": FFPROBE, "max_jobs": 1, "queue_limit": 4,
        "timeout_ms": 180000, "no_progress_timeout_ms": 90000, "hw": "cpu",
        "stream_copy": "never", "relaxed_pin": False,
    }), encoding="utf-8")
    env = dict(os.environ, HUTCH_MEDIA_BIN=str(ROOT / "target/release/hutch-media"),
               HUTCH_FFMPEG_BIN=FFMPEG, HUTCH_FFPROBE_BIN=FFPROBE)
    daemon = subprocess.Popen(
        [str(ROOT / "target/release/hutch-daemon"), "serve", "--app-data", str(app_data),
         "--port", "0", "--token", TOKEN, "--source", str(acp), "--reinstall", "--no-health",
         "--version", "0.9.0", "--commit", "creator-p3-tui-smoke",
         "--size", str(acp.stat().st_size), "--sha256", sha256_file(acp)],
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, env=env,
    )
    return daemon, int(json.loads(daemon.stdout.readline())["port"])


def complete_setup(port: int, app_data: Path) -> http.server.ThreadingHTTPServer:
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), MockOllama)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{server.server_address[1]}"
    steps = [
        ("/v1/setup/provider/local", {"provider": "ollama", "api_base": base, "model": "tiny:latest"}),
        ("/v1/setup/workspace", {"path": str(app_data / "workspace")}),
        ("/v1/setup/bot", {"name": "Miles"}),
    ]
    for path, body in steps:
        status, doc, _ = http_json(port, "POST", path, body)
        if status not in (200, 201):
            raise RuntimeError(f"setup {path} failed: {status} {doc}")
    return server


def seed_queue(port: int) -> dict[str, str]:
    status, plan, _ = http_json(port, "POST", "/v1/studio/plans", {"campaign": {"name": "TUI smoke"}})
    if status != 201:
        raise RuntimeError(f"plan create failed: {status} {plan}")
    pid = plan["plan_id"]
    items = {
        "ready": {"platform": "x_post", "publish_mode": "dry_run", "copy": {"text": "Ready to approve from the TUI"}},
        "blocked": {"platform": "instagram_reel", "publish_mode": "dry_run", "copy": {"title": "Needs media", "description": "Instagram reel without media"}},
        "tiktok": {"platform": "tiktok_video", "publish_mode": "inbox", "copy": {"title": "Inbox draft clip", "description": "TikTok inbox draft"}},
        "slot": {"platform": "x_post", "publish_mode": "dry_run", "copy": {"text": "Scheduled then released"}},
        "doomed": {"platform": "x_post", "publish_mode": "dry_run", "copy": {"text": "Draft to cancel"}},
    }
    ids: dict[str, str] = {"plan": pid}
    for key, body in items.items():
        status, item, _ = http_json(port, "POST", f"/v1/studio/plans/{pid}/items", body)
        if status != 201:
            raise RuntimeError(f"item {key} failed: {status} {item}")
        ids[key] = item["item_id"]
    base = f"/v1/studio/plans/{pid}/items"
    for key in ("slot", "doomed", "blocked", "tiktok"):
        http_json(port, "POST", f"{base}/{ids[key]}/draft", {})
    http_json(port, "POST", f"{base}/{ids['slot']}/submit", {})
    status, sched, _ = http_json(port, "POST", f"{base}/{ids['slot']}/schedule",
                                 {"scheduled_for": utc(7200), "timezone": "UTC"})
    if status != 200:
        raise RuntimeError(f"seed schedule failed: {status} {sched}")
    return ids


def item_state(port: int, ids: dict[str, str], key: str) -> tuple[int, dict]:
    status, doc, _ = http_json(port, "GET", f"/v1/studio/plans/{ids['plan']}/items/{ids[key]}")
    return status, doc


def start_slow_render(port: int, workspace: Path) -> str:
    run_ffmpeg(["-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=30:duration=40",
                "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=40",
                "-ac", "2", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
                "-c:a", "aac", "-shortest", str(workspace / "long.mp4")])
    status, project, _ = http_json(port, "POST", "/v1/media/projects", {
        "name": "tui smoke", "assets": [{"path": "long.mp4"}],
        "canvas": {"width": 1080, "height": 1920, "fps": "30/1"}})
    if status != 201:
        raise RuntimeError(f"project create failed: {status} {project}")
    status, job, _ = http_json(port, "POST", f"/v1/media/projects/{project['project_id']}/render", {
        "kind": "final", "output": "renders/tui-smoke.mp4",
        "options": {"hw": "cpu", "stream_copy": "never", "captions": "both"}})
    if status != 202:
        raise RuntimeError(f"render submit failed: {status} {job}")
    return job["job_id"]


def run_render_checks(tui: Tui, port: int, proxy: CountingProxy, workspace: Path) -> dict[str, bool]:
    checks: dict[str, bool] = {}
    tui.send("/studio")
    tui.send("\r", 1.5)
    checks["studio_screen_opens"] = "CREATOR STUDIO" in tui.screen.text()
    checks["jobs_empty_before_render"] = "No render jobs yet" in tui.screen.text()
    start_slow_render(port, workspace)
    tui.send("r", 1.0)
    saw_live = tui.wait_for("SSE live", 8)
    live_frames = set()
    deadline = time.time() + 90
    while time.time() < deadline and "verified" not in tui.screen.text():
        tui.pump(0.3)
        for line in tui.screen.text().splitlines():
            if "[rendering]" in line:
                live_frames.add(line.strip()[:60])
            if "%" in line and "fps" in line:
                live_frames.add(line.strip()[:70])
    checks["render_shows_live_progress_over_sse"] = saw_live and len(live_frames) >= 2
    checks["render_completes_verified"] = "verified" in tui.screen.text() and "100%" in tui.screen.text()
    tui.pump(2.5)
    quiet_from = time.time()
    tui.pump(6.0)
    idle = proxy.since(quiet_from)
    checks["zero_requests_while_idle"] = not idle
    if idle:
        checks["zero_requests_while_idle_detail"] = False
        print("idle requests:", idle, file=sys.stderr)
    return checks


def run_queue_checks(tui: Tui, port: int, ids: dict[str, str]) -> dict[str, bool]:
    checks: dict[str, bool] = {}
    tui.send("2")
    tui.send("r", 1.2)
    text = tui.screen.text()
    checks["queue_lists_seeded_posts"] = all(t in text for t in ("Ready to approve", "Needs media", "Inbox draft clip"))
    checks["queue_shows_tiktok_delivery_mode"] = tui.select_row("Inbox draft clip") and "(inbox draft)" in tui.screen.text()

    for _ in range(3):
        tui.send("p", 0.25)
    only_tiktok = tui.screen.text()
    checks["platform_filter_tiktok_only"] = "Platform [p]: tiktok" in only_tiktok and "Inbox draft clip" in only_tiktok and "Ready to approve" not in only_tiktok
    for _ in range(6):
        if "Platform [p]: all" in tui.screen.text():
            break
        tui.send("p", 0.2)
    for _ in range(9):
        if "State [f]: failed" in tui.screen.text():
            break
        tui.send("f", 0.2)
    checks["state_filter_failed_empty"] = "No scheduled items match" in tui.screen.text()
    for _ in range(9):
        if "State [f]: all" in tui.screen.text():
            break
        tui.send("f", 0.2)

    checks["block_selected"] = tui.select_row("Needs media")
    tui.send("a", 0.4)
    tui.send("", 1.5)
    refused = "blocked by pre-flight:" in tui.screen.text()
    _, blocked = item_state(port, ids, "blocked")
    checks["failing_preflight_refuses_approval"] = refused and blocked.get("state") == "draft"
    tui.send("v", 0.4)
    tui.send("", 1.2)
    checks["check_key_reports_preflight"] = "pre-flight:" in tui.screen.text()

    checks["ready_selected"] = tui.select_row("Ready to approve from the TUI")
    tui.send("a", 0.4)
    tui.send("", 2.5)
    _, ready = item_state(port, ids, "ready")
    checks["approve_walks_idea_to_approved"] = (
        ready.get("state") == "scheduled" and ready.get("approval", {}).get("state") == "approved"
    )
    checks["approve_notice_shown"] = "approved and scheduled" in tui.screen.text()
    return checks


def run_cancel_checks(tui: Tui, port: int, ids: dict[str, str]) -> dict[str, bool]:
    checks: dict[str, bool] = {}
    checks["slot_selected"] = tui.select_row("Scheduled then released")
    tui.send("x", 0.4)
    tui.send("", 2.0)
    _, slot = item_state(port, ids, "slot")
    checks["x_releases_a_scheduled_slot"] = slot.get("approval", {}).get("state") == "denied"
    checks["doomed_selected"] = tui.select_row("Draft to cancel")
    tui.send("x", 0.4)
    tui.send("", 2.0)
    status, _ = item_state(port, ids, "doomed")
    checks["x_deletes_a_draft"] = status == 404
    checks["export_selected"] = tui.select_row("Ready to approve from the TUI")
    tui.send("e", 0.4)
    tui.send("", 2.0)
    notice = tui.screen.text()
    checks["e_exports_a_bundle"] = "exported bundle to" in notice
    return checks


def main() -> int:
    out_path = Path(sys.argv[sys.argv.index("--out") + 1]) if "--out" in sys.argv else None
    for name in ("hutch-daemon", "hutch-media", "hutch-tui"):
        if not (ROOT / "target/release" / name).is_file():
            print(f"build the release {name} first", file=sys.stderr)
            return 1
    app_data = Path(tempfile.mkdtemp(prefix="hutch-creator-p3-tui-"))
    receipt: dict = {"phase": "CREATOR_PHASE3_TUI_SMOKE", "status": "failed", "checks": {}}
    daemon = tui = None
    try:
        daemon, port = start_daemon(app_data)
        mock = complete_setup(port, app_data)
        ids = seed_queue(port)
        proxy = CountingProxy(port)
        env = dict(os.environ, HUTCH_DAEMON_URL=f"http://127.0.0.1:{proxy.port}",
                   HUTCH_CHANNEL_TOKEN=TOKEN, HUTCH_APP_DATA=str(app_data), TERM="xterm-256color",
                   HUTCH_TUI_NO_MOUSE="1", HUTCH_TUI_REDUCED_MOTION="1", HUTCH_CREDENTIAL_STORE="file")
        tui = Tui(env)
        tui.pump(3.0)
        receipt["checks"]["tui_reaches_start_screen"] = "daemon connected" in tui.screen.text()
        receipt["checks"].update(run_render_checks(tui, port, proxy, app_data / "workspace"))
        receipt["checks"].update(run_queue_checks(tui, port, ids))
        receipt["checks"].update(run_cancel_checks(tui, port, ids))
        mock.shutdown()
        failed = [name for name, ok in receipt["checks"].items() if ok is not True]
        receipt["status"] = "failed" if failed else "passed"
        if failed:
            receipt["failed"] = failed
            receipt["screen"] = tui.screen.text()
    except Exception as error:  # noqa: BLE001
        receipt["error"] = f"{type(error).__name__}: {error}"
        if tui is not None:
            receipt["screen"] = tui.screen.text()
    finally:
        if tui is not None:
            tui.close()
        if daemon is not None:
            if daemon.poll() is None:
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
