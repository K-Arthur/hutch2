#!/usr/bin/env python3
"""Contract v1.4 slice evidence.

Meta-validates C2, C3 and C4 against the JSON Schema 2020-12 metaschema,
meta-validates every C1 component schema and the OpenAPI document, validates the
committed v1.1, v1.2, v1.3 and v1.4 conformance records against C3 (and their C2
decisions), validates the v1.2, v1.3 and v1.4 C1 component records, validates
the v1.4 C4 provider capability records, and compares C5 with the generated
desktop tokens.

This is not wired into scripts/check.sh: it needs jsonschema, PyYAML and
openapi-spec-validator, which the repo gate does not declare. Run it in a
temporary venv; the amendment PR records the receipt.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

import yaml
from jsonschema import Draft202012Validator
from openapi_spec_validator import validate as validate_openapi

ROOT = Path(__file__).resolve().parent.parent
CONTRACTS = ROOT / "contracts"
TOKENS = ROOT / "clients/desktop/web/src/tokens/tokens.json"
FAILURES: list[str] = []
HEX = re.compile(r"#([0-9a-fA-F]{6})")
RGBA = re.compile(r"rgba?\(([^)]+)\)")

def fail(message: str) -> None:
    """Record one contract check failure."""
    FAILURES.append(message)
    print(f"FAIL {message}")

def load_json(path: Path) -> dict:
    """Load one JSON document from disk."""
    with path.open(encoding="utf-8") as handle:
        return json.load(handle)

def meta_validate(path: Path) -> None:
    """Meta-validate one JSON Schema file."""
    schema = load_json(path)
    try:
        Draft202012Validator.check_schema(schema)
    except Exception as error:  # noqa: BLE001 - report the validator message
        fail(f"{path.name}: {error}")
        return
    print(f"OK meta-schema {path.name}")

def check_openapi(path: Path) -> None:
    """Validate the OpenAPI document and C1 component schemas."""
    document = yaml.safe_load(path.read_text(encoding="utf-8"))
    try:
        validate_openapi(document)
    except Exception as error:  # noqa: BLE001 - report the validator message
        fail(f"{path.name}: {error}")
        return
    for name, schema in document.get("components", {}).get("schemas", {}).items():
        try:
            Draft202012Validator.check_schema(schema)
        except Exception as error:  # noqa: BLE001
            fail(f"{path.name}#{name}: {error}")
    print(f"OK OpenAPI {path.name}")
    return document

def check_records() -> None:
    """Validate every committed C3 conformance record and nested C2 decision."""
    c3 = load_json(CONTRACTS / "c3-transcript-events.json")
    c2 = load_json(CONTRACTS / "c2-policy-decision.json")
    decision_schema = {"$schema": c2["$schema"], "$defs": c2["$defs"], "$ref": "#/$defs/PolicyDecision"}
    decision_validator = Draft202012Validator(decision_schema)
    validator = Draft202012Validator(c3)
    for name in (
        "v1.1-records.jsonl",
        "v1.2-records.jsonl",
        "v1.3-records.jsonl",
        "v1.4-records.jsonl",
        "v1.5-records.jsonl",
        "v1.6-records.jsonl",
        "v1.7-records.jsonl",
        "v1.8-records.jsonl",
        "v1.9-records.jsonl",
    ):
        records = CONTRACTS / "conformance" / name
        count = 0
        for number, line in enumerate(records.read_text(encoding="utf-8").splitlines(), start=1):
            if not line.strip():
                continue
            count += 1
            record = json.loads(line)
            errors = sorted(validator.iter_errors(record), key=str)
            if errors:
                fail(f"{records.name}:{number}: {errors[0].message}")
            if record.get("type") == "policy.decision":
                errors = sorted(decision_validator.iter_errors(record["payload"]["decision"]), key=str)
                if errors:
                    fail(f"{records.name}:{number} policy.decision: {errors[0].message}")
        print(f"OK conformance {name}: {count} C3 records")

def c1_validator(document: dict, schema_name: str) -> Draft202012Validator:
    """Build a validator for one C1 component schema."""
    schema = {
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "components": document["components"],
        "$ref": f"#/components/schemas/{schema_name}",
    }
    return Draft202012Validator(schema)

def check_c1_approvals(document: dict) -> None:
    """Validate the v1.2 C1 Approval conformance records."""
    validator = c1_validator(document, "Approval")
    items = load_json(CONTRACTS / "conformance/v1.2-approval.json")
    for number, item in enumerate(items, start=1):
        errors = sorted(validator.iter_errors(item), key=str)
        if errors:
            fail(f"v1.2-approval.json:{number}: {errors[0].message}")
    print(f"OK conformance v1.2-approval.json: {len(items)} C1 Approval records")

def check_c1_shapes(document: dict) -> None:
    """Validate the committed C1 component conformance records."""
    for name in ("v1.3-c1.json", "v1.4-c1.json", "v1.8-c1.json", "v1.9-c1.json", "v1.10-c1.json", "v1.11-c1.json", "v1.23-c1.json"):
        entries = load_json(CONTRACTS / "conformance" / name)
        for number, entry in enumerate(entries, start=1):
            validator = c1_validator(document, entry["schema"])
            errors = sorted(validator.iter_errors(entry["value"]), key=str)
            if errors:
                fail(f"{name}:{number} {entry['schema']}: {errors[0].message}")
        print(f"OK conformance {name}: {len(entries)} C1 records")

def check_c4_records() -> None:
    """Validate the v1.4 C4 provider capability conformance records."""
    schema = load_json(CONTRACTS / "c4-provider-capability.json")
    validator = Draft202012Validator(schema)
    for name in ("v1.3-c4.json", "v1.4-c4.json", "v1.14-c4.json"):
        entries = load_json(CONTRACTS / "conformance" / name)
        for number, entry in enumerate(entries, start=1):
            errors = sorted(validator.iter_errors(entry), key=str)
            if errors:
                fail(f"{name}:{number}: {errors[0].message}")
        print(f"OK conformance {name}: {len(entries)} C4 records")

def color_tuple(value: str) -> tuple[int, int, int, float]:
    """Parse a hex or rgba colour into an rgba tuple."""
    value = value.strip()
    match = HEX.fullmatch(value)
    if match:
        digits = match.group(1)
        return int(digits[0:2], 16), int(digits[2:4], 16), int(digits[4:6], 16), 1.0
    match = RGBA.fullmatch(value)
    if not match:
        raise ValueError(f"unsupported colour {value!r}")
    parts = [part.strip() for part in match.group(1).split(",")]
    if len(parts) == 3:
        parts.append("1")
    return int(float(parts[0])), int(float(parts[1])), int(float(parts[2])), float(parts[3])

def same_value(label: str, expected, actual) -> None:
    """Compare one contract value with its generated value."""
    if expected != actual:
        fail(f"C5 {label}: contract {expected!r} != generated {actual!r}")

def same_color(label: str, expected: str, actual: str) -> None:
    """Compare two colour strings by their rgba values."""
    if color_tuple(expected) != color_tuple(actual):
        fail(f"C5 {label}: contract {expected!r} != generated {actual!r}")

def check_c5_colors(contract: dict, tokens: dict) -> None:
    """Check C5 colour values against the generated tokens."""
    for mode in contract["modes"]:
        for role, value in contract["color"][mode].items():
            generated = tokens.get("color", {}).get(mode, {}).get(role)
            if generated is None:
                fail(f"C5 color.{mode}.{role}: missing from generated tokens")
            else:
                same_color(f"color.{mode}.{role}", value, generated)

def check_c5_typography(contract: dict, tokens: dict) -> None:
    """Check C5 typography values against the generated tokens."""
    for face, value in contract["typography"]["fonts"].items():
        same_value(f"typography.fonts.{face}", value, tokens.get("typography", {}).get("fonts", {}).get(face))
    for role, style in contract["typography"]["styles"].items():
        generated = tokens.get("typography", {}).get("styles", {}).get(role)
        if generated is None:
            fail(f"C5 typography.{role}: missing from generated tokens")
            continue
        for field in ("fontFamily", "fontSize", "fontWeight", "lineHeight", "letterSpacing"):
            same_value(f"typography.{role}.{field}", style[field], generated.get(field))

def check_c5_scales(contract: dict, tokens: dict) -> None:
    """Check C5 spacing and radius values against generated tokens."""
    for role, value in contract["spacing"].items():
        same_value(f"spacing.{role}", value, tokens.get("spacing", {}).get("roles", {}).get(role))
    for role, value in contract["radius"].items():
        same_value(f"radius.{role}", value, tokens.get("radius", {}).get("roles", {}).get(role))

def check_c5_motion(contract: dict, tokens: dict) -> None:
    """Check C5 motion values against the generated tokens."""
    generated = tokens.get("motion", {})
    for key in ("durations", "easings", "states", "reduced_motion"):
        same_value(f"motion.{key}", contract["motion"][key], generated.get(key))

def check_c5_avatar(contract: dict, tokens: dict) -> None:
    """Check the C5 colony avatars and rings against generated tokens."""
    generated_avatar = tokens.get("avatar", {})
    for resident in contract["avatar"]["residents"]:
        generated = next(
            (item for item in generated_avatar.get("residents", []) if item.get("key") == resident["key"]),
            None,
        )
        if generated is None:
            fail(f"C5 avatar.{resident['key']}: missing from generated tokens")
            continue
        same_value(f"avatar.{resident['key']}.name", resident["name"], generated.get("name"))
        same_color(f"avatar.{resident['key']}.identity_color", resident["identity_color"], generated["identity_color"])
    for state, values in contract["avatar"]["states"].items():
        generated = generated_avatar.get("states", {}).get(state)
        if generated is None:
            fail(f"C5 avatar.states.{state}: missing from generated tokens")
            continue
        for field, value in values.items():
            same_value(f"avatar.states.{state}.{field}", value, generated.get(field))
    for field, value in contract["avatar"]["ring"].items():
        same_value(f"avatar.ring.{field}", value, generated_avatar.get("ring", {}).get(field))

def check_c5() -> None:
    """Run every C5 token comparison."""
    contract = load_json(CONTRACTS / "c5-design-tokens.json")
    tokens = load_json(TOKENS)
    same_value("modes", contract["modes"], tokens.get("modes"))
    check_c5_colors(contract, tokens)
    check_c5_typography(contract, tokens)
    check_c5_scales(contract, tokens)
    check_c5_motion(contract, tokens)
    check_c5_avatar(contract, tokens)
    print("OK C5 matches the generated desktop tokens")

def main() -> int:
    """Run all contract checks and return the process exit code."""
    for name in ("c2-policy-decision.json", "c3-transcript-events.json", "c4-provider-capability.json"):
        meta_validate(CONTRACTS / name)
    openapi = check_openapi(CONTRACTS / "c1-client-api.yaml")
    check_records()
    if openapi is not None:
        check_c1_approvals(openapi)
        check_c1_shapes(openapi)
    check_c4_records()
    check_c5()
    if FAILURES:
        print(f"FAIL {len(FAILURES)} contract check(s)")
        return 1
    print("ALL CONTRACT CHECKS PASSED")
    return 0

if __name__ == "__main__":
    sys.exit(main())
