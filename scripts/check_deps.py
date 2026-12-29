#!/usr/bin/env python3
"""Fail when a third-party Cargo dependency is not named in docs/dependencies.md.

Workspace members are first-party crates. A path dependency on one of them is
not a new third-party dependency and is not part of the footprint budget.
"""

from __future__ import annotations

import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SKIP_DIRS = {".git", "target", "node_modules", "vendor", ".worktrees"}
DEPENDENCY_TABLES = (
    "dependencies",
    "dev-dependencies",
    "build-dependencies",
    "workspace.dependencies",
)


def cargo_files() -> list[Path]:
    files: list[Path] = []
    for path in ROOT.rglob("Cargo.toml"):
        if any(part in SKIP_DIRS for part in path.relative_to(ROOT).parts):
            continue
        files.append(path)
    return sorted(files)


def workspace_members() -> set[str]:
    with (ROOT / "Cargo.toml").open("rb") as handle:
        workspace = tomllib.load(handle)
    members = workspace.get("workspace", {}).get("members", [])
    names: set[str] = set()
    for member in members:
        manifest = ROOT / member / "Cargo.toml"
        if not manifest.is_file():
            continue
        with manifest.open("rb") as handle:
            document = tomllib.load(handle)
        name = document.get("package", {}).get("name")
        if isinstance(name, str):
            names.add(name)
    return names


def collect(document: dict, table: str) -> set[str]:
    node = document
    for part in table.split("."):
        node = node.get(part, {})
        if not isinstance(node, dict):
            return set()
    return {name for name in node if isinstance(name, str)}


def main() -> int:
    declared: set[str] = set()
    for path in cargo_files():
        with path.open("rb") as handle:
            document = tomllib.load(handle)
        for table in DEPENDENCY_TABLES:
            declared |= collect(document, table)
        # Platform-only dependencies ([target.'cfg(windows)'.dependencies]).
        for target in document.get("target", {}).values():
            if isinstance(target, dict):
                for table in DEPENDENCY_TABLES:
                    declared |= collect(target, table)
    declared -= workspace_members()

    manifest = (ROOT / "docs" / "dependencies.md").read_text(encoding="utf-8")
    missing = sorted(name for name in declared if f"`{name}`" not in manifest)
    if missing:
        for name in missing:
            print(f"FAIL undeclared dependency: {name}")
        print("Name each dependency in docs/dependencies.md with what it replaces.")
        return 1
    print(f"OK {len(declared)} third-party dependencies declared")
    return 0


if __name__ == "__main__":
    sys.exit(main())
