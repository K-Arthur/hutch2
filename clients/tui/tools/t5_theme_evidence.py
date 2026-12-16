#!/usr/bin/env python3
"""T5 theme contrast measurements from the shipped TUI theme table."""
from __future__ import annotations

import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]

THEME_CORRECTIONS = [
    ("Nord", "error", "#bf616a", "#d07f89", "3:1 on surface-panel"),
    ("Solarized Dark", "error", "#dc322f", "#e1564f", "3:1 on surface-panel"),
    ("Solarized Dark", "tertiary", "#657b83", "#6f8690", "3:1 on surface-panel"),
    ("Monokai", "tertiary", "#75715e", "#82806b", "3:1 on surface-panel"),
    ("Solarized Dark", "selection", "#0d4a5c", "#0b4050", "primary 3:1 on selection"),
    ("Palenight", "selection", "#444267", "#3d3c5c", "text 4.5:1 on selection"),
    ("GitHub Dark", "selection", "#26425f", "#233b54", "primary 3:1 on selection"),
]



def theme_table() -> list[dict]:
    source = (ROOT / "clients" / "tui" / "src" / "theme.rs").read_text(encoding="utf-8")
    start = source.index("const THEME_TABLE")
    end = source.index("#[cfg(test)]", start)
    table = source[start:end]
    import re

    parts = re.split(r'\n    \(\n        "([^"]+)",\n        \[', table)[1:]
    roles = [
        "ground", "panel", "raised", "sidebar", "text", "secondary", "tertiary",
        "primary", "success", "warning", "error", "focus", "selection",
    ]
    themes = []
    for index in range(0, len(parts), 2):
        name = parts[index]
        colors = re.findall(r"#[0-9a-f]{6}", parts[index + 1])[:13]
        themes.append({"name": name, "colors": dict(zip(roles, colors))})
    return themes


def luminance(hex_color: str) -> float:
    value = hex_color.lstrip("#")
    channels = [int(value[i : i + 2], 16) / 255.0 for i in (0, 2, 4)]

    def linear(channel: float) -> float:
        if channel <= 0.04045:
            return channel / 12.92
        return ((channel + 0.055) / 1.055) ** 2.4

    red, green, blue = (linear(channel) for channel in channels)
    return 0.2126 * red + 0.7152 * green + 0.0722 * blue


def ratio(foreground: str, background: str) -> float:
    left = luminance(foreground)
    right = luminance(background)
    return (max(left, right) + 0.05) / (min(left, right) + 0.05)


def theme_measurements() -> dict:
    pairs = [
        ("text_ground", "text", "ground", 4.5),
        ("text_panel", "text", "panel", 4.5),
        ("secondary_ground", "secondary", "ground", 4.5),
        ("secondary_panel", "secondary", "panel", 4.5),
        ("tertiary_ground", "tertiary", "ground", 3.0),
        ("tertiary_panel", "tertiary", "panel", 3.0),
        ("focus_ground", "focus", "ground", 3.0),
        ("focus_panel", "focus", "panel", 3.0),
        ("primary_ground", "primary", "ground", 3.0),
        ("primary_panel", "primary", "panel", 3.0),
        ("success_ground", "success", "ground", 3.0),
        ("success_panel", "success", "panel", 3.0),
        ("warning_ground", "warning", "ground", 3.0),
        ("warning_panel", "warning", "panel", 3.0),
        ("error_ground", "error", "ground", 3.0),
        ("error_panel", "error", "panel", 3.0),
        ("text_raised", "text", "raised", 4.5),
        ("text_sidebar", "text", "sidebar", 4.5),
        ("text_selection", "text", "selection", 4.5),
        ("secondary_sidebar", "secondary", "sidebar", 4.5),
        ("primary_selection", "primary", "selection", 3.0),
        ("warning_raised", "warning", "raised", 3.0),
    ]
    rows = []
    for theme in theme_table():
        colors = theme["colors"]
        measured = {}
        passed = True
        for label, fg, bg, bar in pairs:
            value = round(ratio(colors[fg], colors[bg]), 2)
            measured[label] = {"ratio": value, "bar": bar, "passed": value >= bar}
            passed = passed and value >= bar
        rows.append(
            {
                "theme": theme["name"],
                "appearance": "dark" if luminance(colors["ground"]) < 0.5 else "light",
                "colors": colors,
                "ratios": measured,
                "passed": passed,
            }
        )
    return {
        "bar": "text/secondary 4.5:1 on ground and panel; tertiary/focus/primary/state 3:1 against ground and panel; selected/text surfaces 4.5:1 and focus-on-selection 3:1",
        "all_passed": all(row["passed"] for row in rows),
        "corrections_from_spec_tables": [
            {
                "theme": theme,
                "role": role,
                "table_value": before,
                "shipped_value": after,
                "reason": reason,
            }
            for theme, role, before, after, reason in THEME_CORRECTIONS
        ],
        "themes": rows,
    }


def write_theme_evidence(evidence: Path) -> dict:
    measured = theme_measurements()
    (evidence / "theme-contrast.json").write_text(
        json.dumps(measured, indent=2) + "\n", encoding="utf-8"
    )
    lines = [
        "# T5 per-theme contrast measurements",
        "",
        f"Bar: {measured['bar']}",
        "",
        "| Theme | Appearance | Primary | Secondary | Tertiary | Error(panel) | Pass |",
        "|---|---|---|---|---|---|---|",
    ]
    for row in measured["themes"]:
        ratios = row["ratios"]
        lines.append(
            "| {theme} | {app} | {p:.2f} | {s:.2f} | {t:.2f} | {e:.2f} | {ok} |".format(
                theme=row["theme"],
                app=row["appearance"],
                p=ratios["text_ground"]["ratio"],
                s=ratios["secondary_ground"]["ratio"],
                t=ratios["tertiary_ground"]["ratio"],
                e=ratios["error_panel"]["ratio"],
                ok="pass" if row["passed"] else "FAIL",
            )
        )
    lines += ["", "## Corrections from docs tables (shipped values)", ""]
    for item in measured["corrections_from_spec_tables"]:
        lines.append(
            f"- {item['theme']} {item['role']}: {item['table_value']} → {item['shipped_value']} ({item['reason']})"
        )
    (evidence / "theme-contrast.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    return measured
