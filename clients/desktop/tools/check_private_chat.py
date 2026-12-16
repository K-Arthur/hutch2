#!/usr/bin/env python3
"""Prove S2.11's private chat surface against the real daemon and desktop shell."""

from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path

from channel_harness import Serve, base_evidence, build, evidence, fresh_dir
from private_chat_fixtures import (
    APPROVAL_TARGET,
    PROMPT,
    REPLY,
    STREAM_ONE,
    STREAM_TWO,
    MockUpstream,
    write_fixture,
    write_source,
)
from private_chat_support import SHOTS, run_cli, selftest_with_shots, survivors

DAEMON = Path(__file__).resolve().parents[3] / "target" / "debug" / "hutch-daemon"
ASSERTIONS: list[dict] = []


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def clear_markers(directory: Path) -> None:
    directory.mkdir(parents=True, exist_ok=True)
    for suffix in ("ready", "go"):
        for path in directory.glob(f"*.{suffix}"):
            path.unlink()


def verify_shot(name: str, shots: list[str]) -> dict:
    path = SHOTS / f"{name}.png"
    check(str(path) in shots, f"screenshot handshake ran for {name}")
    check(path.is_file(), f"screenshot {name}.png exists")
    data = path.read_bytes()
    check(data.startswith(b"\x89PNG\r\n\x1a\n"), f"{name}.png is a PNG")
    check(len(data) > 5000, f"{name}.png has visible content ({len(data)} bytes)")
    return {"name": name, "path": str(path.relative_to(Path(__file__).resolve().parents[3])),
            "bytes": len(data)}


def verify_transcript(app_data: Path, run_id: str, approval_id: str) -> dict:
    transcript = app_data / "transcript" / "events.jsonl"
    records = [json.loads(line) for line in transcript.read_text(encoding="utf-8").splitlines() if line.strip()]
    private_records = [record for record in records if record.get("run_id") == run_id]
    check(len(private_records) == 1, f"one private record persisted (got {len(private_records)})")
    record = private_records[0]
    check(record.get("type") == "budget.tick", "the private record is a budget.tick")
    payload = record.get("payload") or {}
    check(payload.get("bot_id") in ("hutch", "default"), f"private tick names the bot: {payload.get('bot_id')}")
    cost = payload.get("cost") or {}
    computed = cost.get("computed_usd")
    check(cost.get("pricing_available") is True and isinstance(computed, (int, float)) and computed > 0,
          f"private tick carries priced cost: {cost}")
    for forbidden in ("prompt", "content", "summary", "target", "command", "approval_id", "response"):
        check(forbidden not in payload, f"private tick has no {forbidden} field")
    serialized = json.dumps(record)
    for marker in (PROMPT, STREAM_ONE, STREAM_TWO, REPLY, APPROVAL_TARGET, approval_id):
        check(marker not in serialized, f"private tick contains no private {marker!r}")
    whole = transcript.read_text(encoding="utf-8")
    for marker in (PROMPT, STREAM_ONE, STREAM_TWO, REPLY, APPROVAL_TARGET):
        check(marker not in whole, f"transcript store contains no private {marker!r}")
    log = (app_data / "logs" / "zeroclaw.log")
    if log.exists():
        log_text = log.read_text(encoding="utf-8", errors="replace")
        for marker in (PROMPT, REPLY):
            check(marker not in log_text, f"engine log contains no private {marker!r}")
    return {"record": record, "expected_usd": computed, "private_records": len(private_records)}


def verify_rollup(app_data: Path, run_id: str, expected_usd: float) -> dict:
    rollups = run_cli([str(DAEMON), "rollups", "--app-data", str(app_data), "--json"])
    bot_rows = rollups.get("bots") or []
    bot = next((row for row in bot_rows if row.get("scope_id") in ("hutch", "default")), None)
    day_rows = rollups.get("days") or []
    spent = round(sum(float(row.get("spent_usd") or 0.0) for row in day_rows), 12)
    check(bot is not None and round(float(bot.get("spent_usd") or 0.0), 12) >= round(expected_usd, 12),
          "daemon bot rollup includes the private cost tick")
    check(abs(spent - round(expected_usd, 12)) < 1e-9, "daemon day rollup includes only the private cost tick")
    check(not any(secret in json.dumps(rollups) for secret in (PROMPT, REPLY, APPROVAL_TARGET)),
          "daemon rollups carry no private content")
    return {"bot": bot, "day_spent_usd": spent}


def verify_main_flow(service: Serve, app_data: Path, mock: MockUpstream, payload: dict) -> None:
    clear_markers(SHOTS)
    report = selftest_with_shots(service, app_data, "private-chat", SHOTS, "#/chat/main", timeout=260)
    check(
        report.get("exit_code") == 0 and report.get("passed") is True,
        f"private-chat selftest passed: {report.get('details')} steps={report.get('steps')}",
    )
    details = report.get("details") or {}
    shots = report.get("screenshots") or []
    captured = [verify_shot(name, shots) for name in
                ("empty", "warning", "compact", "local", "streaming", "approval", "refused", "finished")]
    check(len(mock.calls) >= 1, "the private run invoked the daemon provider proxy")
    run_id = details["run_id"]
    approval_id = details["approval_id"]
    status, runs = service.request("GET", "/v1/runs?limit=200")
    check(status == 200 and all(run.get("id") != run_id for run in runs), "closed private run never appears in /v1/runs")
    status, approvals = service.request("GET", f"/v1/approvals?run_id={run_id}")
    check(status == 200 and approvals == [], "closed private approval no longer exists")
    transcript = verify_transcript(app_data, run_id, approval_id)
    rollup = verify_rollup(app_data, run_id, transcript["expected_usd"])
    payload["main"] = {
        "steps": report.get("steps"),
        "details": details,
        "screenshots": captured,
        "mock_upstream_calls": len(mock.calls),
        "transcript": transcript,
        "rollup": rollup,
    }
    print(f"private chat: closed {run_id} left one cost-only budget tick ({transcript['expected_usd']})")
    print(f"private chat: {len(captured)} screenshots show the dashed frame and label")


