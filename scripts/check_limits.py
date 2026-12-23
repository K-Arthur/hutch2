#!/usr/bin/env python3
"""Enforce the size limits and the no-unfinished-markers rule from section 1."""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SKIP_DIRS = {".git", "target", "node_modules", "vendor", ".venv", "__pycache__", ".worktrees", ".agent"}
SCAN_SUFFIXES = {
    ".rs",
    ".ts",
    ".tsx",
    ".js",
    ".jsx",
    ".py",
    ".sh",
    ".toml",
    ".yml",
    ".yaml",
    ".css",
    ".html",
}
MAX_FILE_LINES = 400
MAX_FUNCTION_LINES = 60
MARKER = re.compile(r"\b(TO" r"DO|FIX" r"ME|XX" r"X)\b")
RUST_MACRO = re.compile(r"\b(to" r"do|unimple" r"mented)!\s*\(")
FN_START = re.compile(r"\bfn\s+[A-Za-z_]\w*\s*(?:<[^>]*>)?\s*\(")


def iter_files() -> list[Path]:
    files: list[Path] = []
    for path in ROOT.rglob("*"):
        if not path.is_file():
            continue
        if any(part in SKIP_DIRS for part in path.relative_to(ROOT).parts):
            continue
        if path.suffix in SCAN_SUFFIXES:
            files.append(path)
    return sorted(files)


def rust_function_lengths(path: Path, lines: list[str]) -> list[tuple[int, int]]:
    found: list[tuple[int, int]] = []
    index = 0
    while index < len(lines):
        line = lines[index]
        if line.lstrip().startswith("//") or not FN_START.search(line):
            index += 1
            continue
        start = index
        depth = 0
        opened = False
        cursor = index
        while cursor < len(lines):
            depth += lines[cursor].count("{") - lines[cursor].count("}")
            opened = opened or "{" in lines[cursor]
            if opened and depth <= 0:
                break
            cursor += 1
        if opened:
            found.append((start + 1, cursor - start + 1))
        index = cursor + 1
    return found


def main() -> int:
    failures: list[str] = []
    for path in iter_files():
        text = path.read_text(encoding="utf-8", errors="replace")
        lines = text.splitlines()
        relative = path.relative_to(ROOT)
        if len(lines) > MAX_FILE_LINES:
            failures.append(
                f"{relative}: {len(lines)} lines exceeds {MAX_FILE_LINES}"
            )
        for number, line in enumerate(lines, start=1):
            if MARKER.search(line) or RUST_MACRO.search(line):
                failures.append(f"{relative}:{number}: unfinished marker")
        if path.suffix == ".rs":
            for start, length in rust_function_lengths(path, lines):
                if length > MAX_FUNCTION_LINES:
                    failures.append(
                        f"{relative}:{start}: function is {length} lines, "
                        f"limit is {MAX_FUNCTION_LINES}"
                    )
    if failures:
        for failure in failures:
            print(f"FAIL {failure}")
        return 1
    print(f"OK {len(iter_files())} files checked")
    return 0


if __name__ == "__main__":
    sys.exit(main())
