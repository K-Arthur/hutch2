#!/usr/bin/env python3
"""Live-proof stages for the T4 slice."""
from __future__ import annotations

import time
from pathlib import Path

from pty_probe import Session
from t2_live_support import TUI, Serve
from t3_live_support import env_for
from t4_live_harness import (
    CTRL_G,
    CTRL_K,
    CTRL_P,
    CTRL_W,
    ENTER,
    ESC,
    PRIVATE_LABEL,
    SECRET_PROMPT,
    SECRET_REPLY,
    check,
    forbidden_absent,
    frame,
    lines_hold,
    palette,
    parse_store,
    resize,
    send,
    snap,
    status_and_composer,
    stream_phrase,
    usd_label,
    wait_text,
)


def open_main_chat(session: Session) -> None:
    palette(session, "main chat", "Main chat")
    snap(session)


def private_stage(session: Session, service: Serve, out: Path, app_data: Path,
                  payload: dict) -> None:
    wait_text(session, "your assistant", 25)
    open_main_chat(session)
    sidebar = session.term.text()
    check("Private chat" in sidebar and "ctrl+shift+p" in sidebar,
          "sidebar shows the Private chat action with its key chip")
    send(session, CTRL_K, "ctrl+k")
    wait_text(session, "command", 8)
    time.sleep(0.1)
    send(session, "private chat", "type:private chat")
    wait_text(session, "Private chat", 8)
    time.sleep(0.1)
    send(session, ENTER, "enter")
    wait_text(session, PRIVATE_LABEL, 15)
    wait_text(session, "Proof Cloud", 15)
    warning = snap(session, 0.2)
    check(PRIVATE_LABEL in warning, "private frame label present before send")
    check("proof-model" in warning and "Proof Cloud" in warning,
          "model state names the model and cloud provider from GET /v1/private/model")
    check("not private from Proof Cloud" in warning,
          "warning names the provider before anything is sent")
    check("nothing typed here is saved" in warning,
          "private composer and frame state nothing is saved")
    frame(out, "t4-01-private-warning-120x40.txt", session, "private warning before send")
    resize(session, 24, 80)
    compact = snap(session)
    frame(out, "t4-02-private-warning-80x24.txt", session, "private warning at 80x24")
    check(PRIVATE_LABEL in compact and "nothing typed here is saved" in compact,
          "compact private warning carries label and unsaved hint")
    check(lines_hold(compact), "compact private warning lines stay within 80 columns")
    resize(session, 40, 120)
    snap(session)
    send(session, SECRET_PROMPT, "type:private prompt")
    send(session, ENTER, "enter")
    wait_text(session, ["WAITING ON YOU", "parked"], 25)
    waiting = snap(session, 0.2)
    check("WAITING ON YOU" in waiting and "private-secret.txt" in waiting,
          "private run parks an approval through the approvals moment")
    frame(out, "t4-03-private-approval-120x40.txt", session, "private parked approval")
    resize(session, 24, 80)
    approve_compact = snap(session)
    frame(out, "t4-04-private-approval-80x24.txt", session, "private parked approval 80x24")
    check(PRIVATE_LABEL in approve_compact and "WAITING ON YOU" in approve_compact,
          "private approval state keeps the dashed label")
    check(lines_hold(approve_compact), "private approval compact frame holds 80 columns")
    resize(session, 40, 120)
    snap(session)
    send(session, "a", "a approve once")
    finished = wait_text(session, "completed · run", 25)
    check(PRIVATE_LABEL in finished, "private finished state keeps the dashed label")
    check(SECRET_PROMPT in finished, "private finished frame keeps the session transcript")
    frame(out, "t4-05-private-finished-120x40.txt", session, "private run completed")
    private_id = record_private_result(service, app_data, out, payload)
    send(session, CTRL_W, "ctrl+w")
    wait_text(session, "closed; nothing was saved", 15)
    snap(session)
    closed = session.term.text()
    check("closed; nothing was saved" in closed, "closing private chat states nothing was saved")
    for marker in [SECRET_PROMPT, SECRET_REPLY, private_id]:
        check(marker not in closed, f"closed private screen leaves no {marker!r}")
    check("Private chat" in closed and "Private, not saved · closed" in closed,
          "sidebar stays and the close notice names the private label")
    frame(out, "t4-06-private-closed-120x40.txt", session, "private chat closed")


