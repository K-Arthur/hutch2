#!/usr/bin/env python3
"""Screen flows for the T5 live proof."""
from __future__ import annotations

import json
import time
from datetime import datetime, timezone
from pathlib import Path

from pty_probe import Session
from t2_live_support import ROOT, TUI, Serve
from t3_live_support import env_for

from t5_live_harness import *
from t5_live_support import independent_routines, next_brief_look, read_records

def check_settings(session: Session, out: Path, app_data: Path, service: Serve, payload: dict) -> None:
    goto(session, "0", "Settings · General")
    wait_text(session, "low-risk approvals batched: on", 15)
    wide, compact = capture(out, session, "t5-19-settings", "Settings · General")
    for needle in ["Settings · General", "Spend caps", "Approvals batching", "Notifications", "Sync"]:
        check(needle in wide, f"Settings shows {needle}")
    check("no desktop or daemon store" in wide and "no store" in wide, "Settings shows honest gaps")
    check("expl" in wide or "explicit save" in wide, "Settings states explicit save")
    check("desktop/approvals-settings.json" in wide, "Settings names the batching store")
    send(session, "j", "j")
    send(session, " ", "space")
    wait_text(session, "pending off", 10)
    send(session, "s", "s")
    wait_text(session, "saved: approvals batching off", 10)
    stored = json.loads((app_data / "desktop" / "approvals-settings.json").read_text(encoding="utf-8"))
    check(stored.get("batch_low_risk") is False, "independent store read sees batching off")
    desktop_src = (ROOT / "clients/desktop/src-tauri/src/approvals/settings.rs").read_text(encoding="utf-8")
    check(
        'desktop").join("approvals-settings.json")' in desktop_src
        and "batch_low_risk" in desktop_src,
        "batching store path and shape match the desktop module",
    )
    send(session, "k", "k")
    send(session, ENTER, "enter")
    wait_text(session, "editing", 10)
    for _ in range(3):
        send(session, "\x7f", "backspace")
    send(session, "0.75", "type:0.75")
    send(session, TAB, "tab")
    send(session, "\x7f", "backspace")
    send(session, "3", "type:3")
    send(session, ENTER, "enter")
    wait_text(session, "policy caps saved", 15)
    policy = json.loads((app_data / "policy" / "policy.json").read_text(encoding="utf-8"))
    caps = policy.get("caps") or {}
    check(caps.get("per_run_usd") == 0.75, "independent policy.json sees per_run 0.75")
    check(caps.get("per_day_usd") == 3.0, "independent policy.json sees per_day 3.0")
    check((caps.get("per_action_class_usd") or {}).get("read") == 0.2, "caps class read preserved")
    status, view = service.request("GET", "/v1/policy/caps")
    check(
        status == 200 and view.get("available") is True
        and view.get("caps", {}).get("per_run_usd") == 0.75
        and view.get("caps", {}).get("per_day_usd") == 3.0,
        "desktop caps channel view agrees with the terminal write",
    )
    screen = session.term.text()
    check("per-run $0.75" in screen and "per-day $3.00" in screen, "Settings repaints with saved caps")
    payload["settings"] = {
        "approvals_store_path": str(app_data / "desktop" / "approvals-settings.json"),
        "approvals_store": stored,
        "desktop_module": "clients/desktop/src-tauri/src/approvals/settings.rs",
        "caps_policy": caps,
        "caps_channel": view,
    }
    send(session, ESC, "esc")
    wait_text(session, "your assistant", 10)


