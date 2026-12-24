#!/usr/bin/env python3
"""T5 live proof: real daemon, seeded stores, PTY TUI keyboard-only pass."""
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
from t2_live_support import (
    TUI,
    Serve,
    build,
    executables_alive,
    fresh_dir,
    stop_pids,
    write_source,
)
from t3_live_support import env_for
from t5_live_harness import ASSERTIONS, FRAMES, KEYS, check, wait_home, wait_text
from t5_live_screens import (
    check_engine,
    check_feed,
    check_files,
    check_providers,
    check_routines,
    check_settings,
    check_themes,
)
from t5_live_seed import seed_app_data
from t5_live_support import write_theme_evidence

def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--evidence", required=True)
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    out = Path(args.evidence)
    out.mkdir(parents=True, exist_ok=True)
    measured = write_theme_evidence(out)
    check(len(measured["themes"]) == 18, "theme table has all 18 themes")
    check(measured["all_passed"], "every theme passes every measured contrast pair")
    app_data = fresh_dir("hutch-t5-live")
    source = write_source(fresh_dir("hutch-t5-source"))
    facts = seed_app_data(app_data)
    payload: dict[str, object] = {
        "app_data": str(app_data),
        "source": str(source),
        "contrast_evidence": str(out / "theme-contrast.md"),
        "contrast_json": str(out / "theme-contrast.json"),
        "theme_corrections": measured["corrections_from_spec_tables"],
    }
    service = Serve(app_data, source)
    pids = service.pids()
    session: Session | None = None
    try:
        session = Session(
            [str(TUI), "--app-data", str(app_data)],
            env_for(service.port, service.token, app_data),
            rows=40, cols=120,
        )
        pids.append(session.proc.pid)
        text = wait_home(session, 25)
        check(
            "your assistant" in text or "FIRST RUN" in text,
            "TUI first paint rendered against the real daemon",
        )
        check("daemon unavailable" not in text, "TUI connected to the real daemon")
        check_settings(session, out, app_data, service, payload)
        check_providers(session, out, app_data, service, payload)
        check_routines(session, out, app_data, service, facts, payload)
        check_files(session, out, app_data, facts, payload)
        check_feed(session, out, app_data, service, facts, payload)
        check_themes(session, out, app_data, facts, service, pids)
        check_engine(session, out, service, payload)
        payload["keys_sent"] = KEYS
        payload["mouse_input_sent"] = False
    finally:
        if session is not None:
            session.close()
        try:
            pids.extend(service.pids())
        except Exception:
            pass
        service.shutdown()
        time.sleep(0.4)
        survivors = executables_alive(sorted(set(pids)))
        if survivors:
            stop_pids(survivors)
            survivors = executables_alive(survivors)
        check(not survivors, "no daemon, engine or TUI process is left running")
        payload["assertions"] = ASSERTIONS
        payload["frames"] = FRAMES
        payload["survivors"] = survivors
        (out / "t5-live-proof.json").write_text(
            json.dumps(payload, indent=2) + "\n", encoding="utf-8"
        )
    print(f"{len(ASSERTIONS)} assertions passed")
    print("T5 LIVE PROOF PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"T5 LIVE PROOF FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
