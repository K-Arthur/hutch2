#!/usr/bin/env python3
"""Fast self-check for the fixture harness, run by scripts/check.sh."""

from __future__ import annotations

import collections
import hashlib
import json
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import fixture_store  # noqa: E402


def _pending(records: list[dict]) -> list[dict]:
    decided = {
        record.get("payload", {}).get("approval_id")
        for record in records
        if record.get("type") == "approval.decided"
    }
    return [
        record for record in records
        if record.get("type") == "approval.requested"
        and record.get("payload", {}).get("approval_id") not in decided
    ]


def _assert_mix(records: list[dict]) -> None:
    kinds = collections.Counter(record.get("type", record.get("record_kind")) for record in records)
    assert kinds["run.started"] == 50, kinds
    assert kinds["unmapped"] > 0 and kinds["budget.tick"] > 0, kinds


def _assert_pending(records: list[dict]) -> None:
    assert len(_pending(records)) == 1, "expected one pending approval"
    assert records[-1]["run_id"] == "run-00049" and records[-1]["run_seq"] == 20


def _assert_records(data: bytes) -> None:
    lines = data.decode("utf-8").splitlines()
    assert len(lines) == 1000, f"expected 1000 records, got {len(lines)}"
    records = [json.loads(line) for line in lines]
    _assert_mix(records)
    _assert_pending(records)


def main() -> int:
    """Verify determinism, size, record mix and pending approval in a fixture."""
    with tempfile.TemporaryDirectory(prefix="hutch-perf-check-") as directory:
        base = Path(directory)
        first = fixture_store.write_store(1000, base / "a")
        second = fixture_store.write_store(1000, base / "b")
        data_a = first.read_bytes()
        data_b = second.read_bytes()
        assert data_a == data_b, "fixture generation is not byte-deterministic"
        _assert_records(data_a)
        assert hashlib.sha256(data_a).hexdigest() == hashlib.sha256(data_b).hexdigest()
    print("OK performance fixture harness")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