def record_private_result(service: Serve, app_data: Path, out: Path, payload: dict) -> str:
    records = parse_store(app_data)
    private_records = [r for r in records
                       if str(r.get("run_id") or "").startswith("private-")]
    ids = {r["run_id"] for r in private_records}
    check(len(ids) == 1, f"private run wrote records under one private id: {ids}")
    private_id = next(iter(ids))
    ticks = [r for r in private_records if r.get("type") == "budget.tick"]
    check(len(ticks) == 1 and len(private_records) == 1,
          "the only persisted private record is its budget.tick cost")
    tick = ticks[0]
    cost = (tick.get("payload") or {}).get("cost") or {}
    check(cost.get("computed_usd") is not None and cost.get("pricing_available") is True,
          "private budget tick carries priced cost from the daemon")
    stored = (app_data / "transcript" / "events.jsonl").read_text(encoding="utf-8")
    for marker in [SECRET_PROMPT, SECRET_REPLY, "private-secret.txt"]:
        check(marker not in stored, f"store never contains private {marker!r}")
    status, detail = service.request("GET", f"/v1/runs/{private_id}/detail")
    cost_json = (detail.get("run") or {}).get("cost") or {}
    check(status == 200 and cost_json.get("known") is True
          and cost_json.get("amount_usd") == cost.get("computed_usd"),
          "daemon private detail reports cost equal to the budget tick")
    status, runs = service.request("GET", "/v1/runs?limit=200")
    check(status == 200 and all(run.get("id") != private_id for run in runs),
          "a private run never appears in the channel runs list")
    payload["private"] = {
        "run_id": private_id, "tick": tick, "expected_usd": cost.get("computed_usd"),
        "formatted": usd_label(cost.get("computed_usd") or 0.0),
    }
    return private_id


def private_exclusion_stage(session: Session, out: Path, private_id: str, expected: str) -> None:
    send(session, CTRL_P, "ctrl+p")
    switcher = wait_text(session, "Switch", 10)
    check(forbidden_absent(switcher, [private_id, SECRET_REPLY, SECRET_PROMPT]),
          "switcher never lists the closed private chat")
    send(session, ESC, "esc")
    send(session, CTRL_G, "ctrl+g")
    wait_text(session, "Go to", 8)
    send(session, "5", "5")
    history = wait_text(session, "History", 10)
    check("private chats are never listed" in history, "history names private exclusion")
    check(forbidden_absent(history, [private_id, SECRET_REPLY, SECRET_PROMPT]),
          "history never lists the closed private chat")
    send(session, ESC, "esc")
    send(session, CTRL_G, "ctrl+g")
    wait_text(session, "Go to", 8)
    send(session, "6", "6")
    wait_text(session, "Search", 10)
    send(session, SECRET_REPLY, "type:search private reply")
    wait_text(session, "No matches", 10)
    searched = snap(session)
    check("No matches" in searched, "search for private text returns no matches")
    check(forbidden_absent(searched, [private_id, "PRIVATE-ECHO one"]),
          "search never surfaces private content")
    send(session, ESC, "esc")
    send(session, ESC, "esc")
    palette(session, "spend overlay", "Spend · today")
    spend = snap(session, 0.3)
    check("Private runs · cost only" in spend, "spend shows private rows as cost only")
    check(expected in spend and f"Today: {expected}" in spend,
          f"spend today matches the private budget tick ({expected})")
    check(forbidden_absent(spend, [SECRET_REPLY, SECRET_PROMPT]),
          "spend never shows private content")
    frame(out, "t4-07-spend-private-cost-120x40.txt", session, "spend shows private cost only")
    send(session, ESC, "esc")


