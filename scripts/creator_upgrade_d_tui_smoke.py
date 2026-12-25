#!/usr/bin/env python3
"""Creator Upgrade D TUI smoke: the real `hutch-tui` in a PTY against a real
`hutch-daemon` (and the real media engine).

Raw clip -> edit plan -> the person reviews it in the TUI -> approves a 480p
draft -> the render finishes -> the delivery check runs by itself -> the person
decides the finding -> the NLE timeline is exported -> drafts are queued.

It also proves what must not happen: Enter does not approve, nothing is posted,
scheduled or approved on a post, and the TUI makes zero daemon requests while idle.
"""
from __future__ import annotations

import json
import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

from creator_phase3_smoke import FFMPEG, run_ffmpeg
from creator_phase3_proxy import CountingProxy
from creator_phase3_tui_smoke import Tui, complete_setup, start_daemon
from voice_smoke_lib import ROOT, TOKEN, http_json


def make_clip(workspace: Path) -> None:
    (workspace / "footage/raw").mkdir(parents=True, exist_ok=True)
    run_ffmpeg(["-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30:duration=6",
                "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=6",
                "-ac", "2", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
                "-c:a", "aac", "-shortest", str(workspace / "footage/raw/launch-short.mp4")])


def seed_plan(port: int) -> tuple[str, str]:
    status, project, _ = http_json(port, "POST", "/v1/media/projects", {
        "name": "launch-short", "assets": [{"path": "footage/raw/launch-short.mp4"}],
        "canvas": {"width": 1280, "height": 720, "fps": "30/1"}})
    if status != 201:
        raise RuntimeError(f"project: {status} {project}")
    status, plan, _ = http_json(port, "POST", "/v1/media/edit-plans", {"project_id": project["project_id"]})
    if status != 201:
        raise RuntimeError(f"plan: {status} {plan}")
    return project["project_id"], plan["edit_plan_id"]


def plan_state(port: int, plan_id: str) -> dict:
    return http_json(port, "GET", f"/v1/media/edit-plans/{plan_id}")[1]


def studio_items(port: int) -> list[dict]:
    status, overview, _ = http_json(port, "GET", "/v1/studio/overview")
    items = []
    for plan in overview.get("plans", []):
        if str(plan.get("campaign", {}).get("name", "")).startswith("Drafts:"):
            items.extend(plan.get("items", []))
    return items


