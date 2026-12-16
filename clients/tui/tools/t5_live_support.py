#!/usr/bin/env python3
"""Independent readers for the T5 live proof."""
from __future__ import annotations

import json
from datetime import datetime, timedelta, timezone
from pathlib import Path
from zoneinfo import ZoneInfo

from t5_theme_evidence import write_theme_evidence, theme_measurements

def read_records(events_path: Path) -> list[dict]:
    return [
        json.loads(line)
        for line in Path(events_path).read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]


def independent_routines(events_path: Path) -> dict:
    data = read_records(events_path)
    scheduler = [record for record in data if record.get("source") == "hutch:scheduler"]
    latest = None
    for record in scheduler:
        reason = record.get("reason") or ""
        raw = record.get("raw") or {}
        if (
            raw.get("bot_id") == "alpha"
            and reason.startswith("schedule")
            and reason.rsplit(" ", 1)[-1] not in {"armed", "attempt"}
        ):
            latest = record
    return {"scheduler_count": len(scheduler), "latest": latest}


def next_brief_look(reference: datetime) -> tuple[str, str]:
    zone = ZoneInfo("America/Vancouver")
    local = reference.astimezone(zone)
    next_local = local.replace(hour=7, minute=0, second=0, microsecond=0)
    if next_local <= local:
        next_local = next_local + timedelta(days=1)
    utc = next_local.astimezone(timezone.utc)
    return (
        utc.strftime("%Y-%m-%dT%H:%M:%SZ"),
        next_local.strftime("%Y-%m-%dT%H:%M:%S"),
    )