def check_providers(session: Session, out: Path, app_data: Path, service: Serve, payload: dict) -> None:
    goto(session, "p", "Settings · Providers & Keys")
    wait_text(session, "OpenRouter", 15)
    wide, compact = capture(out, session, "t5-24-providers", "Settings · Providers & Keys")
    provider = json.loads((app_data / "providers" / "openrouter.json").read_text(encoding="utf-8"))
    router = json.loads((app_data / "router.json").read_text(encoding="utf-8"))
    status, keys = service.request("GET", "/v1/providers/keys")
    check(status == 200 and len(keys.get("records", [])) == 1, "providers keys route returns the record")
    key_ref = provider["bot_keys"][0]["key_ref"]
    check(keys["records"][0]["key_ref"] == key_ref, "keys route key_ref agrees with provider file")
    for model in [m["id"] for m in provider["models"]]:
        check(model in wide, f"Providers lists model {model}")
    rule = router["difficulty_rules"][0]
    check(f"rule {rule['difficulty']} · {rule['tier']}" in wide, "Providers lists difficulty rule")
    check(rule["model"] in wide and rule["provider"] in wide, "Providers routing agrees with router.json")
    check(key_ref in wide and "ZDR on" in wide, "Providers shows key reference and ZDR state")
    check("CREDENTIAL ACTIONS" in wide and "desktop-only" in wide, "Providers marks credentials desktop-only")
    check("OpenRouter" in compact and "selected for" in wide, "Providers shows active provider")
    send(session, ENTER, "enter")
    wait_text(session, "Provider · OpenRouter", 10)
    detail = frame(out, "t5-24-provider-detail-120x40.txt", session, "provider detail overlay")
    check(key_ref in detail and "ZDR on" in detail and "desktop keychain" in detail,
          "provider detail is read-only about credentials")
    send(session, ESC, "esc")
    send(session, "n", "n")
    wait_text(session, "desktop action: adding", 10)
    send(session, ESC, "esc")
    wait_text(session, "your assistant", 10)
    payload["providers"] = {
        "provider_file": provider["provider"],
        "key_ref": key_ref,
        "keys_route": keys["records"],
        "router_rule": rule,
    }


def check_routines(session: Session, out: Path, app_data: Path, service: Serve, facts: dict, payload: dict) -> None:
    goto(session, "8", "Routines")
    wait_text(session, "Morning brief", 15)
    wait_text(session, "DIGEST ·", 15)
    wide, compact = capture(out, session, "t5-21-routines", "Routines")
    for needle in [
        "read-only · no pause flag",
        "cron 0 7 * * * · America/Vancouver",
        "last: skipped · skipped (bot_busy)",
        "existing run run-sched",
        "event trigger · webhook /hooks/job",
        "Watch docs",
        "watcher · folder watched",
        "digest:2026-12-16T14:00:00Z",
    ]:
        check(needle in wide, f"Routines shows {needle}")
    status, digest = service.request("GET", "/v1/digest")
    check(status == 200 and digest.get("digest_id") == facts["digest"]["digest_id"],
          "digest route returns the seeded digest")
    independent = independent_routines(Path(facts["events"]))
    latest = independent["latest"] or {}
    raw = latest.get("raw") or {}
    check(raw.get("reason") == "bot_busy" and raw.get("existing_run_id") == "run-sched",
          "independent scheduler record read matches screen outcome")
    expected_utc, expected_local = next_brief_look(datetime.now(timezone.utc))
    screen = session.term.text()
    check("next: " in screen and "America/Vancouver" in screen, "Routines shows next run")
    check(expected_local in screen or expected_utc in screen,
          "next run agrees with independent zoneinfo cron computation")
    send(session, "p", "p")
    wait_text(session, "read-only: bot records have no pause or enable flag", 10)
    frame(out, "t5-21-routines-readonly-120x40.txt", session, "routines pause is read-only")
    send(session, ESC, "esc")
    wait_text(session, "your assistant", 10)
    payload["routines"] = {
        "scheduler_records": independent["scheduler_count"],
        "latest_outcome": latest,
        "digest": {"status": status, "digest_id": facts["digest"]["digest_id"]},
        "next_independent": {"utc": expected_utc, "local": expected_local},
    }


