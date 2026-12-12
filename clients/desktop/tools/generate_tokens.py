#!/usr/bin/env python3
"""Generate the Hutch design tokens from the finished Figma export.

Input:  clients/desktop/design/figma-export.json
        clients/desktop/design/token-mapping.json
        clients/desktop/design/accessibility-spec.json
        contracts/c5-design-tokens.json (read-only, for the diff)

Output: clients/desktop/web/src/tokens/*.generated.css
        clients/desktop/web/src/tokens/assets.generated.css
        clients/desktop/web/src/tokens/tokens.json
        clients/desktop/design/evidence/token-diff.md

The output is generated. Never edit it by hand; change the Figma file, re-export,
and run this script. No third-party packages.
"""

from __future__ import annotations

import json

from token_model import (
    build_accessibility,
    build_avatar,
    build_colors,
    build_scales,
    build_typography,
    load_json,
)
from token_paths import DESIGN, EVIDENCE, ICONS, REPO, TOKENS
from token_writers import (
    write_accessibility,
    write_assets,
    write_assets_js,
    write_colors,
    write_diff,
    write_scales,
    write_type,
)

def main() -> int:
    export = load_json(DESIGN / "figma-export.json")
    mapping = load_json(DESIGN / "token-mapping.json")
    spec = load_json(DESIGN / "accessibility-spec.json")
    contract = load_json(REPO / "contracts" / "c5-design-tokens.json")
    colors = build_colors(export, mapping)
    typography = build_typography(export, mapping)
    radius, spacing = build_scales(export, mapping)
    avatar = build_avatar(export, mapping, contract)
    accessibility = build_accessibility(spec)
    tokens = {
        "contract_version": contract["contract_version"],
        "generated_from": "figma",
        "source": export["meta"],
        "snapshot_note": (
            "Values regenerated from the finished Figma file. C5 roles keep their "
            "names and structure; the file's extra variables are carried separately. "
            "Motion and the brand/circle roles are C5 snapshots because the file has "
            "no such collection or text style."
        ),
        "modes": contract["modes"],
        "color": colors,
        "typography": typography,
        "spacing": spacing,
        "radius": radius,
        "motion": contract["motion"],
        "avatar": avatar,
        "icons": {
            file.stem: f"assets/icons/{file.name}" for file in sorted(ICONS.glob("*.svg"))
        },
        "accessibility": accessibility,
        "componentSets": export.get("componentSets", []),
    }
    tokens["motion"]["source"] = "c5-snapshot"
    TOKENS.mkdir(parents=True, exist_ok=True)
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    write_colors(colors)
    write_type(typography)
    write_scales(radius, spacing, contract["motion"])
    write_accessibility(accessibility)
    write_assets(avatar)
    write_assets_js(avatar)
    (TOKENS / "tokens.json").write_text(json.dumps(tokens, indent=2) + "\n", encoding="utf-8")
    write_diff(contract, tokens)
    print(f"wrote tokens for {len(colors['all']['dark'])} colour variables, "
          f"{len(typography['allStyles'])} text styles, {len(radius['all'])} radii, "
          f"{len(spacing['all'])} spacing values and {len(avatar['assets'])} avatars")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
