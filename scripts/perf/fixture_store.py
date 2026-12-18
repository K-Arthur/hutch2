#!/usr/bin/env python3
"""Build deterministic synthetic transcript stores for the performance baseline.

Every run is 20 records: run start, policy decisions, tool proposals and
executions, receipts, budget ticks, unmapped stream deltas and a run end. Every
tenth run carries a decided approval; the last run carries one pending approval
and does not end. Equal arguments always produce a byte-identical events.jsonl.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path

from fixture_records import RECORDS_PER_RUN, build_records


def generate(records: int) -> list[dict]:
    """Return the deterministic synthetic record list for an exact size."""
    return build_records(records)


def write_store(records: int, out_dir: Path) -> Path:
    """Write a fixture store under out_dir and return the events.jsonl path."""
    path = out_dir / "transcript" / "events.jsonl"
    path.parent.mkdir(parents=True, exist_ok=True)
    lines = [
        json.dumps(record, separators=(",", ":"), ensure_ascii=True)
        for record in generate(records)
    ]
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return path


def digest(path: Path) -> str:
    """Return the SHA-256 hex digest of a fixture file."""
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main() -> int:
    """Command-line entry point for fixture generation and determinism check."""
    parser = argparse.ArgumentParser()
    parser.add_argument("--records", type=int, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--verify", action="store_true", help="rebuild twice and assert byte identity")
    args = parser.parse_args()
    path = write_store(args.records, args.out)
    first = digest(path)
    if args.verify:
        path = write_store(args.records, args.out)
        if digest(path) != first:
            raise SystemExit("fixture is not deterministic")
    report = {
        "path": str(path),
        "records": args.records,
        "bytes": path.stat().st_size,
        "sha256": first,
    }
    print(json.dumps(report))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