def check_files(session: Session, out: Path, app_data: Path, facts: dict, payload: dict) -> None:
    goto(session, "9", "Files")
    wait_text(session, "Overnight review.md", 15)
    wide, compact = capture(out, session, "t5-22-files", "Files")
    sidecar = json.loads((app_data / "drafts" / "draft-run-report.meta.json").read_text(encoding="utf-8"))
    content = (app_data / "drafts" / "draft-run-report.md").read_text(encoding="utf-8")
    for needle in [
        sidecar["name"], sidecar["kind"], sidecar["size"], sidecar["status"],
        sidecar["made_by_name"], sidecar["prompt"],
        sidecar["source_items"][0]["label"] + " " + sidecar["source_items"][0]["detail"],
        sidecar["source_items"][1]["label"] + " " + sidecar["source_items"][1]["detail"],
    ]:
        check(needle in wide, f"Files shows sidecar field {needle}")
    check("export desktop" in wide and "reveal desktop" in wide, "Files marks desktop-only actions")
    for item in sidecar["source_items"]:
        check(item["seq"] in facts["seqs"].values() or item["seq"] in [facts["seqs"]["report_start"], facts["seqs"]["report_end"]],
              "sidecar source seq traces to a seeded store record")
    send(session, ENTER, "enter")
    wait_text(session, "Deliverable · Overnight review.md", 10)
    overlay = frame(out, "t5-22-deliverable-120x40.txt", session, "deliverable overlay read-only")
    check("PROMPT" in overlay and sidecar["prompt"] in overlay, "deliverable overlay shows prompt")
    check("SOURCES" in overlay and sidecar["source_items"][0]["detail"] in overlay,
          "deliverable overlay shows sidecar sources")
    check("CONTENT · READ-ONLY" in overlay and "Checked the overnight inbox" in overlay,
          "deliverable overlay shows markdown content read-only")
    check(content.startswith("Scheduled report"), "deliverable markdown read from drafts folder")
    send(session, ESC, "esc")
    send(session, "x", "x")
    wait_text(session, "desktop action: export copies the deliverable", 10)
    send(session, ESC, "esc")
    wait_text(session, "your assistant", 10)
    payload["files"] = {
        "sidecar": sidecar,
        "sidecar_path": str(app_data / "drafts" / "draft-run-report.meta.json"),
        "markdown_path": str(app_data / "drafts" / "draft-run-report.md"),
        "markdown_size": len(content.encode("utf-8")),
    }


def check_feed(session: Session, out: Path, app_data: Path, service: Serve, facts: dict, payload: dict) -> None:
    goto(session, "7", "Feed")
    wait_text(session, "Waiting approval approval-live", 20)
    wide, compact = capture(out, session, "t5-04-feed", "NEEDS YOU")
    for needle in [
        "NEEDS YOU · 1",
        "NEW FOR YOU",
        "Waiting approval approval-live",
        "folder watched-docs: added fresh.txt",
        "WATCHED SOURCES",
        "folder docs · watched",
        "STANDING RULES",
        "STOPPED SHOWING",
    ]:
        check(needle in wide, f"Feed shows {needle}")
    brief = facts["brief"]
    for forbidden in [
        facts["private"]["run_id"], facts["private"]["title"], facts["private"]["reply"],
        "Shopify", "Northwind", "Whitecaps", "Design jobs, free meetups",
    ]:
        check(forbidden not in wide and forbidden not in compact, f"Feed excludes {forbidden!r}")
    status, served = service.request("GET", "/v1/brief")
    check(status == 200 and served.get("brief_id") == brief["brief_id"], "brief route returns the record")
    records = read_records(Path(facts["events"]))
    seqs = {record.get("store_seq") for record in records}
    for line in brief["waiting_approvals"] + brief["overnight_changes"]:
        store_seq = (line.get("source") or {}).get("store_seq")
        if store_seq is not None:
            check(store_seq in seqs, f"brief line {line['line_id']} names a real store record")
    check(len(served.get("overnight_changes") or []) == 4, "daemon brief carries the seeded records")
    send(session, "j", "j")
    send(session, ENTER, "enter")
    wait_text(session, "Source ·", 10)
    source_frame = frame(out, "t5-04-watcher-source-120x40.txt", session, "watcher source record resolved")
    watch_seq = facts["seqs"]["watch_diff"]
    check(f"store record #{watch_seq}" in source_frame, "source overlay resolves store_seq")
    check("hutch:watcher" in source_frame and "watch diff" in source_frame,
          "source overlay shows the watcher record")
    send(session, ESC, "esc")
    send(session, "i", "i")
    wait_text(session, "WHY THIS IS IN YOUR FEED", 10)
    why = frame(out, "t5-04-why-panel-120x40.txt", session, "why this panel")
    check("YOU ASKED FOR" in why and "WHERE HUTCH FOUND IT" in why, "why panel has source facts")
    check("resolved in the" in why, "why panel resolves the source record")
    check("RECORDED COST" in why, "why panel shows recorded cost state")
    send(session, "x", "x")
    send(session, "k", "k")
    send(session, ENTER, "enter")
    wait_text(session, "approval approval-live · waiting on you", 15)
    moment = frame(out, "t5-04-approval-moment-120x40.txt", session, "approval card opens T2 moment")
    check("approval-live" in moment or "WAITING ON YOU" in moment, "approval moment names the approval")
    payload["feed"] = {
        "brief_id": brief["brief_id"],
        "brief_lines": len(brief["waiting_approvals"]) + len(brief["overnight_changes"]),
        "source_records": [facts["seqs"]["approval"], facts["seqs"]["watch_diff"], facts["seqs"]["digest"]],
        "private_excluded": facts["private"]["run_id"],
        "cards": {"needs_you": 1, "new_for_you": 1, "overnight_runs": 2},
    }