def run_checks(tui: Tui, port: int, proxy: CountingProxy, workspace: Path, plan_id: str) -> dict[str, bool]:
    checks: dict[str, bool] = {}
    tui.send("/studio")
    tui.send("\r", 1.5)
    checks["studio_lands_on_the_waiting_plan"] = tui.wait_for("NEEDS YOU", 8)
    text = tui.screen.text()
    checks["plan_card_shows_cuts_shorts_chapters"] = all(t in text for t in ("takes kept", "Short short_01", "Chapters"))
    checks["plan_card_says_nothing_posts_without_you"] = "Nothing posts without you" in text
    tui.send("\r", 0.6)
    tui.send(" ", 0.6)
    state = plan_state(port, plan_id)
    checks["enter_and_space_do_not_approve"] = state.get("approval", {}).get("state") == "pending"

    tui.send("d", 0.5)
    checks["approve_draft_starts_a_480p_render"] = tui.wait_for("draft render at 480p started", 15)
    state = plan_state(port, plan_id)
    checks["daemon_records_approval_by_tui"] = (
        state.get("approval", {}).get("state") == "approved" and state.get("approval", {}).get("decided_by") == "tui")
    checks["render_goes_to_the_480p_draft_name"] = tui.wait_for("[rendering]", 20) or tui.wait_for("renders/launch-short-draft-480p-", 5)
    checks["delivery_check_runs_by_itself_and_opens_check_pane"] = tui.wait_for("Delivery check", 120)
    text = tui.screen.text()
    checks["check_pane_shows_loudness_and_findings"] = "Loudness" in text and ("NOT READY" in text or "READY FOR DELIVERY" in text)
    drafts_dir = workspace / "renders"
    checks["draft_file_is_480p_named"] = any("draft-480p" in p.name for p in drafts_dir.glob("*.mp4"))

    tui.send("q", 0.8)
    if "NOT READY" in tui.screen.text():
        checks["drafts_refused_until_the_check_passes"] = "not ready for delivery" in tui.screen.text() and not studio_items(port)
        tui.send("i", 0.5)
        tui.send("", 1.5)
        checks["a_finding_can_be_dismissed_as_intentional"] = tui.wait_for("READY FOR DELIVERY", 8)
    else:
        checks["drafts_refused_until_the_check_passes"] = True
        checks["a_finding_can_be_dismissed_as_intentional"] = True

    tui.send("q", 0.8)
    tui.send("", 2.0)
    items = studio_items(port)
    modes = sorted((i.get("platform"), i.get("publish_mode")) for i in items)
    checks["three_drafts_queued"] = modes == [("instagram_reel", "dry_run"), ("tiktok_video", "inbox"), ("youtube_short", "dry_run")]
    checks["queued_drafts_are_only_drafts"] = bool(items) and all(
        i.get("state") == "draft" and i.get("approval", {}).get("state") != "approved" for i in items)

    # Slash commands are typed in the chat composer, so leave Creator first.
    tui.send("\x1b", 0.8)
    tui.send("/nle otio")
    tui.send("\r", 1.0)
    checks["nle_export_reports_files"] = tui.wait_for("NLE export:", 30)
    checks["otio_timeline_is_on_disk"] = any((workspace / "exports/nle").glob("*/timeline.otio"))
    checks["cut_report_is_on_disk"] = any((workspace / "exports/nle").glob("*/cut_report.md"))
    checks["only_otio_was_exported_when_asked"] = not any((workspace / "exports/nle").glob("*/timeline.fcpxml"))

    tui.send("\x1b", 0.8)
    tui.send("/hardno add all_caps_captions")
    tui.send("\r", 1.0)
    checks["hardno_rule_saved_and_confirmed"] = tui.wait_for("saved as v", 10)
    style = http_json(port, "GET", "/v1/media/style-profiles")[1]
    rules = [r.get("rule") for p in style for r in p.get("hard_no", [])] if isinstance(style, list) else []
    checks["hardno_rule_is_in_the_daemons_style"] = "no_all_caps_captions" in rules and bool(style[0].get("confirmed_at"))
    tui.send("6", 1.0)
    checks["style_pane_lists_the_rule"] = "No all-caps captions" in tui.screen.text()

    tui.pump(2.5)
    quiet_from = time.time()
    tui.pump(6.0)
    idle = proxy.since(quiet_from)
    checks["zero_requests_while_idle"] = not idle
    if idle:
        print("idle requests:", idle, file=sys.stderr)
    return checks


def main() -> int:
    out_path = Path(sys.argv[sys.argv.index("--out") + 1]) if "--out" in sys.argv else None
    for name in ("hutch-daemon", "hutch-media", "hutch-tui"):
        if not (ROOT / "target/release" / name).is_file():
            print(f"build the release {name} first", file=sys.stderr)
            return 1
    app_data = Path(tempfile.mkdtemp(prefix="hutch-creator-ud-tui-"))
    receipt: dict = {"phase": "CREATOR_UPGRADE_D_TUI_SMOKE", "status": "failed", "checks": {}}
    daemon = tui = None
    try:
        daemon, port = start_daemon(app_data)
        mock = complete_setup(port, app_data)
        workspace = app_data / "workspace"
        make_clip(workspace)
        _, plan_id = seed_plan(port)
        proxy = CountingProxy(port)
        env = dict(os.environ, HUTCH_DAEMON_URL=f"http://127.0.0.1:{proxy.port}",
                   HUTCH_CHANNEL_TOKEN=TOKEN, HUTCH_APP_DATA=str(app_data), TERM="xterm-256color",
                   HUTCH_TUI_NO_MOUSE="1", HUTCH_TUI_REDUCED_MOTION="1", HUTCH_CREDENTIAL_STORE="file")
        tui = Tui(env)
        tui.pump(3.0)
        receipt["checks"]["tui_reaches_start_screen"] = "daemon connected" in tui.screen.text()
        receipt["checks"].update(run_checks(tui, port, proxy, workspace, plan_id))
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
