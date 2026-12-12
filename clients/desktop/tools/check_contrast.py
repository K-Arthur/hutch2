#!/usr/bin/env python3
"""Compute the WCAG 2.2 AA contrast table from the generated tokens.

The Accessibility page's contrast table is the requirement; this script
recomputes every pair from the regenerated token values, in both modes, and
writes the exact numbers to design/evidence/contrast.md. A failing pair is
reported as failing, never rounded to a pass.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

DESKTOP = Path(__file__).resolve().parents[1]
TOKENS = DESKTOP / "web" / "src" / "tokens" / "tokens.json"
SPEC = DESKTOP / "design" / "accessibility-spec.json"
EVIDENCE = DESKTOP / "design" / "evidence" / "contrast.md"

HEX_RE = re.compile(r"#([0-9a-fA-F]{3,8})")
RGBA_RE = re.compile(r"rgba?\(([^)]+)\)")


def parse(value: str) -> tuple[float, float, float, float]:
    match = HEX_RE.fullmatch(value.strip())
    if match:
        digits = match.group(1)
        if len(digits) == 3:
            digits = "".join(char * 2 for char in digits)
        return (
            int(digits[0:2], 16),
            int(digits[2:4], 16),
            int(digits[4:6], 16),
            1.0,
        )
    match = RGBA_RE.fullmatch(value.strip())
    if not match:
        raise SystemExit(f"unsupported colour {value!r}")
    parts = [part.strip() for part in match.group(1).split(",")]
    return (
        float(parts[0]),
        float(parts[1]),
        float(parts[2]),
        float(parts[3]) if len(parts) == 4 else 1.0,
    )


def composite(foreground: tuple[float, ...], background: tuple[float, ...]) -> tuple[float, ...]:
    alpha = foreground[3]
    return (
        foreground[0] * alpha + background[0] * (1 - alpha),
        foreground[1] * alpha + background[1] * (1 - alpha),
        foreground[2] * alpha + background[2] * (1 - alpha),
        1.0,
    )


def luminance(color: tuple[float, ...]) -> float:
    def channel(value: float) -> float:
        value /= 255
        return value / 12.92 if value <= 0.03928 else ((value + 0.055) / 1.055) ** 2.4

    return 0.2126 * channel(color[0]) + 0.7152 * channel(color[1]) + 0.0722 * channel(color[2])


def ratio(foreground: str, background: str) -> float:
    fg = parse(foreground)
    bg = parse(background)
    if bg[3] < 1:
        bg = composite(bg, parse("#ffffff"))
    if fg[3] < 1:
        fg = composite(fg, bg)
    light = luminance(fg)
    dark = luminance(bg)
    return (max(light, dark) + 0.05) / (min(light, dark) + 0.05)


def main() -> int:
    tokens = json.loads(TOKENS.read_text(encoding="utf-8"))
    spec = json.loads(SPEC.read_text(encoding="utf-8"))
    lines = ["# S2.1 contrast table", "",
             "Computed by `clients/desktop/tools/check_contrast.py` from the regenerated tokens.",
             "The Figma column is the Accessibility page's own number; a difference over 0.1 is named.",
             "", "| Pair | Mode | Computed | Figma | Needs | Result |",
             "|---|---|---|---|---|---|"]
    failures = 0
    mismatches = 0
    for pair in spec["contrastPairs"]:
        for mode in ("dark", "light"):
            foreground = tokens["color"][mode][pair["foreground"]]
            background = tokens["color"][mode][pair["background"]]
            value = ratio(foreground, background)
            figma = pair["figmaRatios"][mode]
            passed = value >= pair["threshold"]
            if not passed:
                failures += 1
            delta = abs(value - figma) > 0.1
            if delta:
                mismatches += 1
            result = "Pass" if passed else "**Fail**"
            note = " (table mismatch)" if delta else ""
            lines.append(
                f"| {pair['label']} | {mode} | {value:.2f}:1 | {figma:.1f}:1 | "
                f"{pair['threshold']}:1 | {result}{note} |"
            )
    for item in spec.get("decorative", []):
        lines.append(f"| {item['label']} | both | n/a | n/a | none | {item['result']} |")
    lines.extend(["", f"**{failures} failing pair(s), {mismatches} table mismatch(es).**", ""])
    EVIDENCE.parent.mkdir(parents=True, exist_ok=True)
    EVIDENCE.write_text("\n".join(lines), encoding="utf-8")
    print("\n".join(lines))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
