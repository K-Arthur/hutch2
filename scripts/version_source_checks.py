#!/usr/bin/env python3
"""Source-level version checks used by `scripts/check_versions.py`.

Keeps semver literals in the canonical version files and requires writers and
readers to reference the shared constants. Standard library only.
"""

from __future__ import annotations

import re
from pathlib import Path

SEMVER = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+$")
VERSION_LITERAL = re.compile(r'"[0-9]+\.[0-9]+\.[0-9]+"')
VERSION_HOME_FILES = {
    "daemon/src/versions.rs",
    "clients/tui/src/versions.rs",
    "daemon/src/supervisor/pin.rs",
    "clients/desktop/src-tauri/src/setup.rs",
    "policy/src/lib.rs",
}
SOURCE_ROOTS = (
    "daemon/src",
    "clients/desktop/src-tauri/src",
    "clients/tui/src",
    "clients/mobile/src-tauri/src",
    "policy/src",
    "accounts/src",
    "relay/src",
    "push-crypto/src",
)
OWNER_CONSTANTS = {
    "daemon/src/store/mod.rs": ("C3_SCHEMA_VERSION", "C3_LEGACY_SCHEMA_VERSIONS"),
    "daemon/src/store/record.rs": ("SCHEMA_VERSION",),
    "daemon/src/store/index.rs": ("SCHEMA_VERSION",),
    "daemon/src/private/run.rs": ("SCHEMA_VERSION",),
    "daemon/src/store/validate.rs": ("C3_SCHEMA_VERSION", "C3_LEGACY_SCHEMA_VERSIONS"),
    "daemon/src/provider/types.rs": ("C4_CONTRACT_VERSION",),
    "daemon/src/provider/migrate.rs": (
        "C4_CONTRACT_VERSION",
        "C4_LEGACY_CONTRACT_VERSIONS",
    ),
    "daemon/src/provider/store_config.rs": ("normalize_contract_version",),
    "daemon/src/provider/validate_v14.rs": ("is_supported",),
    "daemon/src/policy/config.rs": ("POLICY_CONFIG_LEGACY_VERSION",),
    "daemon/src/setup/workspace.rs": ("POLICY_CONFIG_VERSION",),
    "daemon/src/setup/router.rs": ("POLICY_CONFIG_VERSION",),
    "clients/desktop/src-tauri/src/setup.rs": ("POLICY_CONFIG_VERSION",),
    "clients/tui/src/work/creator_style.rs": ("STYLE_PROFILE_SCHEMA_VERSION",),
    "daemon/src/bots/config.rs": ("BOT_CONFIG_VERSION",),
    "daemon/src/watchers/config.rs": ("WATCHER_CONFIG_VERSION",),
    "daemon/src/routines/model.rs": ("ROUTINE_CONFIG_VERSION",),
    "daemon/src/computer/backend.rs": ("COMPUTER_BACKEND_VERSION",),
    "daemon/src/mcp/config.rs": ("MCP_CONFIG_VERSION",),
    "daemon/src/skills/parse.rs": ("SKILL_CONFIG_VERSION",),
}


def is_semver(version: object) -> bool:
    """Return true when the value is a major.minor.patch string."""
    return isinstance(version, str) and SEMVER.fullmatch(version) is not None


def rust_constants(
    root: Path, relative: str
) -> tuple[dict[str, str], dict[str, list[str]]]:
    """Extract Rust version string constants and string-slice constants."""
    text = (root / relative).read_text(encoding="utf-8")
    strings = {
        match.group(1): match.group(2)
        for match in re.finditer(r'(?:pub )?const (\w+): &str = "([^"]+)";', text)
    }
    arrays = {
        match.group(1): re.findall(r'"([^"]*)"', match.group(2))
        for match in re.finditer(
            r"pub const (\w+): &\[&str\] =\s*&\[(.*?)\];", text, re.S
        )
    }
    return strings, arrays


def check_string_constants(
    constants: dict[str, str],
    relative: str,
    names: tuple[str, ...],
    failures: list[str],
) -> None:
    """Require named string constants to exist and use semver form."""
    for name in names:
        if name not in constants:
            failures.append(f"{relative}: missing {name}")
        elif not is_semver(constants[name]):
            failures.append(
                f"{relative} {name}: expected major.minor.patch, "
                f"got {constants[name]!r}"
            )


def check_legacy_arrays(
    arrays: dict[str, list[str]], failures: list[str]
) -> None:
    """Require legacy version lists to be present and contain semver values."""
    for name in ("C3_LEGACY_SCHEMA_VERSIONS", "C4_LEGACY_CONTRACT_VERSIONS"):
        if name not in arrays:
            failures.append(f"daemon/src/versions.rs: missing {name}")
            continue
        for version in arrays[name]:
            if not is_semver(version):
                failures.append(
                    "daemon/src/versions.rs "
                    f"{name}: expected major.minor.patch, got {version!r}"
                )


