#!/usr/bin/env python3
"""Drive the shipped TUI through first-run setup and record the proof.

The provider key is read from an environment variable and never appears in
argv, the evidence, or the child process environment. The driver also greps
the fresh app-data for the key before it writes the proof JSON.
"""
from __future__ import annotations

import argparse
import json
import os
import signal
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from live_proof import cli_json, wait, write_frame
from pty_probe import Session

PROMPT = "Reply with the single word READY. Do not call any tools."


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--app-data", required=True)
    parser.add_argument("--tui", required=True)
    parser.add_argument("--daemon", required=True)
    parser.add_argument("--evidence", required=True)
    parser.add_argument("--mode", choices=["hosted", "local"], default="hosted")
    parser.add_argument("--provider", default="openrouter")
    parser.add_argument("--local-provider", default="ollama")
    parser.add_argument("--workspace", default=None)
    parser.add_argument("--name", default="Miles")
    parser.add_argument("--key-env", default="HUTCH_SETUP_KEY")
    args = parser.parse_args()

    key = os.environ.get(args.key_env, "") if args.mode == "hosted" else ""
    if args.mode == "hosted" and not key.strip():
        raise SystemExit(f"set {args.key_env} to a real provider key")

    out = Path(args.evidence)
    out.mkdir(parents=True, exist_ok=True)
    workspace = (
        Path(args.workspace)
        if args.workspace
        else Path(args.app_data) / "workspace"
    )
    workspace.mkdir(parents=True, exist_ok=True)
    workspace = workspace.resolve()

    evidence: dict[str, object] = {
        "app_data": args.app_data,
        "mode": args.mode,
        "provider": args.provider if args.mode == "hosted" else args.local_provider,
        "workspace": str(workspace),
        "assistant_name": args.name,
        "steps": {},
        "frames": [],
    }
    session = Session(
        [args.tui, "--app-data", args.app_data, "--screen", "first-run"],
        session_env(args, out),
        rows=40,
        cols=120,
    )
    try:
        steps = drive(session, args, out, key, workspace, evidence)
        evidence["steps"] = steps
    finally:
        quit_session(session)

    cleanup_daemon(args.app_data)
    records = read_records(args, workspace, key)
    evidence["records"] = records["summary"]
    evidence["key_material"] = records["key_material"]
    evidence["run"] = latest_run(args)
    evidence["processes_left"] = leftover_processes(args.app_data)
    evidence["ok"] = all(
        [
            all(evidence["steps"].values()),
            records["ok"],
            evidence["key_material"]["found"] is False,
            evidence["run"].get("state") == "completed",
            not evidence["processes_left"],
        ]
    )
    (out / "first-run-proof.json").write_text(
        json.dumps(evidence, indent=2) + "\n", encoding="utf-8"
    )
    print(json.dumps(evidence, indent=2))
    return 0 if evidence["ok"] else 1


def session_env(args: argparse.Namespace, out: Path) -> dict[str, str]:
    env = os.environ.copy()
    for name in [
        "HUTCH_DAEMON_URL",
        "HUTCH_CHANNEL_TOKEN",
        "HUTCH_SETUP_KEY",
        args.key_env,
    ]:
        env.pop(name, None)
    env.update(
        {
            "HUTCH_APP_DATA": args.app_data,
            "HUTCH_DAEMON_BIN": args.daemon,
            "HUTCH_TUI_TIMING_LOG": str(out / "timing-first-run"),
            "TERM": "xterm-256color",
            "COLORTERM": "truecolor",
        }
    )
    return env


def drive(
    session: Session,
    args: argparse.Namespace,
    out: Path,
    key: str,
    workspace: Path,
    evidence: dict[str, object],
) -> dict[str, bool]:
    steps: dict[str, bool] = {}
    if not wait(session, lambda text: "FIRST RUN" in text, 60):
        raise SystemExit("first-run screen did not appear:\n" + session.term.text())
    frame(session, out, evidence, "first-run-fresh-120x40.txt", "fresh app-data")
    steps["daemon_found"] = "Daemon found on this machine" in session.term.text()

    if "press s to start" in session.term.text():
        session.send("s")
        steps["engine_started"] = wait(
            session, lambda text: "press s to start" not in text, 60
        )
    else:
        steps["engine_started"] = True

    if args.mode == "hosted":
        session.send("a")
        wait(session, lambda text: "provider:" in text, 10)
        for _ in range({"openrouter": 0, "anthropic": 1, "openai": 2}.get(args.provider, 0)):
            session.send("\t")
            time.sleep(0.05)
        session.send(key)
        session.send("\r")
        steps["provider_connected"] = wait_connected(session, 180)
    else:
        session.send("c")
        wait(session, lambda text: "local:" in text, 10)
        session.send("\r")
        listed = wait(session, lambda text: "press a number" in text, 60)
        steps["local_listed"] = listed
        session.send("1")
        steps["provider_connected"] = wait_connected(session, 240)
    frame(session, out, evidence, "first-run-model-120x40.txt", "model connected")

    session.send("w")
    wait(session, lambda text: "workspace path" in text, 10)
    session.send(str(workspace))
    session.send("\r")
    steps["workspace_set"] = wait(
        session,
        lambda text: "workspace set to" in text
        or (f"workspace: {workspace}" in text),
        30,
    )
    frame(session, out, evidence, "first-run-workspace-120x40.txt", "workspace set")

    session.send(args.name)
    session.send("\r")
    steps["assistant_named"] = wait(
        session,
        lambda text: f"main assistant is now {args.name}" in text
        or f"current: {args.name}" in text
        or "your assistant, on your machine" in text,
        30,
    )
    if wait(session, lambda text: "your assistant, on your machine" in text, 30):
        session.send(PROMPT)
        session.send("\r")
        wait(session, lambda text: "working" in text or "send failed" in text, 20)
        steps["first_run_completed"] = wait(
            session,
            lambda text: "completed" in text or "failed" in text,
            180,
        )
    else:
        steps["first_run_completed"] = False
    frame(session, out, evidence, "first-run-completed-120x40.txt", "first real run")
    session.resize(24, 80)
    time.sleep(0.4)
    session.pump(0.5)
    frame(session, out, evidence, "first-run-80x24.txt", "compact first run")
    session.resize(40, 120)
    time.sleep(0.4)
    session.pump(0.5)
    return steps


