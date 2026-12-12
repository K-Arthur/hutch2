"""Model builders for the generated design tokens.

Reads the finished Figma export and the explicit C5 mapping. Pure functions:
no writes here. The writers live in token_writers.py.
"""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any

from token_paths import AVATARS

C5_ROLES = {
    "color": [
        "primary", "primary-ink", "primary-deep", "surface-ground",
        "surface-panel", "surface-raised", "surface-sidebar", "surface-sunken",
        "bubble-user", "selection", "line", "line-strong", "edge",
        "border-emphasis", "hairline-top", "track", "text-primary",
        "text-secondary", "text-tertiary", "focus", "focus-ink", "success",
        "warning", "error",
    ],
    "typography": [
        "display", "page-title", "section-title", "body", "reading", "label",
        "caption", "brand", "mono",
    ],
    "spacing": ["xs", "sm", "snug", "md", "lg", "xl", "xxl", "section"],
    "radius": ["micro", "control", "panel", "chat", "chip", "circle"],
}

C5_SNAPSHOT_BRAND = {
    "fontFamily": "Geist",
    "fontSize": "1.25rem",
    "fontWeight": 700,
    "lineHeight": 1,
    "letterSpacing": "-0.02em",
    "source": "c5-snapshot",
}

STATE_TOKENS = {
    "idle": None,
    "working": "success",
    "waiting": "warning",
    "blocked": "error",
    "asleep": "text-tertiary",
}

HEX_RE = re.compile(r"#([0-9a-fA-F]{3,8})")
RGBA_RE = re.compile(r"rgba?\(([^)]+)\)")
FILL_RE = re.compile(r'fill="#([0-9A-Fa-f]{6})"')


def load_json(path: Path) -> Any:
    with path.open(encoding="utf-8") as handle:
        return json.load(handle)


def fail(message: str) -> None:
    raise SystemExit(f"generate_tokens: {message}")


def kebab(value: str) -> str:
    value = value.replace("/", "-").replace(" ", "-").replace("_", "-")
    value = re.sub(r"[^A-Za-z0-9-]", "-", value)
    return re.sub(r"-+", "-", value).strip("-").lower()


def normalise_color(value: str) -> str:
    value = value.strip()
    match = HEX_RE.fullmatch(value)
    if match:
        digits = match.group(1)
        if len(digits) == 3:
            digits = "".join(char * 2 for char in digits)
        if len(digits) == 6:
            return f"#{digits.lower()}"
    match = RGBA_RE.fullmatch(value)
    if match:
        parts = [part.strip() for part in match.group(1).split(",")]
        if len(parts) not in (3, 4):
            fail(f"bad rgba value {value!r}")
        red, green, blue = (str(int(round(float(part)))) for part in parts[:3])
        alpha = parts[3] if len(parts) == 4 else "1"
        return f"rgba({red},{green},{blue},{float(alpha):.2f})"
    fail(f"unsupported colour value {value!r}")


def parse_color(value: str) -> tuple[int, int, int, float]:
    value = normalise_color(value)
    if value.startswith("#"):
        digits = value[1:]
        return int(digits[0:2], 16), int(digits[2:4], 16), int(digits[4:6], 16), 1.0
    parts = [part.strip() for part in value[value.index("(") + 1:-1].split(",")]
    return int(parts[0]), int(parts[1]), int(parts[2]), float(parts[3])


def px(value: float) -> str:
    number = int(value) if float(value).is_integer() else round(float(value), 2)
    return f"{number}px"


def text_style(style: dict[str, Any]) -> dict[str, Any]:
    tracking = float(style.get("tracking", 0))
    letter_spacing = "normal" if tracking == 0 else f"{tracking / 100:g}em"
    result = {
        "fontFamily": style["family"],
        "fontSize": px(style["size"]),
        "fontWeight": int(style["weight"]),
        "lineHeight": round(float(style["lineHeight"]) / 100, 4),
        "letterSpacing": letter_spacing,
        "source": "figma",
    }
    if style.get("textCase") == "UPPER":
        result["textTransform"] = "uppercase"
    if "Italic" in style.get("style", ""):
        result["fontStyle"] = "italic"
    return result


def style_short(name: str) -> str:
    return name.removeprefix("type-")


def style_family_var(style: dict[str, Any]) -> str:
    family = style["fontFamily"]
    if family == "Geist Mono":
        return "var(--font-mono)"
    if family == "Barlow Semi Condensed":
        return "var(--font-site)"
    return "var(--font-sans)"


def style_vars(style: dict[str, Any], name: str) -> str:
    short = style_short(name)
    font_style = "italic " if style.get("fontStyle") == "italic" else ""
    family = style_family_var(style)
    case = style.get("textTransform", "none")
    return (
        f"  --font-{short}: {font_style}{style['fontWeight']} {style['fontSize']}/"
        f"{style['lineHeight']} {family};\n"
        f"  --track-{short}: {style['letterSpacing']};\n"
        f"  --case-{short}: {case};"
    )


def style_css(style: dict[str, Any], name: str) -> str:
    short = style_short(name)
    return (
        f".{name} {{ font: var(--font-{short}); letter-spacing: var(--track-{short}); "
        f"text-transform: var(--case-{short}); }}"
    )


