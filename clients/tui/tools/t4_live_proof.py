#!/usr/bin/env python3
"""T4 live proof: real daemon, scripted engine, mock upstream, real TUI PTY."""
from __future__ import annotations

import argparse
import json
import os
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from pty_probe import Session
from t2_live_support import TUI, Serve, build, executables_alive, fresh_dir, stop_pids
from t3_live_support import env_for
from t4_live_harness import (
    ASSERTIONS,
    CTRL_K,
    ENTER,
    FRAMES,
    KEYS,
    check,
    frame,
    palette,
    run_coding_artifact,
    send,
    snap,
    wait_text,
    write_script,
)
from t4_live_scripts import FAKE_OPENCODE, SCRIPT
from t4_live_stages import (
    coding_artifact_stage,
    compact_long_stage,
    performance_stage,
    private_exclusion_stage,
    private_stage,
    reduced_stage,
)
from t4_live_support import MockUpstream, write_app_data


def quit_session(session: Session) -> None:
    send(session, CTRL_K, "ctrl+k")
    wait_text(session, "command", 8)
    time.sleep(0.1)
    send(session, "quit", "type:quit")
    wait_text(session, "Quit", 8)
    time.sleep(0.1)
    send(session, ENTER, "enter")
    session.pump(0.5)
    session.close()


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--evidence", required=True)
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    out = Path(args.evidence)
    out.mkdir(parents=True, exist_ok=True)
    mock = MockUpstream()
    app_data = fresh_dir("hutch-t4-live")
    workspace = fresh_dir("hutch-t4-workspace")
    facts = write_app_data(app_data, workspace, mock.base_url)
    script_dir = fresh_dir("hutch-t4-engine")
    source = write_script(script_dir, "scripted-acp", SCRIPT)
    fake_opencode = write_script(fresh_dir("hutch-t4-opencode"), "fake-opencode", FAKE_OPENCODE)
    os.environ["HUTCH_OPENCODE_BIN"] = str(fake_opencode)
    service = Serve(app_data, source)
    pids = service.pids()
    payload: dict = {"app_data": str(app_data), "workspace": str(workspace), "seed": facts}
    session: Session | None = None
    try:
        service.start_engine()
        coding_id, artifact = run_coding_artifact(service, workspace)
        payload["coding_artifact"] = {
            "run_id": coding_id,
            "artifact_id": artifact.get("artifact_id"),
            "files": [{"path": f.get("display_path"), "added": f.get("added"),
                       "removed": f.get("removed"), "hunks": len(f.get("hunks") or [])}
                      for f in artifact.get("files") or []],
        }
        env = os.environ.copy()
        env.pop("HUTCH_TUI_REDUCED_MOTION", None)
        env.update(env_for(service.port, service.token, app_data))
        session = Session([str(TUI), "--app-data", str(app_data)], env, rows=40, cols=120)
        pids.append(session.proc.pid)
        private_stage(session, service, out, app_data, payload)
        calls = len(mock.calls)
        check(calls >= 1, "private run invoked the daemon provider proxy")
        payload["mock_upstream_calls_during_private"] = calls
        private_exclusion_stage(
            session, out, payload["private"]["run_id"], payload["private"]["formatted"])
        compact_long_stage(session, out)
        palette(session, "main chat", "Main chat")
        snap(session)
        coding_artifact_stage(session, out, coding_id)
        performance_stage(session, out, app_data, payload)
        quit_session(session)
        session = None
        reduced_stage(out, service, app_data, payload)
        payload["keys_sent"] = KEYS
    finally:
        if session is not None:
            session.close()
        try:
            pids.extend(service.pids())
        except Exception:
            pass
        service.shutdown()
        mock.close()
        time.sleep(0.4)
        survivors = executables_alive(sorted(set(pids)))
        if survivors:
            stop_pids(survivors)
            survivors = executables_alive(survivors)
        check(not survivors, "no daemon, engine or TUI process is left running")
        payload["assertions"] = ASSERTIONS
        payload["frames"] = FRAMES
        payload["survivors"] = survivors
        (out / "t4-live-proof.json").write_text(
            json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    print(f"{len(ASSERTIONS)} assertions passed")
    print("T4 LIVE PROOF PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"T4 LIVE PROOF FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
