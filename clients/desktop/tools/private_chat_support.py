#!/usr/bin/env python3
"""Screenshot capture and selftest runner for the S2.11 private chat checks."""

from __future__ import annotations

import json
import os
import subprocess
import time
from pathlib import Path

from channel_harness import ROOT
from shell_harness import SHELL, cleanup
from private_chat_fixtures import (
    APPROVAL_TARGET,
    PROMPT,
    REPLY,
    STREAM_ONE,
    STREAM_TWO,
    MockUpstream,
    write_fixture,
    write_source,
)

EVIDENCE = ROOT / "clients" / "desktop" / "design" / "evidence"
SHOTS = EVIDENCE / "private-chat"


def window_id(display: str) -> str:
    try:
        from Xlib import display as xdisplay
        connection = xdisplay.Display(display)
        root = connection.screen().root
        atom = connection.intern_atom("_NET_CLIENT_LIST")
        prop = root.get_full_property(atom, 0)
        candidates = list(prop.value) if prop else []
        for window_id in candidates:
            window = connection.create_resource_object("window", window_id)
            name = window.get_wm_name()
            if name and "Hutch" in str(name):
                return hex(window_id)
        for window in root.query_tree().children:
            name = window.get_wm_name()
            if name and "Hutch" in str(name):
                return hex(window.id)
    except Exception:
        return ""
    return ""


def capture_window(path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    env.setdefault("DISPLAY", ":0")
    wid = ""
    deadline = time.time() + 2.0
    while not wid and time.time() < deadline:
        wid = window_id(env["DISPLAY"])
        if not wid:
            time.sleep(0.1)
    commands = []
    if wid:
        commands.append(["import", "-display", env["DISPLAY"], "-window", wid, str(path)])
    commands.extend([
        ["import", "-display", env["DISPLAY"], "-window", "root", str(path)],
        ["spectacle", "-b", "-n", "-o", str(path)],
    ])
    for command in commands:
        try:
            completed = subprocess.run(command, env=env, capture_output=True,
                                       text=True, timeout=15, check=False)
        except (OSError, subprocess.TimeoutExpired):
            continue
        if path.exists() and path.stat().st_size > 1000:
            return
    raise RuntimeError("no screenshot backend could capture the visible window")


def selftest_with_shots(service, app_data: Path, name: str, shot_dir: Path | None,
                        initial_route: str = "#/chat/main",
                        extra_env: dict[str, str] | None = None,
                        timeout: float = 240) -> dict:
    env = os.environ.copy()
    env.pop("HUTCH_DAEMON_URL", None)
    env.pop("HUTCH_CHANNEL_TOKEN", None)
    env["HUTCH_APP_DATA"] = str(app_data)
    env["HUTCH_INITIAL_ROUTE"] = initial_route
    env.setdefault("HUTCH_NO_DAEMON_SPAWN", "1")
    if service is not None:
        env["HUTCH_DAEMON_URL"] = f"http://127.0.0.1:{service.port}"
        env["HUTCH_CHANNEL_TOKEN"] = service.token
    if extra_env:
        env.update(extra_env)
    if shot_dir is not None:
        shot_dir.mkdir(parents=True, exist_ok=True)
        env["HUTCH_SHELL_SELFTEST_VISIBLE"] = "1"
        env["HUTCH_SELFTEST_SHOT_DIR"] = str(shot_dir)
        env["GDK_BACKEND"] = "x11"
        env["DISPLAY"] = env.get("DISPLAY", ":0")
    else:
        env.pop("HUTCH_SHELL_SELFTEST_VISIBLE", None)
        env.pop("HUTCH_SELFTEST_SHOT_DIR", None)
    args = [str(SHELL), "--selftest", name, "--app-data", str(app_data)]
    process = subprocess.Popen(args, cwd=ROOT, env=env, stdout=subprocess.PIPE,
                               stderr=subprocess.PIPE, text=True)
    shots: list[str] = []
    deadline = time.time() + timeout
    try:
        while process.poll() is None:
            if time.time() > deadline:
                process.kill()
                raise RuntimeError(f"selftest {name} timed out")
            if shot_dir is not None:
                for ready in sorted(shot_dir.glob("*.ready")):
                    go = ready.with_suffix(".go")
                    if go.exists():
                        continue
                    image = ready.with_suffix(".png")
                    capture_window(image)
                    go.write_text("go", encoding="utf-8")
                    shots.append(str(image))
            time.sleep(0.05)
        stdout, stderr = process.communicate(timeout=10)
    except Exception:
        process.kill()
        process.wait(timeout=5)
        raise
    report = None
    for line in reversed(stdout.splitlines()):
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(value, dict) and value.get("selftest") == name:
            report = value
            break
    if report is None:
        raise RuntimeError(
            f"selftest {name} produced no report; stdout tail: {stdout[-1500:]} "
            f"stderr tail: {stderr[-1500:]}")
    report["exit_code"] = process.returncode
    report["screenshots"] = shots
    if shot_dir is not None:
        for suffix in ("ready", "go"):
            for marker in shot_dir.glob(f"*.{suffix}"):
                marker.unlink()
    return report


def survivors(pids: list[int]) -> list[int]:
    return [pid for pid in cleanup(sorted(set(pids)))]


def run_cli(args: list[str]) -> dict:
    completed = subprocess.run(args, cwd=ROOT, capture_output=True, text=True, check=False)
    if completed.returncode != 0:
        raise RuntimeError(f"{' '.join(args)} failed: {completed.stderr.strip()}")
    return json.loads(completed.stdout)
