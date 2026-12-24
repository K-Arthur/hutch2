#!/usr/bin/env python3
"""Fail when contract or config schema versions drift across the repository.

Uses only the standard library so `scripts/check.sh` can run it with no extra
dependencies. The C1-C5 machine contracts are the source of truth; this gate
cross-checks the contracts docs table, generated desktop tokens, Rust version
constants, current conformance evidence, and production writers/readers.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

from version_source_checks import collect_source_checks

ROOT = Path(__file__).resolve().parent.parent
FAILURES: list[str] = []
SEMVER = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+$")


def fail(message: str) -> None:
    """Record and print one drift failure."""
    FAILURES.append(message)
    print(f"FAIL {message}")


def read(relative: str) -> str:
    """Read a UTF-8 file relative to the repo root."""
    return (ROOT / relative).read_text(encoding="utf-8")


def load_json(relative: str) -> object:
    """Load one JSON file relative to the repo root."""
    return json.loads(read(relative))


def check_semver(label: str, version: object) -> None:
    """Validate one version string has major.minor.patch form."""
    if not isinstance(version, str) or not SEMVER.fullmatch(version):
        fail(f"{label}: expected major.minor.patch, got {version!r}")


def contract_versions() -> dict[str, str]:
    """Read current versions from the C1-C5 machine contracts and tokens."""
    c1_text = read("contracts/c1-client-api.yaml")
    info_line = next(
        (line for line in c1_text.splitlines() if line.startswith("info:")), None
    )
    if info_line is None:
        fail("contracts/c1-client-api.yaml: missing info line")
        c1 = ""
    else:
        try:
            c1 = json.loads(info_line.split(":", 1)[1].strip()).get("version", "")
        except json.JSONDecodeError as error:
            fail(f"contracts/c1-client-api.yaml: cannot parse info: {error}")
            c1 = ""
    c2 = load_json("contracts/c2-policy-decision.json").get("x-contract-version", "")
    c3 = load_json("contracts/c3-transcript-events.json").get("x-contract-version", "")
    c4 = load_json("contracts/c4-provider-capability.json").get("x-contract-version", "")
    c5 = load_json("contracts/c5-design-tokens.json").get("contract_version", "")
    return {"c1": c1, "c2": c2, "c3": c3, "c4": c4, "c5": c5}


def check_contract_annotation() -> None:
    """Require title version notes to agree with current machine versions."""
    titles = {
        "c2": ("contracts/c2-policy-decision.json", "Hutch policy decision contract"),
        "c3": ("contracts/c3-transcript-events.json", "Hutch transcript event contract"),
        "c4": (
            "contracts/c4-provider-capability.json",
            "Hutch provider capability contract",
        ),
    }
    versions = contract_versions()
    for key, (relative, prefix) in titles.items():
        title = load_json(relative).get("title", "")
        version = versions[key]
        expected = f"{prefix} v{version.rsplit('.', 1)[0]}"
        if title != expected:
            fail(f"{relative}: title {title!r} != {expected!r}")


def schema_version_enums(node: object) -> list[list[str]]:
    """Collect every schema_version enum list nested in the C3 schema."""
    found: list[list[str]] = []
    if isinstance(node, dict):
        item = node.get("schema_version")
        if isinstance(item, dict) and isinstance(item.get("enum"), list):
            found.append([str(value) for value in item["enum"]])
        for value in node.values():
            found.extend(schema_version_enums(value))
    elif isinstance(node, list):
        for value in node:
            found.extend(schema_version_enums(value))
    return found


def check_supported_versions(
    contract_versions_map: dict[str, str],
    constants: dict[str, str],
    arrays: dict[str, list[str]],
) -> None:
    """Match schema version enums with Rust current and legacy constants."""
    c3 = load_json("contracts/c3-transcript-events.json")
    c3_expected = [
        *arrays.get("C3_LEGACY_SCHEMA_VERSIONS", []),
        constants.get("C3_SCHEMA_VERSION", ""),
    ]
    c3_enums = schema_version_enums(c3)
    if not c3_enums:
        fail("contracts/c3-transcript-events.json: no schema_version enum found")
    for enum in c3_enums:
        if enum != c3_expected:
            fail(f"C3 schema enum {enum} != Rust constants {c3_expected}")
    if c3_expected[-1] != contract_versions_map["c3"]:
        fail(
            f"C3 current version {c3_expected[-1]} != contract {contract_versions_map['c3']}"
        )
    c4 = load_json("contracts/c4-provider-capability.json")
    c4_enum = c4["properties"]["contract_version"]["enum"]
    c4_expected = [
        *arrays.get("C4_LEGACY_CONTRACT_VERSIONS", []),
        constants.get("C4_CONTRACT_VERSION", ""),
    ]
    if c4_enum != c4_expected:
        fail(f"C4 schema enum {c4_enum} != Rust constants {c4_expected}")
    if c4_expected[-1] != contract_versions_map["c4"]:
        fail(
            f"C4 current version {c4_expected[-1]} != contract {contract_versions_map['c4']}"
        )


def check_readme_table(versions: dict[str, str]) -> None:
    """Check the contract overview table versions match machine files."""
    rows: dict[str, str] = {}
    for line in read("contracts/README.md").splitlines():
        if not line.startswith("| C"):
            continue
        cells = [cell.strip() for cell in line.strip().strip("|").split("|")]
        match = re.match(r"C([1-5])\b", cells[0])
        if not match:
            continue
        found = re.findall(r"[0-9]+\.[0-9]+\.[0-9]+", cells[-1])
        if len(found) != 1:
            fail(f"contracts/README.md: cannot read version for C{match.group(1)}")
        else:
            rows[f"c{match.group(1)}"] = found[0]
    for key, version in versions.items():
        if rows.get(key) != version:
            fail(f"contracts/README.md: {key} table {rows.get(key)!r} != {version!r}")


def check_prose_versions(versions: dict[str, str]) -> None:
    """Check declared current versions in each contract prose file."""
    statements = (
        ("c1", "contracts/c1-client-api.md", r"contract document is version `([0-9.]+)`"),
        ("c2", "contracts/c2-policy-decision.md", r"C2 is versioned `([0-9.]+)`"),
        ("c3", "contracts/c3-transcript-events.md", r"C3 is versioned `([0-9.]+)`"),
        ("c4", "contracts/c4-provider-capability.md", r"C4 is versioned `([0-9.]+)`"),
        ("c5", "contracts/c5-design-tokens.md", r"C5 is versioned `([0-9.]+)`"),
    )
    for key, relative, pattern in statements:
        match = re.search(pattern, read(relative))
        if match is None:
            fail(f"{relative}: missing current version statement")
        elif match.group(1) != versions[key]:
            fail(f"{relative}: prose version {match.group(1)} != {versions[key]}")


def check_tokens(versions: dict[str, str]) -> None:
    """Check generated desktop tokens carry the C5 contract version."""
    tokens = load_json("clients/desktop/web/src/tokens/tokens.json")
    if tokens.get("contract_version") != versions["c5"]:
        fail(
            "clients/desktop/web/src/tokens/tokens.json: contract_version "
            f"{tokens.get('contract_version')!r} != C5 {versions['c5']!r}"
        )


def check_conformance(versions: dict[str, str]) -> None:
    """Require current C3/C4 versions to appear in conformance evidence."""
    conformance = ROOT / "contracts" / "conformance"
    texts = [
        path.read_text(encoding="utf-8")
        for path in sorted(conformance.iterdir())
        if path.suffix in {".json", ".jsonl"}
    ]
    joined = "\n".join(texts)
    patterns = (
        ("c3", "C3 schema_version", "schema_version"),
        ("c4", "C4 contract_version", "contract_version"),
    )
    for key, label, field in patterns:
        pattern = rf'"{field}"\s*:\s*"{re.escape(versions[key])}"'
        if not re.search(pattern, joined):
            fail(f"contracts/conformance: no record carries {label} {versions[key]}")


def main() -> int:
    """Run all version drift checks and report a single status line."""
    versions = contract_versions()
    for key, version in versions.items():
        check_semver(f"contract {key.upper()}", version)
    constants, arrays, source_failures = collect_source_checks(ROOT)
    for message in source_failures:
        fail(message)
    check_contract_annotation()
    check_supported_versions(versions, constants, arrays)
    check_readme_table(versions)
    check_prose_versions(versions)
    check_tokens(versions)
    check_conformance(versions)
    if FAILURES:
        return 1
    print("OK contract and config versions are aligned")
    return 0


if __name__ == "__main__":
    sys.exit(main())
