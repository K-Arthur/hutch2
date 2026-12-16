#!/usr/bin/env python3
"""Shared PTY assertions and frame helpers for the T4 live proof."""
from __future__ import annotations

import json
import time
from pathlib import Path

from pty_probe import Session
from t2_live_support import Serve

ASSERTIONS: list[dict] = []
FRAMES: dict[str, str] = {}
KEYS: list[str] = []
ESC, ENTER, TAB = "\x1b", "\r", "\t"
CTRL_G, CTRL_K, CTRL_P, CTRL_W = "\x07", "\x0b", "\x10", "\x17"
PRIVATE_LABEL = "Private, not saved"
SECRET_PROMPT = "T4_PRIVATE private salary question"
SECRET_REPLY = "PRIVATE-ECHO"


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def send(session: Session, data: str, label: str) -> None:
    KEYS.append(label)
    session.send(data)
    if data == ESC:
        time.sleep(0.12)


def wait_text(session: Session, needles, timeout: float = 25) -> str:
    if isinstance(needles, str):
        needles = [needles]
    deadline = time.time() + timeout
    while time.time() < deadline:
        session.pump(0.1)
        text = session.term.text()
        if any(needle in text for needle in needles):
            return text
        if session.exit_code is not None:
            break
    return session.term.text()


def snap(session: Session, wait: float = 0.18) -> str:
    time.sleep(wait)
    session.pump(wait)
    return session.term.text()


def frame(out: Path, name: str, session: Session, note: str) -> str:
    text = session.term.text()
    (out / name).write_text(text + ("" if text.endswith("\n") else "\n"), encoding="utf-8")
    (out / (name + ".json")).write_text(
        json.dumps({"file": name, "note": note}, indent=2) + "\n", encoding="utf-8")
    FRAMES[name] = note
    return text


def palette(session: Session, query: str, marker: str, timeout: float = 15) -> str:
    send(session, CTRL_K, "ctrl+k")
    wait_text(session, "command", 8)
    time.sleep(0.1)
    send(session, query, f"type:{query}")
    wait_text(session, query, 8)
    time.sleep(0.1)
    send(session, ENTER, "enter")
    return wait_text(session, marker, timeout)


def resize(session: Session, rows: int, cols: int) -> None:
    session.resize(rows, cols)
    time.sleep(0.4)
    session.pump(0.4)


def capture_both(out: Path, session: Session, name: str, marker: str) -> tuple[str, str]:
    wait_text(session, marker, 20)
    wide = snap(session)
    frame(out, f"{name}-120x40.txt", session, f"{name} at 120x40")
    check(marker in wide, f"{name}: wide frame shows {marker}")
    resize(session, 24, 80)
    compact = snap(session)
    frame(out, f"{name}-80x24.txt", session, f"{name} at 80x24")
    check(marker in compact, f"{name}: compact frame shows {marker}")
    check(all(len(line) <= 80 for line in compact.splitlines()),
          f"{name}: compact lines stay within 80 columns")
    check("Hutch needs at least 80 by 24 cells" not in compact,
          f"{name}: compact frame is the real layout")
    resize(session, 40, 120)
    snap(session)
    return wide, compact


def write_script(directory: Path, name: str, text: str) -> Path:
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / name
    path.write_text(text, encoding="utf-8")
    path.chmod(0o755)
    return path


def approve_coding_if_pending(service: Serve, run_id: str) -> bool:
    status, approvals = service.request("GET", f"/v1/approvals?state=pending&run_id={run_id}")
    if status != 200 or not approvals:
        return False
    approval = approvals[0]
    status, _ = service.request(
        "POST", f"/v1/approvals/{approval['id']}/decision", {"decision": "approve_once"})
    return status == 200