def wait_connected(session: Session, timeout: float) -> bool:
    return wait(
        session,
        lambda text: "connected:" in text
        or "connect failed" in text
        or "local probe failed" in text
        or "local connect failed" in text,
        timeout,
    ) and "connected:" in session.term.text()


def frame(
    session: Session,
    out: Path,
    evidence: dict[str, object],
    name: str,
    note: str,
) -> None:
    write_frame(out, name, session, note)
    frames = evidence.get("frames")
    if isinstance(frames, list):
        frames.append(name)


def quit_session(session: Session) -> None:
    try:
        if session.proc.poll() is None:
            session.send("\x03")
            time.sleep(0.2)
            session.send("\x03")
            deadline = time.time() + 15
            while time.time() < deadline and session.proc.poll() is None:
                session.pump(0.1)
    finally:
        session.close()


def read_records(
    args: argparse.Namespace, workspace: Path, key: str
) -> dict[str, object]:
    app_data = Path(args.app_data)
    provider_id = args.provider if args.mode == "hosted" else args.local_provider
    provider = read_json(app_data / "providers" / f"{provider_id}.json")
    router = read_json(app_data / "router.json")
    policy = read_json(app_data / "policy" / "policy.json")
    bot = read_json(app_data / "bots" / "default.json")
    marker = read_json(app_data / "desktop" / "onboarding.json")
    choice = router.get("bots", {}).get("default", {})
    summary = {
        "provider": provider_id,
        "key_ref": provider.get("provider", {}).get("auth", {}).get("credential_ref"),
        "auth_method": provider.get("provider", {}).get("auth", {}).get("method"),
        "model": choice.get("model"),
        "workspace": policy.get("workspace"),
        "assistant": bot.get("name"),
        "assistant_workspace": bot.get("workspace"),
        "test_run_id": marker.get("test_run_id"),
    }
    ok = (
        summary["model"] is not None
        and summary["workspace"] == str(workspace)
        and summary["assistant"] == args.name
        and summary["assistant_workspace"] == str(workspace)
        and summary["test_run_id"] is not None
    )
    key_material = scan_for_key([app_data, Path(args.evidence)], key)
    return {"ok": ok, "summary": summary, "key_material": key_material}


def scan_for_key(roots: list[Path], key: str) -> dict[str, object]:
    searched = 0
    hits: list[str] = []
    needle = key.encode() if key else b""
    for root in roots:
        for path in root.rglob("*"):
            if not path.is_file():
                continue
            searched += 1
            try:
                data = path.read_bytes()
            except OSError:
                continue
            if needle and needle in data:
                hits.append(str(path))
    return {"found": bool(hits), "files_searched": searched, "hits": hits}


def latest_run(args: argparse.Namespace) -> dict[str, object]:
    try:
        runs = cli_json(args.daemon, ["runs", "--app-data", args.app_data])
    except (subprocess.CalledProcessError, json.JSONDecodeError, OSError) as error:
        return {"state": f"unavailable: {error}"}
    if not isinstance(runs, list) or not runs:
        return {"state": "no runs recorded"}
    run = runs[0]
    return {
        "id": run.get("id"),
        "state": run.get("state"),
        "terminal": run.get("terminal"),
        "prompt": run.get("prompt"),
    }


def leftover_processes(app_data: str) -> list[int]:
    pids: list[int] = []
    proc = Path("/proc")
    if not proc.is_dir():
        return pids
    marker = app_data.encode()
    skip = {os.getpid(), os.getppid()}
    for entry in proc.iterdir():
        if not entry.name.isdigit():
            continue
        pid = int(entry.name)
        if pid in skip:
            continue
        try:
            raw = (entry / "cmdline").read_bytes()
        except OSError:
            continue
        parts = raw.split(b"\x00")
        if not parts or not parts[0]:
            continue
        executable = parts[0].rsplit(b"/", 1)[-1]
        command = b" ".join(parts)
        if executable in {b"hutch-daemon", b"hutch-tui"} and marker in command:
            pids.append(pid)
            continue
        if executable == b"zeroclaw":
            try:
                environ = (entry / "environ").read_bytes()
            except OSError:
                continue
            if marker in environ:
                pids.append(pid)
    return pids


def cleanup_daemon(app_data: str) -> None:
    for _ in range(40):
        pids = leftover_processes(app_data)
        if not pids:
            return
        for pid in pids:
            try:
                os.kill(pid, signal.SIGTERM)
            except OSError:
                pass
        time.sleep(0.25)
    for pid in leftover_processes(app_data):
        try:
            os.kill(pid, signal.SIGKILL)
        except OSError:
            pass


def read_json(path: Path) -> dict[str, object]:
    return json.loads(path.read_text(encoding="utf-8"))


if __name__ == "__main__":
    raise SystemExit(main())