def compact_long_stage(session: Session, out: Path) -> None:
    open_main_chat(session)
    send(session, "T4_LONG", "type:T4_LONG")
    send(session, ENTER, "enter")
    wait_text(session, "WAITING ON YOU", 25)
    wide = snap(session, 0.25)
    check("parked-notes.txt" in wide, "long run parks an approval")
    frame(out, "t4-08-long-run-120x40.txt", session, "long run parked approval 120x40")
    resize(session, 24, 80)
    approval = snap(session)
    frame(out, "t4-09-long-run-approval-80x24.txt", session, "long run parked approval 80x24")
    check("WAITING ON YOU" in approval and "parked-notes.txt" in approval,
          "compact frame shows the parked approval")
    check(lines_hold(approval), "compact approval frame lines stay within 80 columns")
    check(status_and_composer(approval, "waiting on you"),
          "compact approval frame keeps status line and composer")
    send(session, "k", "k to assistant message")
    snap(session, 0.15)
    send(session, "k", "k to failed step")
    failed = snap(session, 0.25)
    frame(out, "t4-10-long-run-failed-80x24.txt", session, "failed step unfolded")
    check("shell" in failed and "failed" in failed,
          "failed step stays unfolded as a full card in compact")
    check(lines_hold(failed) and status_and_composer(failed, "waiting on you"),
          "failed-step frame keeps chrome at 80x24")
    send(session, "k", "k to tool group line")
    grouped = snap(session, 0.25)
    frame(out, "t4-11-long-run-group-80x24.txt", session, "folded tool group line")
    group = next((line for line in grouped.splitlines() if " tools " in line), "")
    check(bool(group), "compact frame shows one tool group line")
    check("4 tools" in group and ("≡" in group or "[r]" in group)
          and ("✎" in group or "[w]" in group), f"group line counts and icons: {group}")
    check("run " in group and "duration" in group and "enter" in group and "show" in group,
          f"group line carries cost, duration and show key: {group}")
    check("WAITING ON YOU" not in group and "parked-notes.txt" not in group,
          "approval is never hidden inside the group line")
    check(lines_hold(grouped) and status_and_composer(grouped, "waiting on you"),
          "group frame keeps chrome at 80x24")
    send(session, "g", "g newest")
    send(session, "a", "a approve once")
    wait_text(session, "completed · run", 25)
    finished = snap(session, 0.25)
    frame(out, "t4-12-long-run-finished-80x24.txt", session, "long run finished compact")
    check(lines_hold(finished), "finished compact frame lines stay within 80 columns")
    resize(session, 40, 120)
    snap(session)


def coding_artifact_stage(session: Session, out: Path, coding_id: str) -> None:
    send(session, CTRL_G, "ctrl+g")
    wait_text(session, "Go to", 8)
    send(session, "5", "5")
    wait_text(session, "History", 10)
    send(session, "Fix the planted bug", "type:history filter")
    wait_text(session, "Fix the planted bug", 10)
    send(session, ENTER, "enter")
    wait_text(session, "Fix the planted bug", 15)
    palette(session, "coding run with diff", "Diff", 15)
    wide = snap(session, 0.3)
    check("Diff · S1.11 artifact" in wide, "Screen 06 binds to the real S1.11 artifact")
    check("calculator.py" in wide and "@@" in wide, "artifact file and hunks render")
    check("return a + b" in wide, "artifact hunk lines render")
    check("No diff artifact recorded" not in wide, "artifact present: gap note is gone")
    frame(out, "t4-13-coding-artifact-120x40.txt", session, "real S1.11 artifact Screen 06")
    resize(session, 24, 80)
    compact = snap(session, 0.3)
    frame(out, "t4-14-coding-artifact-80x24.txt", session, "real S1.11 artifact 80x24")
    check("Diff · S1.11 artifact" in compact and "calculator.py" in compact,
          "compact Screen 06 shows the artifact")
    check(lines_hold(compact), "compact Screen 06 stays within 80 columns")
    resize(session, 40, 120)
    snap(session)
    send(session, ESC, "esc")
    open_main_chat(session)
    palette(session, "coding run with diff", "Diff", 15)
    absent = snap(session, 0.3)
    frame(out, "t4-15-coding-absent-120x40.txt", session, "Screen 06 states absence plainly")
    check("Diff · record-derived (no S1.11 artifact)" in absent
          and "No diff artifact recorded" in absent,
          "a run without an artifact states the absence plainly")
    send(session, ESC, "esc")