def verify_reload_flow(service: Serve, app_data: Path, payload: dict) -> None:
    source = selftest_with_shots(service, app_data, "private-reload-source", None, "#/chat/main", timeout=180)
    check(source.get("exit_code") == 0 and source.get("passed") is True,
          f"private-reload-source selftest passed: {source.get('details')}")
    source_details = source.get("details") or {}
    run_id = source_details["run_id"]
    approval_id = source_details["approval_id"]
    status, detail = service.request("GET", f"/v1/runs/{run_id}/detail")
    check(status == 200 and detail.get("run", {}).get("state") == "waiting_approval",
          "the daemon still holds the live private run before reload")
    status, approvals = service.request("GET", f"/v1/approvals?run_id={run_id}")
    check(status == 200 and any(item.get("id") == approval_id and item.get("state") == "pending" for item in approvals),
          "the daemon still holds the pending private approval before reload")
    clear_markers(SHOTS)
    reload_report = selftest_with_shots(service, app_data, "private-reload", SHOTS, "#/private", timeout=150)
    check(reload_report.get("exit_code") == 0 and reload_report.get("passed") is True,
          f"private-reload selftest passed: {reload_report.get('details')}")
    reload_details = reload_report.get("details") or {}
    check(reload_details.get("restored_run") is False and reload_details.get("restored_approval") is False,
          "reload restored no private run or approval")
    shot = verify_shot("reload-empty", reload_report.get("screenshots") or [])
    status, still = service.request("GET", f"/v1/approvals?run_id={run_id}")
    check(status == 200 and any(item.get("id") == approval_id for item in still),
          "the reload left the live daemon memory intact but unread by the new shell")
    cancel_status, _ = service.request("POST", f"/v1/runs/{run_id}/cancel", {})
    check(cancel_status in (200, 202), f"cancel of the reload run answered {cancel_status}")
    deadline = time.time() + 10
    terminal = False
    while time.time() < deadline:
        status, run = service.request("GET", f"/v1/runs/{run_id}")
        if status == 200 and run.get("terminal") is True:
            terminal = True
            break
        time.sleep(0.1)
    check(terminal, "the reload-source private run ended after cancel")
    payload["reload"] = {
        "source": source_details,
        "reload": reload_details,
        "screenshot": shot,
        "daemon_live_before_reload": {"state": detail.get("run", {}).get("state"), "approval": approval_id},
    }
    print("reload: a fresh shell showed the empty private state while the daemon held live memory")


def verify_unavailable_flow(payload: dict) -> None:
    offline = fresh_dir("hutch-s211-offline")
    clear_markers(SHOTS)
    report = selftest_with_shots(None, offline, "private-unavailable", SHOTS, "#/private", timeout=120)
    check(report.get("exit_code") == 0 and report.get("passed") is True,
          f"private-unavailable selftest passed: {report.get('details')}")
    shot = verify_shot("unavailable", report.get("screenshots") or [])
    clear_markers(SHOTS)
    payload["unavailable"] = {"steps": report.get("steps"), "details": report.get("details"), "screenshot": shot}
    print("preview failure: unavailable daemon blocked sending and showed its reason")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    root = fresh_dir("hutch-s211")
    app_data = root / "app-data"
    workspace = root / "workspace"
    mock = MockUpstream()
    pids: list[int] = []
    payload = base_evidence()
    payload["scope"] = {
        "app_data": str(app_data),
        "workspace": str(workspace),
        "provider": "proofcloud (fixture OpenAI-compatible upstream through the daemon proxy)",
        "local_provider": "ollama (explicit model choice, no real Ollama call)",
        "screenshots": str(SHOTS.relative_to(Path(__file__).resolve().parents[3])),
    }
    try:
        write_fixture(app_data, workspace, mock.base_url)
        source = write_source(root / "source")
        service = Serve(app_data, require_key=False, source=source)
        pids.extend(service.pids())
        try:
            service.start_engine()
            service.wait_engine("running", timeout=60)
            verify_main_flow(service, app_data, mock, payload)
            verify_reload_flow(service, app_data, payload)
        finally:
            try:
                pids.extend(service.pids())
            except Exception:
                pass
            service.shutdown()
            time.sleep(0.3)
        verify_unavailable_flow(payload)
        alive = survivors(pids)
        check(not alive, f"no daemon, engine or shell process is left running: {alive}")
        payload["survivors"] = alive
    finally:
        mock.close()
        payload["assertions"] = ASSERTIONS
        evidence("private-chat.json", payload)
    if any(not item["passed"] for item in ASSERTIONS):
        print("PRIVATE CHAT CHECKS FAILED", file=sys.stderr)
        return 1
    print(f"{len(ASSERTIONS)} assertions passed")
    print("PRIVATE CHAT CHECKS PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"PRIVATE CHAT CHECKS FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