def wait_run_terminal(service: Serve, run_id: str, timeout: float = 40) -> dict:
    deadline = time.time() + timeout
    detail: dict = {}
    while time.time() < deadline:
        approve_coding_if_pending(service, run_id)
        status, detail = service.request("GET", f"/v1/runs/{run_id}/detail")
        if status == 200 and (detail.get("run") or {}).get("terminal"):
            return detail
        time.sleep(0.15)
    raise RuntimeError(f"run {run_id} never finished: {detail}")


def run_coding_artifact(service: Serve, workspace: Path) -> tuple[str, dict]:
    status, run = service.request("POST", "/v1/coding/runs", {
        "prompt": "Fix the planted bug in calculator.py.",
        "bot_id": "coding-bot", "chat_id": "chat-coding",
    })
    check(status == 201, f"coding run starts through the real daemon: {status} {run}")
    run_id = run["id"]
    detail = wait_run_terminal(service, run_id)
    check((detail.get("run") or {}).get("state") == "completed",
          f"coding run completes: {detail.get('run')}")
    raw = [r.get("raw") or {} for r in detail.get("unmapped") or []
           if r.get("source") == "hutch:coding"]
    artifacts = [a for a in raw if a.get("artifact_kind") == "coding_diff"]
    check(bool(artifacts), "run detail carries a real S1.11 coding_diff artifact")
    artifact = artifacts[-1]
    files = artifact.get("files") or []
    calc = [f for f in files if (f.get("display_path") or "").endswith("calculator.py")]
    check(bool(calc) and calc[0].get("added") == 1 and calc[0].get("removed") == 1,
          "S1.11 artifact carries calculator.py +1 -1")
    check(bool(calc[0].get("hunks")), "S1.11 artifact carries real hunks")
    check("return a + b" in (workspace / "calculator.py").read_text(encoding="utf-8"),
          "coding run fixed the workspace file")
    status, diff = service.request("GET", f"/v1/coding/runs/{run_id}/diff")
    check(status == 200 and diff.get("state") == "applied",
          f"daemon coding diff projection is applied: {diff.get('state')}")
    return run_id, artifact


def parse_store(app_data: Path) -> list[dict]:
    path = app_data / "transcript" / "events.jsonl"
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()
            if line.strip()]


def usd_label(amount: float) -> str:
    if amount == 0.0:
        return "$0.00"
    if abs(amount) >= 0.01:
        return f"${amount:.2f}"
    if abs(amount) >= 0.0001:
        return f"${amount:.4f}"
    return f"${amount:.6f}"


def forbidden_absent(text: str, forbidden: list[str]) -> bool:
    return all(item not in text for item in forbidden)


def lines_hold(text: str) -> bool:
    return all(len(line) <= 80 for line in text.splitlines())


def status_and_composer(text: str, state_word: str) -> bool:
    lines = text.splitlines()
    if not lines:
        return False
    status = lines[0]
    composer = "\n".join(lines[-6:])
    return state_word in status and ("enter" in composer and "send" in composer)


def stream_phrase(session: Session, out: Path, name: str, prompt: str,
                  check_pulse: bool) -> bool:
    palette(session, "main chat", "Main chat")
    snap(session)
    offset = len(session.raw)
    send(session, prompt, f"type:{prompt}")
    send(session, ENTER, "enter")
    wait_text(session, "T4CHUNK1", 15)
    mid = snap(session, 0.2)
    frame(out, f"{name}-mid-120x40.txt", session, f"{prompt} mid-stream")
    wait_text(session, "T4CHUNK8", 20)
    wait_text(session, "completed · run", 20)
    snap(session, 0.2)
    raw = bytes(session.raw[offset:]).decode("utf-8", "ignore")
    pulses = any(glyph in raw for glyph in ("◑", "◒"))
    if check_pulse:
        check(pulses, "default motion emits presence pulse frames while working")
        check(any(g in mid for g in ("● working", "◐ working", "◑ working", "◒ working")),
              "working state shown mid-stream")
    else:
        check(not pulses, "no pulse frames emitted when motion is stilled")
    return pulses