def performance_stage(session: Session, out: Path, app_data: Path, payload: dict) -> None:
    payload["default_motion_raw_has_pulse"] = stream_phrase(
        session, out, "t4-16-default-stream", "T4_STREAM", check_pulse=True)
    palette(session, "performance mode", "Performance mode: on", 12)
    snap(session)
    prefs = __import__("json").loads(
        (app_data / "desktop" / "tui-preferences.json").read_text(encoding="utf-8"))
    check(prefs.get("performance_mode") is True, "performance mode persists in tui-preferences")
    frame(out, "t4-17-performance-mode-on-120x40.txt", session, "performance mode on")
    send(session, CTRL_G, "ctrl+g")
    wait_text(session, "Go to", 8)
    send(session, "5", "5")
    wait_text(session, "History", 10)
    paged = snap(session)
    frame(out, "t4-18-performance-history-page-120x40.txt", session, "history pages in perf")
    check("page 1/" in paged and "older pages in" in paged,
          "performance mode pages history instead of drawing every page")
    send(session, ESC, "esc")
    payload["performance_stream_raw_has_pulse"] = stream_phrase(
        session, out, "t4-19-performance-stream", "T4_STREAM", check_pulse=False)
    open_main_chat(session)
    send(session, "T4_LONG", "type:T4_LONG performance")
    send(session, ENTER, "enter")
    wait_text(session, "WAITING ON YOU", 25)
    wide = snap(session, 0.3)
    lines = [line for line in wide.splitlines() if " tools " in line]
    check(bool(lines) and "enter" in lines[0] and "show" in lines[0],
          "performance mode turns compact density on even at 120x40")
    frame(out, "t4-20-performance-compact-density-120x40.txt", session,
          "compact density active in performance mode at 120x40")
    send(session, "a", "a approve once")
    wait_text(session, "completed · run", 25)
    snap(session, 0.25)


def reduced_stage(out: Path, service: Serve, app_data: Path, payload: dict) -> None:
    prefs_path = app_data / "desktop" / "tui-preferences.json"
    prefs = __import__("json").loads(
        prefs_path.read_text(encoding="utf-8")) if prefs_path.exists() else {}
    prefs["performance_mode"] = False
    prefs_path.write_text(__import__("json").dumps(prefs, indent=2) + "\n", encoding="utf-8")
    env = env_for(service.port, service.token, app_data)
    env["HUTCH_TUI_REDUCED_MOTION"] = "1"
    session = Session([str(TUI), "--app-data", str(app_data)], env, rows=40, cols=120)
    try:
        wait_text(session, "your assistant", 25)
        open_main_chat(session)
        offset = len(session.raw)
        send(session, "T4_STREAM", "type:T4_STREAM reduced")
        send(session, ENTER, "enter")
        wait_text(session, "T4CHUNK1", 15)
        first = snap(session, 0.15)
        frame(out, "t4-21-reduced-motion-stream-120x40.txt", session,
              "reduced motion stream steady cursor")
        check("\u258c" in first, "reduced motion shows a steady cursor")
        check("● working" in first.splitlines()[0], "reduced motion uses static working glyph")
        time.sleep(0.25)
        session.pump(0.2)
        second = session.term.text()
        check("\u258c" in second, "reduced motion cursor never blinks away")
        wait_text(session, "T4CHUNK8", 20)
        wait_text(session, "completed · run", 20)
        raw = bytes(session.raw[offset:]).decode("utf-8", "ignore")
        check(not any(glyph in raw for glyph in ("◑", "◒")),
              "reduced motion emits no pulse frames with performance mode off")
        payload["reduced_motion_still"] = True
    finally:
        session.close()
