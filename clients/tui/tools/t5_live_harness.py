#!/usr/bin/env python3
"""Shared PTY assertions/frame helpers for the T5 live proof."""
from __future__ import annotations

import json
import time
from pathlib import Path

from pty_probe import Session

ASSERTIONS: list[dict] = []
FRAMES: dict[str, str] = {}
KEYS: list[str] = []
ESC, ENTER, CTRL_G, CTRL_K, TAB = "\x1b", "\r", "\x07", "\x0b", "\t"
THEMES = [
    "Hutch Dark", "Hutch Light", "Dracula", "Nord", "Gruvbox Dark",
    "Solarized Dark", "Tokyo Night", "Catppuccin Mocha", "One Dark",
    "Monokai", "Ayu Dark", "Rose Pine", "Kanagawa", "Everforest Dark",
    "GitHub Dark", "Night Owl", "Palenight", "Synthwave 84",
]


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def wait_home(session: Session, timeout: float = 25) -> str:
    return wait_text(session, ["your assistant", "FIRST RUN"], timeout)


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


def frame(out: Path, name: str, session: Session, note: str) -> str:
    text = session.term.text()
    (out / name).write_text(text + ("" if text.endswith("\n") else "\n"), encoding="utf-8")
    (out / (name + ".json")).write_text(
        json.dumps({"file": name, "note": note}, indent=2) + "\n", encoding="utf-8"
    )
    FRAMES[name] = note
    return text


def capture(out: Path, session: Session, prefix: str, marker: str) -> tuple[str, str]:
    wait_text(session, marker, 20)
    time.sleep(0.15)
    session.pump(0.15)
    wide = frame(out, f"{prefix}-120x40.txt", session, f"{prefix} at 120x40")
    check(marker in wide, f"{prefix}: wide frame shows {marker}")
    check("Hutch needs at least 80 by 24 cells" not in wide, f"{prefix}: wide is real layout")
    session.resize(24, 80)
    time.sleep(0.35)
    session.pump(0.35)
    wait_text(session, marker, 8)
    compact = frame(out, f"{prefix}-80x24.txt", session, f"{prefix} at 80x24")
    check(marker in compact, f"{prefix}: compact frame shows {marker}")
    check("Hutch needs at least 80 by 24 cells" not in compact, f"{prefix}: compact is real layout")
    check(all(len(line) <= 80 for line in compact.splitlines()), f"{prefix}: compact width holds")
    session.resize(40, 120)
    time.sleep(0.35)
    session.pump(0.35)
    wait_text(session, marker, 8)
    return wide, compact


def goto(session: Session, key: str, marker: str) -> None:
    send(session, CTRL_G, "ctrl+g")
    wait_text(session, "Go to", 10)
    send(session, key, key)
    wait_text(session, marker, 15)


def wait_theme(session: Session, app_data: Path, name: str) -> None:
    for _ in range(100):
        session.pump(0.05)
        path = app_data / "desktop" / "tui-preferences.json"
        if path.exists():
            try:
                if json.loads(path.read_text(encoding="utf-8")).get("theme") == name:
                    return
            except json.JSONDecodeError:
                pass
    raise AssertionError(f"theme preference did not become {name}")


def palette(session: Session, query: str, marker: str) -> None:
    send(session, CTRL_K, "ctrl+k")
    wait_text(session, "command", 10)
    send(session, query, f"type:{query}")
    wait_text(session, query, 10)
    send(session, ENTER, "enter")
    wait_text(session, marker, 15)
    time.sleep(0.15)
    session.pump(0.15)
