#!/usr/bin/env python3
"""Verify the generated tokens and the component token discipline.

The generator is deterministic: re-running it must not change a byte. The
component sources must not contain raw colours or raw visual pixel sizes; those
belong in the generated tokens or the reviewed metrics file.
"""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

DESKTOP = Path(__file__).resolve().parents[1]
REPO = DESKTOP.parents[1]
TOKENS = DESKTOP / "web" / "src" / "tokens"
COMPONENTS = DESKTOP / "web" / "src" / "components"
GENERATED = [
    TOKENS / "tokens.json",
    TOKENS / "tokens.colors.generated.css",
    TOKENS / "tokens.type.generated.css",
    TOKENS / "tokens.scales.generated.css",
    TOKENS / "tokens.accessibility.generated.css",
    TOKENS / "assets.generated.css",
    TOKENS / "assets.generated.js",
    TOKENS / "accessibility.generated.js",
    DESKTOP / "design" / "evidence" / "token-diff.md",
]
RAW_COLOUR = re.compile(r"#[0-9a-fA-F]{3,8}\b|rgba?\(|hsla?\(")
RAW_PX = re.compile(r"(?<![\w-])(\d+(?:\.\d+)?)px\b")
SKIP_COMPONENTS = {"base.js", "index.js"}


def read_all() -> dict[str, bytes]:
    result = {}
    for path in GENERATED:
        if not path.exists():
            raise SystemExit(f"missing generated file: {path.relative_to(REPO)}")
        result[str(path)] = path.read_bytes()
    return result


def check_component_sources() -> tuple[int, int, int]:
    files = [
        path for path in sorted(COMPONENTS.glob("*.js"))
        if path.name not in SKIP_COMPONENTS
    ]
    colours = 0
    pixels = 0
    for path in files:
        text = path.read_text(encoding="utf-8")
        for line_number, line in enumerate(text.splitlines(), start=1):
            if line.strip().startswith(("@media", "@container")):
                continue
            if RAW_COLOUR.search(line):
                print(f"FAIL raw colour {path.relative_to(REPO)}:{line_number}: {line.strip()}")
                colours += 1
            if RAW_PX.search(line):
                print(f"FAIL raw pixel size {path.relative_to(REPO)}:{line_number}: {line.strip()}")
                pixels += 1
    return len(files), colours, pixels


def check_token_shape() -> dict[str, int]:
    import json

    tokens = json.loads((TOKENS / "tokens.json").read_text(encoding="utf-8"))
    counts = {
        "colours": len(tokens["color"]["all"]["dark"]),
        "roles": len(tokens["color"]["dark"]),
        "extras": len(tokens["color"]["extras"]["dark"]),
        "text_styles": len(tokens["typography"]["allStyles"]),
        "radii": len(tokens["radius"]["all"]),
        "spacing": len(tokens["spacing"]["all"]),
        "avatars": len(tokens["avatar"]["assets"]),
        "icons": len(tokens["icons"]),
    }
    expected = {
        "colours": 31, "roles": 24, "extras": 7, "text_styles": 55,
        "radii": 13, "spacing": 19, "avatars": 40, "icons": 68,
    }
    if counts != expected:
        raise SystemExit(f"token shape mismatch: {counts} != {expected}")
    for path in GENERATED:
        if path.suffix in {".css", ".js"} and path.name != "tokens.json":
            head = path.read_text(encoding="utf-8")[:80]
            if "GENERATED" not in head:
                raise SystemExit(f"{path.relative_to(REPO)} is not marked generated")
    return counts


def main() -> int:
    before = read_all()
    completed = subprocess.run(
        [sys.executable, str(DESKTOP / "tools" / "generate_tokens.py")],
        cwd=REPO,
        check=False,
        capture_output=True,
        text=True,
    )
    if completed.returncode != 0:
        print(completed.stdout)
        print(completed.stderr, file=sys.stderr)
        raise SystemExit("generator failed")
    after = read_all()
    changed = [path for path in before if before[path] != after[path]]
    if changed:
        for path in changed:
            print(f"FAIL generated file changed on re-run: {Path(path).relative_to(REPO)}")
        raise SystemExit("generated output is not deterministic or was hand-edited")
    files, colours, pixels = check_component_sources()
    if colours or pixels:
        raise SystemExit(f"{colours} raw colours, {pixels} raw pixel sizes in components")
    counts = check_token_shape()
    print(
        f"OK tokens idempotent; 0 raw colours; 0 raw pixel sizes in {files} components; "
        f"{counts['colours']} colour variables, {counts['text_styles']} text styles, "
        f"{counts['radii']} radii, {counts['spacing']} spacing values, "
        f"{counts['avatars']} avatars, {counts['icons']} icons"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
