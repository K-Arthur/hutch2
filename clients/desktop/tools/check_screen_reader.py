#!/usr/bin/env python3
"""Live Desktop accessibility check for Screen-reader mode (Auto / On / Off).

Drives the real hutch-desktop webview selftest with seeded preferences and
HUTCH_SCREEN_READER overrides. It proves setting resolution (Auto env
fallback, explicit On/Off winning over env), landmarks and headings in Chat,
Files, Feed and Settings, browse-mode key passthrough, composer aria-expanded
sync, and exact polite/assertive live-region cues for thinking -> completed,
stopped, interrupted and approval transitions.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path

from channel_fixtures import write_scripted_acp
from channel_harness import Serve, base_evidence, build, evidence, survivors
from shell_harness import ROOT, SHELL, fresh_dir

CASES = [
    ("auto-env-on", "auto", "1", "on"),
    ("auto-env-off", "auto", "0", "off"),
    ("pref-on-env-off", "on", "0", "on"),
    ("pref-off-env-on", "off", "1", "off"),
]

ASSERTIONS: list[dict] = []


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def seed_preferences(app_data: Path, screen_reader: str) -> None:
    desktop = app_data / "desktop"
    desktop.mkdir(parents=True, exist_ok=True)
    (desktop / "preferences.json").write_text(
        json.dumps({"appearance": {"screen_reader": screen_reader}}, indent=2) + "\n",
        encoding="utf-8",
    )


def run_case(name: str, pref: str, env_value: str, expected: str, source: Path) -> dict:
    app_data = fresh_dir(f"hutch-sr-{name}")
    seed_preferences(app_data, pref)
    service = Serve(app_data, require_key=False, source=source)
    pids = service.pids()
    try:
        env = os.environ.copy()
        env.pop("HUTCH_SELFTEST_RUN_ID", None)
        env["HUTCH_APP_DATA"] = str(app_data)
        env["HUTCH_DAEMON_URL"] = f"http://127.0.0.1:{service.port}"
        env["HUTCH_CHANNEL_TOKEN"] = service.token
        env["HUTCH_NO_DAEMON_SPAWN"] = "1"
        env["HUTCH_INITIAL_ROUTE"] = "#/chat/main"
        env["HUTCH_SCREEN_READER"] = env_value
        env["HUTCH_SELFTEST_SCREEN_READER"] = expected
        env["HUTCH_SHELL_SELFTEST_VISIBLE"] = "1"
        completed = subprocess.run(
            [str(SHELL), "--selftest", "screen-reader", "--app-data", str(app_data)],
            cwd=ROOT,
            env=env,
            capture_output=True,
            text=True,
            timeout=180,
            check=False,
        )
    finally:
        pids.extend(service.pids())
        service.shutdown()
        check(not survivors(pids), f"{name}: no daemon or shell process left running")
    report = None
    for line in reversed(completed.stdout.splitlines()):
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(value, dict) and value.get("selftest") == "screen-reader":
            report = value
            break
    if report is None:
        raise RuntimeError(
            f"{name} produced no report; rc={completed.returncode}; "
            f"stdout={completed.stdout[-1200:]} stderr={completed.stderr[-800:]}"
        )
    check(report.get("passed") is True, f"{name}: selftest passed ({report.get('steps', [])[-3:]})")
    details = report.get("details", {})
    check(details.get("resolved") == expected, f"{name}: resolved {details.get('resolved')} == {expected}")
    check(details.get("choice") == pref, f"{name}: choice {details.get('choice')} == {pref}")
    if pref == "auto":
        check(details.get("detectionSource") == "env", f"{name}: Auto used env override source")
    marks = details.get("landmarks", {})
    check(marks.get("roleApplicationCount") == 0, f"{name}: no role=application")
    check(bool(marks.get("main") and marks.get("header") and marks.get("aside")), f"{name}: named landmarks")
    check("Chat history" in marks.get("navs", []), f"{name}: labelled chat history nav")
    routes = details.get("routes", {})
    for title in ("Files", "Feed", "Settings"):
        check(title in routes and bool(routes[title].get("heading")), f"{name}: {title} rendered an h1")
    settings = routes.get("settings", {})
    check(
        settings.get("resolved") == expected,
        f"{name}: Appearance row resolved {settings.get('resolved')} == {expected}",
    )
    values = {item.get("value") for item in settings.get("buttons", [])}
    check(values == {"auto", "on", "off"}, f"{name}: Appearance has Auto/On/Off segments")
    cues = details.get("cues", [])
    texts = [cue.get("text", "") for cue in cues]
    if expected == "on":
        check(details.get("keyboardGuarded") is True, f"{name}: plain ArrowUp was not captured")
        check(
            details.get("popover") == {"opened": True, "closed": True},
            f"{name}: composer aria-expanded synced",
        )
        for required in (
            "Hutch is working on your request.",
            "Finished.",
            "Stopping…",
            "Stopped.",
            "The engine stopped unexpectedly. This run was interrupted.",
            "Needs your yes: Mail wants to send an email",
        ):
            check(required in texts, f"{name}: cue present: {required}")
        check(any("Could not stop" in text for text in texts), f"{name}: cancel failure assertive cue")
        check(
            not any("Step " in text or "done:" in text for text in texts),
            f"{name}: queued tool milestones were cleared before completion",
        )
        for title in ("Files", "Feed", "Settings"):
            check(
                title in routes.get(title, {}).get("cue", ""),
                f"{name}: {title} route title announced politely",
            )
    else:
        check(cues == [], f"{name}: Off emitted no live cues ({texts})")
    return {
        "name": name,
        "preference": pref,
        "env": env_value,
        "expected": expected,
        "resolved": details.get("resolved"),
        "source": details.get("detectionSource"),
        "routes": {key: value.get("heading") for key, value in routes.items()},
        "settings": settings,
        "cues": texts,
        "steps": report.get("steps"),
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    payload = base_evidence()
    source = write_scripted_acp(fresh_dir("hutch-sr-source"))
    cases = []
    try:
        for name, pref, env_value, expected in CASES:
            result = run_case(name, pref, env_value, expected, source)
            cases.append(result)
            print(f"{name}: {pref} + env={env_value} -> {result['resolved']}")
        payload["cases"] = cases
        payload["scope"] = {
            "surface": "real hutch-desktop webview selftest (no mock DOM)",
            "routes": ["Chat", "Files", "Feed", "Settings"],
            "cues": "thinking -> completed, stopped, interrupted, approval, cancel failure",
            "detection": "HUTCH_SCREEN_READER env override for Auto; explicit On/Off win",
        }
    finally:
        payload["assertions"] = ASSERTIONS
        evidence("screen-reader.json", payload)
    print(f"{len(ASSERTIONS)} assertions passed")
    print("SCREEN READER CHECKS PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"SCREEN READER CHECKS FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