def build_colors(export: dict[str, Any], mapping: dict[str, Any]) -> dict[str, Any]:
    colors = export["colors"]
    if len(colors) != 43:
        fail(f"expected 43 colour variables (31 app + 12 web), found {len(colors)}")
    app = {item["name"]: item for item in colors if item["collection"] == "color"}
    web = {item["name"]: item for item in colors if item["collection"] == "web"}
    if len(app) != 31:
        fail(f"expected 31 app colour variables, found {len(app)}")
    if len(web) != 12:
        fail(f"expected 12 web colour variables, found {len(web)}")
    roles = mapping["color"]["roles"]
    extras = mapping["color"]["extras"]
    result: dict[str, Any] = {"dark": {}, "light": {}, "extras": {"dark": {}, "light": {}},
                              "all": {"dark": {}, "light": {}}, "web": {},
                              "component": {}}
    for role in C5_ROLES["color"]:
        name = roles[role]
        if name not in app:
            fail(f"C5 colour role {role} maps to missing Figma variable {name}")
        for mode, key in (("Dark", "dark"), ("Light", "light")):
            result[key][role] = normalise_color(app[name]["values"][mode])
            result["all"][key][role] = result[key][role]
    for name in extras:
        if name not in app:
            fail(f"declared colour extra {name} is missing from the export")
        for mode, key in (("Dark", "dark"), ("Light", "light")):
            result["extras"][key][name] = normalise_color(app[name]["values"][mode])
            result["all"][key][name] = result["extras"][key][name]
    for name, item in sorted(web.items()):
        result["web"][name.split("/", 1)[1]] = normalise_color(item["values"]["Mode 1"])
    for item in export.get("componentColors", []):
        result["component"][item["name"]] = normalise_color(item["value"])
    result["component"]["warning-ink-light"] = result["light"]["primary-ink"]
    return result


def build_typography(export: dict[str, Any], mapping: dict[str, Any]) -> dict[str, Any]:
    styles = export["textStyles"]
    if len(styles) != 55:
        fail(f"expected 55 text styles, found {len(styles)}")
    by_name = {item["name"]: item for item in styles}
    if len(by_name) != 55:
        fail("duplicate text-style names in the export")
    roles = mapping["typography"]["roles"]
    result: dict[str, Any] = {
        "fonts": {"sans": "Geist", "mono": "Geist Mono", "site": "Barlow Semi Condensed"},
        "styles": {},
        "allStyles": {},
    }
    for role in C5_ROLES["typography"]:
        name = roles[role]
        if name is None:
            if role != "brand":
                fail(f"C5 typography role {role} has no Figma mapping")
            result["styles"][role] = dict(C5_SNAPSHOT_BRAND)
            continue
        if name not in by_name:
            fail(f"C5 typography role {role} maps to missing style {name}")
        result["styles"][role] = text_style(by_name[name])
        result["styles"][role]["figmaName"] = name
    for item in styles:
        entry = text_style(item)
        entry["figmaName"] = item["name"]
        result["allStyles"][kebab(item["name"])] = entry
    return result


def build_scales(export: dict[str, Any], mapping: dict[str, Any]) -> tuple[dict, dict]:
    radii = {item["name"]: item["value"] for item in export["radius"]}
    spaces = {item["name"]: item["value"] for item in export["spacing"]}
    if len(radii) != 13 or len(spaces) != 19:
        fail(f"expected 13 radii and 19 spacing values, found {len(radii)} and {len(spaces)}")
    radius_roles = mapping["radius"]["roles"]
    result_radius: dict[str, Any] = {"roles": {}, "all": {}}
    for role in C5_ROLES["radius"]:
        name = radius_roles[role]
        if name is None:
            if role != "circle":
                fail(f"C5 radius role {role} has no Figma mapping")
            result_radius["roles"][role] = "50%"
            continue
        if name not in radii:
            fail(f"C5 radius role {role} maps to missing variable {name}")
        result_radius["roles"][role] = px(radii[name])
    for name, value in radii.items():
        result_radius["all"][name.split("/", 1)[1]] = px(value)
    spacing_roles = mapping["spacing"]["roles"]
    result_spacing: dict[str, Any] = {"roles": {}, "all": {}}
    for role in C5_ROLES["spacing"]:
        name = spacing_roles[role]
        if name not in spaces:
            fail(f"C5 spacing role {role} maps to missing variable {name}")
        result_spacing["roles"][role] = px(spaces[name])
    for name, value in spaces.items():
        result_spacing["all"][name.split("/", 1)[1]] = px(value)
    return result_radius, result_spacing


def build_avatar(export: dict[str, Any], mapping: dict[str, Any],
                 contract: dict[str, Any]) -> dict[str, Any]:
    files = sorted(AVATARS.glob("*.svg"))
    if len(files) != 40:
        fail(f"expected 40 avatar SVGs, found {len(files)}")
    residents = mapping["avatar"]["residents"]
    c5_avatar = contract["avatar"]
    result = json.loads(json.dumps(c5_avatar))
    result["ink"] = None
    for resident in result["residents"]:
        key = resident["key"]
        source = AVATARS / f"{key}-idle.svg"
        if not source.exists():
            fail(f"missing avatar asset {source.name}")
        fills = FILL_RE.findall(source.read_text(encoding="utf-8"))
        if len(fills) < 2:
            fail(f"{source.name} does not expose identity and ink fills")
        resident["identity_color"] = normalise_color(f"#{fills[0]}")
        result["ink"] = normalise_color(f"#{fills[1]}")
        resident["figma_name"] = residents[key]
    result["assets"] = {
        f"{key}-{state}": f"assets/avatars/{key}-{state}.svg"
        for key in residents for state in mapping["avatar"]["states"]
    }
    for state, data in result["states"].items():
        data["ring"] = "none" if state == "idle" else data["ring"]
        data["ring_token"] = STATE_TOKENS[state]
    result["ring"] = {
        "width": "2px", "offset": "2px", "shape": "circle",
        "text_label_required": True, "driven_by": "transcript_run_state",
        "rules": contract["avatar"]["ring"]["rules"],
    }
    return result


def build_accessibility(spec: dict[str, Any]) -> dict[str, Any]:
    result = json.loads(json.dumps(spec))
    result["borderWidth"] = 1
    return result