def check_themes(session: Session, out: Path, app_data: Path, facts: dict, service: Serve, pids: list[int]) -> None:
    goto(session, "t", "Settings · Themes")
    wait_text(session, "Hutch Dark", 15)
    wide, compact = capture(out, session, "t5-20-themes", "Settings · Themes")
    for name in THEMES:
        check(name in wide, f"Themes lists {name}")
    for needle in ["17.03", "7.97", "6.14", "AA ✓", "SEMANTIC TOKEN ROLES", "ground #09090b"]:
        check(needle in wide, f"Themes preview measures {needle}")
    raw_before = len(session.raw)
    palette(session, "Theme: Hutch Light", "Theme: Hutch Light")
    wait_text(session, "enter apply & save", 10)
    raw_after = bytes(session.raw[raw_before:])
    check(b"48;2;236;238;230" in raw_after or b"38;2;20;28;24" in raw_after,
          "theme switch repainted with the new theme colours")
    wait_theme(session, app_data, "Hutch Light")
    prefs = json.loads((app_data / "desktop" / "tui-preferences.json").read_text(encoding="utf-8"))
    check(prefs.get("theme") == "Hutch Light", "theme saved to tui-preferences.json")
    for name in THEMES:
        palette(session, f"Theme: {name}", f"Theme: {name}")
        wait_theme(session, app_data, name)
        wait_text(session, "enter apply & save", 10)
        check(f"Theme: {name}" in session.term.text(), f"theme switch announces {name} once")
    palette(session, "Theme: Nord", "Theme: Nord")
    wait_theme(session, app_data, "Nord")
    wait_text(session, "enter apply & save", 10)
    restarted = Session(
        [str(TUI), "--app-data", str(app_data), "--screen", "themes"],
        env_for(service.port, service.token, app_data),
        rows=40, cols=120,
    )
    try:
        wait_text(restarted, "Settings · Themes", 20)
        wait_text(restarted, "Nord", 10)
        time.sleep(0.2)
        restarted.pump(0.2)
        text = restarted.term.text()
        check(any("Nord" in line and "active" in line for line in text.splitlines()),
              "restarted TUI loads the persisted theme")
        frame(out, "t5-20-themes-restart-120x40.txt", restarted, "theme persisted across restart")
    finally:
        pids.append(restarted.proc.pid)
        restarted.close()
    no_color = env_for(service.port, service.token, app_data)
    no_color["NO_COLOR"] = "1"
    mono = env_for(service.port, service.token, app_data)
    mono["TERM"] = "vt100"
    mono.pop("NO_COLOR", None)
    for name, env in [("no-color", no_color), ("monochrome", mono)]:
        session2 = Session(
            [str(TUI), "--app-data", str(app_data), "--screen", "themes"],
            env,
            rows=24, cols=80,
        )
        try:
            wait_text(session2, "Settings · Themes", 20)
            session2.pump(0.3)
            raw = bytes(session2.raw)
            check(b"38;2;" not in raw and b"48;2;" not in raw,
                  f"{name} terminal receives no RGB colour escapes")
            text2 = session2.term.text()
            check("Hutch Dark" in text2 or "Nord" in text2, f"{name} still renders themes with glyphs/layout")
            check("Hutch needs at least 80 by 24" not in text2, f"{name} renders the real layout")
            frame(out, f"t5-20-themes-{name}-80x24.txt", session2, f"themes on {name} terminal")
        finally:
            pids.append(session2.proc.pid)
            session2.close()
