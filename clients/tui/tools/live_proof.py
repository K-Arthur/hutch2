#!/usr/bin/env python3
"""Live proof for the T1 TUI against the real hutch-daemon and engine."""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_probe import Session


def clean_text(session: Session) -> str:
    return session.term.text()


def wait(session: Session, predicate, timeout: float) -> bool:
    deadline = time.time() + timeout
    while time.time() < deadline:
        session.pump(0.1)
        if predicate(clean_text(session)):
            return True
        if session.exit_code is not None:
            break
    return predicate(clean_text(session))


def write_frame(out_dir: Path, name: str, session: Session, extra: str | None = None) -> str:
    text = clean_text(session)
    target = out_dir / name
    target.write_text(text + ("\n" if not text.endswith("\n") else ""), encoding="utf-8")
    if extra:
        (out_dir / (name + ".json")).write_text(
            json.dumps({"file": name, "note": extra}, indent=2) + "\n",
            encoding="utf-8",
        )
    return text


def cli_json(daemon: str, args: list[str]) -> object:
    completed = subprocess.run(
        [daemon, *args, "--json"],
        capture_output=True,
        text=True,
        check=True,
    )
    return json.loads(completed.stdout)


def latest_run(daemon: str, app_data: str) -> tuple[dict, dict]:
    runs = cli_json(daemon, ["runs", "--app-data", app_data])
    if not isinstance(runs, list) or not runs:
        raise SystemExit("the store has no runs")
    run = runs[0]
    detail = cli_json(daemon, ["run", "--run-id", run["id"], "--app-data", app_data])
    return run, detail


