#!/usr/bin/env python3
"""Measure TUI and desktop start time and idle footprint in one session."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import signal
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_probe import Session

CLK = os.sysconf(os.sysconf_names["SC_CLK_TCK"])


def sha_prefix(path: str) -> str:
    digest = hashlib.sha256(Path(path).read_bytes()).hexdigest()
    return digest[:16]


def parse_at(path: Path) -> tuple[int | None, int | None]:
    if not path.exists():
        return None, None
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        match = re.search(r"first_frame .*at=(\d+)", line)
        if match:
            return int(match.group(1)), None
    return None, None


def wait_at(path: Path, timeout: float) -> int:
    deadline = time.time() + timeout
    while time.time() < deadline:
        at, _ = parse_at(path)
        if at is not None:
            return at
        time.sleep(0.02)
    raise RuntimeError(f"no first_frame line in {path}")


def proc_children() -> dict[int, list[int]]:
    children: dict[int, list[int]] = {}
    for entry in os.listdir("/proc"):
        if not entry.isdigit():
            continue
        pid = int(entry)
        try:
            text = Path(f"/proc/{pid}/stat").read_text()
        except OSError:
            continue
        close = text.rfind(")")
        if close < 0:
            continue
        parts = text[close + 1 :].split()
        if len(parts) < 2:
            continue
        children.setdefault(int(parts[1]), []).append(pid)
    return children


def tree_pids(root: int) -> list[int]:
    children = proc_children()
    seen: list[int] = []
    stack = [root]
    while stack:
        pid = stack.pop()
        if pid in seen:
            continue
        seen.append(pid)
        stack.extend(children.get(pid, []))
    return seen


def sample_tree(root: int) -> dict:
    pids = tree_pids(root)
    ticks = 0
    rss_kb = 0
    for pid in pids:
        try:
            stat = Path(f"/proc/{pid}/stat").read_text()
            close = stat.rfind(")")
            parts = stat[close + 1 :].split()
            ticks += int(parts[11]) + int(parts[12])
            status = Path(f"/proc/{pid}/status").read_text()
            for line in status.splitlines():
                if line.startswith("VmRSS:"):
                    rss_kb += int(line.split()[1])
                    break
        except (OSError, IndexError, ValueError):
            continue
    return {"pids": pids, "ticks": ticks, "rss_kb": rss_kb}


def idle_measure(root_pid: int, settle: float, window: float) -> dict:
    time.sleep(settle)
    first = sample_tree(root_pid)
    started = time.monotonic()
    time.sleep(window)
    elapsed = time.monotonic() - started
    second = sample_tree(root_pid)
    delta_ticks = max(0, second["ticks"] - first["ticks"])
    cpu_percent = (delta_ticks / CLK) / elapsed * 100.0
    return {
        "cpu_percent": round(cpu_percent, 3),
        "cpu_ticks_delta": delta_ticks,
        "window_seconds": round(elapsed, 3),
        "rss_kb": second["rss_kb"],
        "rss_mib": round(second["rss_kb"] / 1024.0, 2),
        "process_count": len(second["pids"]),
        "pids": second["pids"],
    }


def desktop_env(app_data: str, port: int, token: str, log: str, initial_route: str | None) -> dict[str, str]:
    env = os.environ.copy()
    env["HUTCH_APP_DATA"] = app_data
    env["HUTCH_DAEMON_URL"] = f"http://127.0.0.1:{port}"
    env["HUTCH_CHANNEL_TOKEN"] = token
    env["HUTCH_SHELL_LOG"] = log
    env.pop("HUTCH_NO_DAEMON_SPAWN", None)
    env.pop("HUTCH_SHELL_EXIT_AFTER_FRAME_MS", None)
    if initial_route:
        env["HUTCH_INITIAL_ROUTE"] = initial_route
    return env


def tui_env(app_data: str, port: int, token: str, timing: str) -> dict[str, str]:
    env = os.environ.copy()
    env["HUTCH_APP_DATA"] = app_data
    env["HUTCH_DAEMON_URL"] = f"http://127.0.0.1:{port}"
    env["HUTCH_CHANNEL_TOKEN"] = token
    env["HUTCH_TUI_TIMING_LOG"] = timing
    env.pop("HUTCH_NO_DAEMON_SPAWN", None)
    env["TERM"] = "xterm-256color"
    env["COLORTERM"] = "truecolor"
    return env


def desktop_start(binary: str, app_data: str, port: int, token: str, log_dir: Path, label: str) -> int:
    log = log_dir / f"desktop-{label}.log"
    if log.exists():
        log.unlink()
    env = desktop_env(app_data, port, token, str(log), "#/chat/main")
    env["HUTCH_SHELL_EXIT_AFTER_FRAME_MS"] = "300"
    spawn = int(time.time() * 1000)
    proc = subprocess.Popen([binary], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    proc.wait(timeout=30)
    at = wait_at(log, 5)
    return at - spawn


def desktop_idle(binary: str, app_data: str, port: int, token: str, log_dir: Path, settle: float, window: float) -> dict:
    log = log_dir / "desktop-idle.log"
    if log.exists():
        log.unlink()
    env = desktop_env(app_data, port, token, str(log), "#/chat/main")
    proc = subprocess.Popen(
        [binary], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True
    )
    try:
        wait_at(log, 30)
        result = idle_measure(proc.pid, settle, window)
    finally:
        try:
            os.killpg(proc.pid, signal.SIGTERM)
        except OSError:
            proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            os.killpg(proc.pid, signal.SIGKILL)
            proc.wait(timeout=5)
        for pid in tree_pids(proc.pid):
            try:
                os.kill(pid, signal.SIGKILL)
            except OSError:
                pass
    return result


def tui_start(binary: str, app_data: str, port: int, token: str, log_dir: Path, label: str) -> int:
    timing = log_dir / f"tui-{label}.timing"
    if timing.exists():
        timing.unlink()
    env = tui_env(app_data, port, token, str(timing))
    session = Session([binary, "--app-data", app_data], env, rows=40, cols=120)
    try:
        at = wait_at(timing, 20)
        elapsed = at - session.spawn_ms
        session.send("\x03")
        time.sleep(0.15)
        session.send("\x03")
        deadline = time.time() + 10
        while time.time() < deadline and session.proc.poll() is None:
            session.pump(0.05)
        return elapsed
    finally:
        session.close()


def tui_idle(binary: str, app_data: str, port: int, token: str, log_dir: Path, settle: float, window: float) -> dict:
    timing = log_dir / "tui-idle.timing"
    if timing.exists():
        timing.unlink()
    env = tui_env(app_data, port, token, str(timing))
    session = Session([binary, "--app-data", app_data], env, rows=40, cols=120)
    try:
        wait_at(timing, 20)
        result = idle_measure(session.proc.pid, settle, window)
    finally:
        session.send("\x03")
        time.sleep(0.15)
        session.send("\x03")
        deadline = time.time() + 10
        while time.time() < deadline and session.proc.poll() is None:
            session.pump(0.05)
        session.close()
    return result


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--app-data", required=True)
    parser.add_argument("--tui", required=True)
    parser.add_argument("--desktop", required=True)
    parser.add_argument("--daemon", required=True)
    parser.add_argument("--evidence", required=True)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--settle", type=float, default=5.0)
    parser.add_argument("--window", type=float, default=10.0)
    args = parser.parse_args()
    out = Path(args.evidence)
    out.mkdir(parents=True, exist_ok=True)
    log_dir = out / "footprint-logs"
    log_dir.mkdir(parents=True, exist_ok=True)
    token = f"measure-{os.getpid()}-{int(time.time() * 1000)}"
    env = os.environ.copy()
    env["HUTCH_CHANNEL_TOKEN"] = token
    service = subprocess.Popen(
        [args.daemon, "serve", "--app-data", args.app_data, "--port", "0"],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
    )
    try:
        line = service.stdout.readline().strip()
        port = json.loads(line)["port"]
        desktop_start(args.desktop, args.app_data, port, token, log_dir, "warmup")
        tui_start(args.tui, args.app_data, port, token, log_dir, "warmup")
        desktop_starts = [
            desktop_start(args.desktop, args.app_data, port, token, log_dir, f"warm-{i}")
            for i in range(1, args.runs + 1)
        ]
        tui_starts = [
            tui_start(args.tui, args.app_data, port, token, log_dir, f"warm-{i}")
            for i in range(1, args.runs + 1)
        ]
        desktop_idle_result = desktop_idle(args.desktop, args.app_data, port, token, log_dir, args.settle, args.window)
        tui_idle_result = tui_idle(args.tui, args.app_data, port, token, log_dir, args.settle, args.window)
    finally:
        try:
            request = urllib.request.Request(
                f"http://127.0.0.1:{port}/v1/daemon/shutdown",
                data=b"{}",
                headers={
                    "Authorization": f"Bearer {token}",
                    "Idempotency-Key": f"measure-shutdown-{os.getpid()}",
                    "Content-Type": "application/json",
                },
                method="POST",
            )
            urllib.request.urlopen(request, timeout=3).read()
        except Exception:
            pass
        try:
            service.wait(timeout=5)
        except subprocess.TimeoutExpired:
            service.terminate()
            service.wait(timeout=5)
    result = {
        "method": {
            "session": "one session, same machine, one real hutch-daemon serve channel already listening",
            "attach": "both clients attach through HUTCH_DAEMON_URL + HUTCH_CHANNEL_TOKEN; no daemon spawn",
            "start_time": "parent spawn epoch to first_frame epoch from each client's first-frame log",
            "idle": f"tree RSS and CPU ticks after {args.settle}s settle over {args.window}s window (/proc)",
            "desktop_route": "#/chat/main",
            "tui_screen": "default launch screen (Screen 14 Start)",
            "tui_binary_sha256_16": sha_prefix(args.tui),
            "desktop_binary_sha256_16": sha_prefix(args.desktop),
            "daemon_sha256_16": sha_prefix(args.daemon),
            "app_data": args.app_data,
            "clock_ticks_per_second": CLK,
        },
        "desktop": {"starts_ms": desktop_starts, "idle": desktop_idle_result},
        "tui": {"starts_ms": tui_starts, "idle": tui_idle_result},
    }
    (out / "footprint.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
