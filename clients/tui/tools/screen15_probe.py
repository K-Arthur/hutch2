#!/usr/bin/env python3
"""Capture Screen 15 from a real daemon channel."""
from __future__ import annotations

import argparse
import os
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_probe import Session


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--app-data", required=True)
    parser.add_argument("--tui", required=True)
    parser.add_argument("--daemon", required=True)
    parser.add_argument("--evidence", required=True)
    parser.add_argument("--name", default="screen15-first-run")
    parser.add_argument("--screen", default=None)
    args = parser.parse_args()
    out = Path(args.evidence)
    out.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    env.pop("HUTCH_DAEMON_URL", None)
    env.pop("HUTCH_CHANNEL_TOKEN", None)
    env.update(
        {
            "HUTCH_APP_DATA": args.app_data,
            "HUTCH_DAEMON_BIN": args.daemon,
            "HUTCH_TUI_TIMING_LOG": str(out / (args.name + ".timing")),
            "TERM": "xterm-256color",
            "COLORTERM": "truecolor",
        }
    )
    argv = [args.tui, "--app-data", args.app_data]
    if args.screen:
        argv.extend(["--screen", args.screen])
    session = Session(argv, env, rows=40, cols=120)
    try:
        deadline = time.time() + 50
        while time.time() < deadline:
            session.pump(0.1)
            text = session.term.text()
            if "FIRST RUN" in text or "daemon unavailable" in text:
                break
            if session.exit_code is not None:
                break
        text = session.term.text()
        (out / (args.name + "-120x40.txt")).write_text(text + "\n", encoding="utf-8")
        print("screen15_text=" + repr(text[:900]))
        session.resize(24, 80)
        time.sleep(0.4)
        session.pump(0.5)
        deadline = time.time() + 5
        while time.time() < deadline:
            session.pump(0.1)
            if "FIRST RUN" in session.term.text():
                break
        (out / (args.name + "-80x24.txt")).write_text(session.term.text() + "\n", encoding="utf-8")
        session.send("\x03")
        time.sleep(0.2)
        session.send("\x03")
        deadline = time.time() + 15
        while time.time() < deadline and session.proc.poll() is None:
            session.pump(0.1)
        print("exit_code=" + str(session.proc.poll()))
    finally:
        session.close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