def session_env(app_data: str, daemon: str, timing: str) -> dict[str, str]:
    env = os.environ.copy()
    env.pop("HUTCH_DAEMON_URL", None)
    env.pop("HUTCH_CHANNEL_TOKEN", None)
    env.update(
        {
            "HUTCH_APP_DATA": app_data,
            "HUTCH_DAEMON_BIN": daemon,
            "HUTCH_TUI_TIMING_LOG": timing,
            "TERM": "xterm-256color",
            "COLORTERM": "truecolor",
        }
    )
    return env


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--app-data", required=True)
    parser.add_argument("--tui", required=True)
    parser.add_argument("--daemon", required=True)
    parser.add_argument("--evidence", required=True)
    args = parser.parse_args()
    out = Path(args.evidence)
    out.mkdir(parents=True, exist_ok=True)
    evidence: dict[str, object] = {"app_data": args.app_data}

    first_timing = str(out / "timing-live")
    session = Session(
        [args.tui, "--app-data", args.app_data],
        session_env(args.app_data, args.daemon, first_timing),
        rows=40,
        cols=120,
    )
    try:
        ok = wait(session, lambda text: "your assistant" in text or "daemon unavailable" in text, 20)
        start_frame = write_frame(out, "screen14-start-120x40.txt", session, "first paint, daemon stopped")
        evidence["start_screen"] = {"ok": ok, "has_start_action": "start engine" in start_frame, "has_engine_stopped": "Engine stopped" in start_frame}
        if "daemon unavailable" in start_frame:
            raise SystemExit("daemon unavailable on start:\n" + start_frame)
        if "daemon connected" not in start_frame:
            session.send("\r")
            connected = wait(session, lambda text: "daemon connected" in text, 45)
        else:
            connected = True
        connected_frame = write_frame(out, "screen14-connected-120x40.txt", session, "engine running through /v1/daemon/start")
        evidence["connected"] = {"ok": connected, "has_connected": "daemon connected" in connected_frame}

        live_prompt = "Read hello.txt in the workspace, then reply with the single word DONE."
        workspace = Path(args.app_data) / "workspace"
        workspace.mkdir(parents=True, exist_ok=True)
        (workspace / "hello.txt").write_text("hello from the tui live proof\n", encoding="utf-8")
        engine_workspace = Path(args.app_data) / "zeroclaw/agents/default/workspace"
        engine_workspace.mkdir(parents=True, exist_ok=True)
        (engine_workspace / "hello.txt").write_text("hello from the tui live proof\n", encoding="utf-8")
        session.send(live_prompt)
        session.send("\r")
        saw_working = wait(session, lambda text: "working" in text or "send failed" in text, 15)
        streaming_frame = write_frame(out, "screen01-streaming-120x40.txt", session, "live run while streaming")
        completed = wait(session, lambda text: "completed" in text or "failed" in text or "cancelled" in text, 90)
        wait(session, lambda text: "run $" in text or "today $" in text, 6)
        time.sleep(0.5)
        session.pump(0.5)
        completed_frame = write_frame(out, "screen01-completed-120x40.txt", session, "live run terminal state")
        run, detail = latest_run(args.daemon, args.app_data)
        evidence["live_run"] = {
            "saw_working": saw_working,
            "terminal": completed,
            "run_id": run.get("id"),
            "run_state": run.get("state"),
            "terminal_flag": run.get("terminal"),
            "prompt_visible": "hello.txt" in completed_frame,
            "tool_count": len(detail.get("tool_calls") or []),
            "has_agent_text": "DONE" in completed_frame,
            "streaming_frame_has_indicator": "working" in streaming_frame,
            "completed_frame_has_status": "completed" in completed_frame,
            "run_cost_visible": "run $" in completed_frame,
            "spend_visible": "today $" in completed_frame,
        }

        session.resize(24, 80)
        time.sleep(0.4)
        session.pump(0.5)
        compact_ok = wait(session, lambda text: "sidebar" in text and "completed" in text, 10)
        compact_frame = write_frame(out, "screen01-compact-80x24.txt", session, "live completed run at 80x24")
        compact_lines = session.term.lines()
        evidence["compact_frame"] = {
            "ok": compact_ok,
            "rows": len(compact_lines),
            "cols": len(compact_lines[0]) if compact_lines else 0,
            "has_prompt": "hello.txt" in compact_frame,
            "has_compact_status": "sidebar" in compact_frame,
            "sidebar_hidden": "THIS CHAT" not in compact_frame,
            "max_line": max((len(line) for line in compact_lines), default=0),
        }
        session.resize(40, 120)
        time.sleep(0.4)
        session.pump(0.5)

        stop_prompt = "Count from 1 to 300, one number per line. Do not use any tools."
        session.send(stop_prompt)
        session.send("\r")
        saw_second_working = wait(
            session,
            lambda text: ("working" in text or "starting" in text) and "Count from 1 to 300" in text,
            20,
        )
        time.sleep(0.4)
        session.send("\x1b")
        saw_cancelled = wait(session, lambda text: "cancelled" in text, 30)
        time.sleep(0.5)
        session.pump(0.5)
        cancelled_frame = write_frame(out, "screen01-cancelled-120x40.txt", session, "stopped mid-run")
        run2, detail2 = latest_run(args.daemon, args.app_data)
        evidence["stop_mid_run"] = {
            "saw_second_working": saw_second_working,
            "saw_cancelled": saw_cancelled,
            "run_id": run2.get("id"),
            "run_state": run2.get("state"),
            "terminal_flag": run2.get("terminal"),
            "stop_reason": run2.get("stop_reason"),
            "cancelled_in_frame": "cancelled" in cancelled_frame,
        }

        session.send("\x03")
        time.sleep(0.2)
        session.send("\x03")
        deadline = time.time() + 15
        while time.time() < deadline and session.proc.poll() is None:
            session.pump(0.1)
        evidence["quit"] = {"exit_code": session.proc.poll()}
    finally:
        session.close()

    reopen_timing = str(out / "timing-reopen")
    reopen = Session(
        [args.tui, "--app-data", args.app_data, "--screen", "chat"],
        session_env(args.app_data, args.daemon, reopen_timing),
        rows=40,
        cols=120,
    )
    try:
        reopened = wait(reopen, lambda text: "cancelled" in text and "Count from 1 to 300" in text, 20)
        reopen_frame = write_frame(out, "reopen-chat-120x40.txt", reopen, "first paint from the store after reopen")
        evidence["reopen"] = {
            "ok": reopened,
            "has_cancelled": "cancelled" in reopen_frame,
            "has_prompt": "Count from 1 to 300" in reopen_frame,
            "matches_store_state": reopened,
        }
        reopen.resize(24, 80)
        time.sleep(0.4)
        reopen.pump(0.5)
        wait(reopen, lambda text: "cancelled" in text and "sidebar" in text, 10)
        compact_reopen = write_frame(out, "reopen-compact-80x24.txt", reopen, "reopened cancelled run at 80x24")
        lines = reopen.term.lines()
        evidence["reopen_compact"] = {
            "rows": len(lines),
            "has_prompt": "Count from 1 to 300" in compact_reopen,
            "has_cancelled": "cancelled" in compact_reopen,
            "sidebar_hidden": "THIS CHAT" not in compact_reopen,
            "max_line": max((len(line) for line in lines), default=0),
        }
        reopen.send("\x03")
        time.sleep(0.2)
        reopen.send("\x03")
        deadline = time.time() + 15
        while time.time() < deadline and reopen.proc.poll() is None:
            reopen.pump(0.1)
        evidence["reopen_quit"] = {"exit_code": reopen.proc.poll()}
    finally:
        reopen.close()

    (out / "live-proof.json").write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(evidence, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
