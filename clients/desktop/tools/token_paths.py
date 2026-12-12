"""Filesystem paths shared by the token generator and its writers."""

from pathlib import Path

DESKTOP = Path(__file__).resolve().parents[1]
REPO = DESKTOP.parents[1]
DESIGN = DESKTOP / "design"
TOKENS = DESKTOP / "web" / "src" / "tokens"
EVIDENCE = DESIGN / "evidence"
AVATARS = DESKTOP / "web" / "src" / "assets" / "avatars"
ICONS = DESKTOP / "web" / "src" / "assets" / "icons"
