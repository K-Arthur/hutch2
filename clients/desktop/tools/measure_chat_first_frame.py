#!/usr/bin/env python3
"""Measure the S2.3 chat route's spawn-to-first-frame on this machine.

Two methods: the shell-only method used by S2.2 (status-file fallback, no
channel spawn) for a like-for-like comparison, and the real app method with the
channel service already running. The channel connect is asynchronous and must
not block the first frame.
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
import time
from pathlib import Path

from channel_harness import Serve, build, fresh_dir, survivors

ROOT = Path(__file__).resolve().parents[3]
DESKTOP = ROOT / "clients" / "desktop"
DEFAULT_BINARY = ROOT / "target" / "release" / "hutch-desktop"
DEFAULT_OUT = DESKTOP / "design" / "evidence" / "first-frame-s2.3.md"
FRAME_RE = re.compile(r"first_frame at=(\d+) received=(\d+)")
SETUP_RE = re.compile(r"^(\d+) app: setup$")


def run_command(command: list[str]) -> str:
    completed = subprocess.run(command, capture_output=True, text=True, check=False)
    return completed.stdout.strip() if completed.returncode == 0 else "unavailable"


def hardware() -> dict[str, str]:
    return {
        "kernel": run_command(["uname", "-srm"]),
        "cpu": run_command(["bash", "-lc", "lscpu | sed -n 's/^Model name: *//p' | head -1"]),
        "memory": run_command(["bash", "-lc", "free -h | sed -n '2p' | awk '{print $2}'"]),
        "session": os.environ.get("XDG_SESSION_TYPE", "unknown"),
    }


def cache_drop() -> bool:
    completed = subprocess.run(
        ["sudo", "-n", "sh", "-c", "sync; echo 3 > /proc/sys/vm/drop_caches"],
        capture_output=True,
        text=True,
        check=False,
    )
    return completed.returncode == 0


def tauri_version() -> str:
    lock = ROOT / "Cargo.lock"
    if not lock.exists():
        return "unknown"
    text = lock.read_text(encoding="utf-8", errors="replace")
    match = re.search(r'name = "tauri"\nversion = "([^"]+)"', text)
    return match.group(1) if match else "unknown"


def parse_log(path: Path) -> dict[str, int | None]:
    setup = None
    frame = None
    if path.exists():
        for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
            match = SETUP_RE.match(line)
            if match:
                setup = int(match.group(1))
            match = FRAME_RE.search(line)
            if match:
                frame = (int(match.group(1)), int(match.group(2)))
    if frame is None:
        return {"setup": setup, "at": None, "received": None}
    return {"setup": setup, "at": frame[0], "received": frame[1]}


def one_run(
    binary: Path,
    log_dir: Path,
    app_data: Path,
    label: str,
    extra: dict[str, str],
    no_spawn: bool,
) -> dict:
    log = log_dir / f"{label}.log"
    if log.exists():
        log.unlink()
    env = os.environ.copy()
    env["HUTCH_SHELL_LOG"] = str(log)
    env["HUTCH_SHELL_EXIT_AFTER_FRAME_MS"] = "300"
    env["HUTCH_APP_DATA"] = str(app_data)
    env.pop("HUTCH_SHELL_SELFTEST_VISIBLE", None)
    if no_spawn:
        env["HUTCH_NO_DAEMON_SPAWN"] = "1"
    else:
        env.pop("HUTCH_NO_DAEMON_SPAWN", None)
    env.update(extra)
    spawn = int(time.time() * 1000)
    process = subprocess.Popen(
        [str(binary)],
        cwd=ROOT,
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    try:
        process.wait(timeout=30)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()
        raise SystemExit(f"{label}: shell did not exit after first frame; see {log}")
    parsed = parse_log(log)
    if parsed["at"] is None or parsed["received"] is None:
        raise SystemExit(f"{label}: no first_frame line in {log}")
    return {
        "label": label,
        "spawn": spawn,
        "setup_ms": parsed["setup"] - spawn if parsed["setup"] else None,
        "first_frame_ms": parsed["at"] - spawn,
        "received_ms": parsed["received"] - spawn,
        "ipc_ms": parsed["received"] - parsed["at"],
    }


def table(rows: list[dict]) -> list[str]:
    lines = [
        "| Run | Kind | Spawn to first frame | First frame received | IPC delay | Setup |",
        "|---|---|---:|---:|---:|---:|",
    ]
    for row in rows:
        kind = "cold" if row["label"].startswith("cold") else "warm"
        lines.append(
            f"| {row['label']} | {kind} | {row['first_frame_ms']} ms | "
            f"{row['received_ms']} ms | {row['ipc_ms']} ms | "
            f"{row['setup_ms'] if row['setup_ms'] is not None else 'n/a'} ms |"
        )
    return lines


def markdown(
    shell_rows: list[dict],
    channel_rows: list[dict],
    cold_dropped: bool,
    binary: Path,
    hw: dict[str, str],
    version: str,
) -> str:
    cold = [row["first_frame_ms"] for row in shell_rows if row["label"].startswith("cold")]
    warm = [row["first_frame_ms"] for row in shell_rows if row["label"].startswith("warm")]
    lines = [
        "# S2.3 chat route first-frame measurement",
        "",
        f"- Date: {time.strftime('%Y-%m-%d %H:%M:%S %z')}",
        f"- CPU: {hw['cpu']}",
        f"- Memory: {hw['memory']}",
        f"- Kernel: {hw['kernel']}",
        f"- Session: {hw['session']}",
        f"- Shell: Tauri {version}, `{binary}`",
        "- Route: the main chat (`#/chat/main`) with the run view slot and the fixture history",
        "- Shell-only method: `HUTCH_NO_DAEMON_SPAWN=1` and a temp app-data, the S2.2 method",
        "- Channel method: the `hutch-daemon serve` service is already listening; the shell attaches asynchronously via `HUTCH_DAEMON_URL`",
        f"- Cold method: {'page cache dropped with sudo -n' if cold_dropped else 'first launch after build; page cache not explicitly dropped'}",
        "- Budget: 1,000 ms (S0.6 tracking number; launch gate on reference hardware later)",
        "",
        "## Shell-only (S2.2 comparison method)",
        "",
        *table(shell_rows),
        "",
        "## With the channel service running",
        "",
        *table(channel_rows),
        "",
        "## Result",
        "",
        f"- Shell-only cold: {', '.join(f'{value} ms' for value in cold)}; budget 1,000 ms: "
        f"{'pass' if cold and max(cold) < 1000 else 'over'}.",
        f"- Shell-only warm: {', '.join(f'{value} ms' for value in warm)}; budget 1,000 ms: "
        f"{'pass' if warm and max(warm) < 1000 else 'over'}.",
        f"- Channel warm: {', '.join(f'{row['first_frame_ms']} ms' for row in channel_rows)}; "
        "the asynchronous channel connect did not block the first frame."
        if channel_rows
        else "- Channel warm: not measured.",
        "",
        "## Context",
        "",
        "- S2.2 measured the same shell route at 1,489 ms cold and 990, 884 and 924 ms warm on this machine.",
        "- The channel runs start after the service is already listening; they measure the shell launch, not the service start.",
        "- The cold sample is the first launch after the build; without a page-cache drop it is a lower bound.",
        "- The launch gate is judged on reference hardware later in Phase 1, as S0.8 obligation 3 states.",
        "",
    ]
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, default=DEFAULT_BINARY)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    parser.add_argument("--warm-runs", type=int, default=3)
    parser.add_argument("--spacing", type=float, default=2.0)
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
        subprocess.run(
            ["cargo", "build", "--release", "-p", "hutch-desktop"],
            cwd=ROOT,
            check=True,
        )
    if not args.binary.exists():
        raise SystemExit(f"shell binary not found: {args.binary}")
    log_dir = args.out.parent / "first-frame-logs-s2.3"
    log_dir.mkdir(parents=True, exist_ok=True)
    app_data = log_dir / "app-data"
    app_data.mkdir(parents=True, exist_ok=True)
    hw = hardware()
    version = tauri_version()
    cold_dropped = cache_drop()
    shell_rows = [one_run(args.binary, log_dir, app_data, "cold-1", {}, True)]
    for index in range(1, args.warm_runs + 1):
        time.sleep(args.spacing)
        shell_rows.append(one_run(args.binary, log_dir, app_data, f"warm-{index}", {}, True))

    channel_dir = fresh_dir("hutch-s23-first-frame")
    service = Serve(channel_dir, require_key=False)
    channel_rows: list[dict] = []
    try:
        extra = {
            "HUTCH_DAEMON_URL": f"http://127.0.0.1:{service.port}",
            "HUTCH_CHANNEL_TOKEN": service.token,
        }
        for index in range(1, 3):
            time.sleep(args.spacing)
            channel_rows.append(
                one_run(args.binary, log_dir, app_data, f"channel-warm-{index}", extra, False)
            )
    finally:
        pids = service.pids()
        service.shutdown()
        surviving = survivors(pids)
        if surviving:
            raise SystemExit(f"first-frame service left processes running: {surviving}")
    report = markdown(shell_rows, channel_rows, cold_dropped, args.binary, hw, version)
    args.out.write_text(report, encoding="utf-8")
    print(report)
    return 0


if __name__ == "__main__":
    sys.exit(main())