def check_rust_constants(
    root: Path, failures: list[str]
) -> tuple[dict[str, str], dict[str, list[str]]]:
    """Check daemon, policy and desktop version constants are present."""
    daemon_strings, daemon_arrays = rust_constants(root, "daemon/src/versions.rs")
    check_string_constants(
        daemon_strings,
        "daemon/src/versions.rs",
        (
            "C3_SCHEMA_VERSION",
            "C4_CONTRACT_VERSION",
            "BOT_CONFIG_VERSION",
            "WATCHER_CONFIG_VERSION",
            "ROUTINE_CONFIG_VERSION",
            "COMPUTER_BACKEND_VERSION",
            "MCP_CONFIG_VERSION",
            "SKILL_CONFIG_VERSION",
        ),
        failures,
    )
    check_legacy_arrays(daemon_arrays, failures)
    policy_strings, _ = rust_constants(root, "policy/src/lib.rs")
    check_string_constants(
        policy_strings,
        "policy/src/lib.rs",
        ("POLICY_CONFIG_VERSION", "POLICY_CONFIG_LEGACY_VERSION"),
        failures,
    )
    desktop_strings, _ = rust_constants(
        root, "clients/desktop/src-tauri/src/setup.rs"
    )
    desktop = desktop_strings.get("POLICY_CONFIG_VERSION")
    expected = policy_strings.get("POLICY_CONFIG_VERSION")
    if desktop != expected:
        failures.append(
            "clients/desktop/src-tauri/src/setup.rs POLICY_CONFIG_VERSION "
            f"{desktop!r} != policy/src/lib.rs {expected!r}"
        )
    return daemon_strings, daemon_arrays


def skip_test_module(lines: list[str], index: int) -> int | None:
    """Return the line after an inline #[cfg(test)] module, or None."""
    cursor = index + 1
    while cursor < len(lines) and not lines[cursor].strip():
        cursor += 1
    if cursor >= len(lines) or not re.match(r"\s*mod\s+\w+\s*\{", lines[cursor]):
        return None
    depth = 0
    started = False
    while cursor < len(lines):
        depth += lines[cursor].count("{") - lines[cursor].count("}")
        started = started or "{" in lines[cursor]
        cursor += 1
        if started and depth <= 0:
            break
    return cursor


def production_lines(text: str) -> list[tuple[int, str]]:
    """Return source lines outside inline #[cfg(test)] modules."""
    lines = text.splitlines()
    kept: list[tuple[int, str]] = []
    index = 0
    while index < len(lines):
        if lines[index].strip() == "#[cfg(test)]":
            next_index = skip_test_module(lines, index)
            if next_index is not None:
                index = next_index
                continue
        kept.append((index + 1, lines[index]))
        index += 1
    return kept


def skipped_source(path: Path, relative: str) -> bool:
    """Return true for test files and canonical version home files."""
    return (
        any(part == "tests" for part in path.parts)
        or path.name.startswith("tests")
        or path.name.endswith("_tests.rs")
        or relative in VERSION_HOME_FILES
    )


def check_no_hardcoded_versions(root: Path, failures: list[str]) -> None:
    """Keep semver literals in canonical files only across production code."""
    for source_root in SOURCE_ROOTS:
        directory = root / source_root
        if not directory.exists():
            continue
        for path in sorted(directory.rglob("*.rs")):
            relative = path.relative_to(root).as_posix()
            if skipped_source(path, relative):
                continue
            for number, line in production_lines(path.read_text(encoding="utf-8")):
                if VERSION_LITERAL.search(line):
                    failures.append(
                        f"{relative}:{number}: hardcoded version literal; "
                        "use versions.rs"
                    )


def check_owner_constants(root: Path, failures: list[str]) -> None:
    """Require writers/readers to reference the canonical constant names."""
    for relative, names in OWNER_CONSTANTS.items():
        lines = production_lines((root / relative).read_text(encoding="utf-8"))
        source = "\n".join(line for _, line in lines)
        for name in names:
            if name not in source:
                failures.append(f"{relative}: missing reference to {name}")


def collect_source_checks(
    root: Path,
) -> tuple[dict[str, str], dict[str, list[str]], list[str]]:
    """Run all source-level version checks and return constants plus errors."""
    failures: list[str] = []
    constants, arrays = check_rust_constants(root, failures)
    check_no_hardcoded_versions(root, failures)
    check_owner_constants(root, failures)
    return constants, arrays, failures
