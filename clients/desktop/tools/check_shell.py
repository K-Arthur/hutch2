#!/usr/bin/env python3
"""Run the desktop shell selftests and record their evidence.

The job-chat pass runs against a real `hutch-daemon serve` service with a
scripted ACP source, so the run, chat list, Activity updates and assistant page
are all derived from the transcript store. The search pass seeds real local
stores (memory, bots, chats, attachments) and checks the private-chat exclusion
both through the adapter and through the webview. No product fixture is used.
"""

from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path

from channel_fixtures import write_policy, write_scripted_acp
from channel_harness import Serve, build, evidence, fresh_dir, run_selftest, survivors
from shell_harness import hardware, search_json, ui_selftest, write_evidence

MAIN_ASK = "Summarize what changed in my workspace today and draft a short reply."


def seed_search_data(app_data: Path, workspace: Path) -> tuple[str, str]:
    """Seed the real local stores the search adapter reads, including a private
    chat that must never appear. Returns the private chat id and title."""
    memory = app_data / "memory"
    memory.mkdir(parents=True, exist_ok=True)
    (memory / "about-you.md").write_text(
        "# About You\nName: Sam\nInvoice reminders arrive on Fridays.\n",
        encoding="utf-8",
    )
    (memory / "bots").mkdir(parents=True, exist_ok=True)
    (memory / "bots" / "default.md").write_text(
        "- Reconciles invoices every Friday.\n", encoding="utf-8"
    )
    bots = app_data / "bots"
    bots.mkdir(parents=True, exist_ok=True)
    (bots / "default.json").write_text(
        json.dumps(
            {
                "id": "default",
                "name": "Hutch",
                "face": "hutch",
                "job_description": "Invoice and admin assistant",
                "persona": "Careful with money.",
                "tools": [],
                "workspace": str(workspace),
                "schedule": {"kind": "manual"},
                "triggers": [],
                "memory": {"shared_with": []},
            }
        ),
        encoding="utf-8",
    )
    desktop = app_data / "desktop"
    desktop.mkdir(parents=True, exist_ok=True)
    now = int(time.time())
    private = ("private", "Private invoice chat")
    (desktop / "chats.json").write_text(
        json.dumps(
            [
                {
                    "id": private[0],
                    "title": private[1],
                    "assistant_id": "default",
                    "created_at": now,
                    "linked_run_ids": [],
                },
                {
                    "id": "local-invoice",
                    "title": "Invoice chase with the printer",
                    "assistant_id": "default",
                    "created_at": now,
                    "linked_run_ids": [],
                },
            ]
        ),
        encoding="utf-8",
    )
    attachments = app_data / "attachments"
    attachments.mkdir(parents=True, exist_ok=True)
    outside = app_data / "invoice-notes.txt"
    outside.write_text("printer invoice 42\n", encoding="utf-8")
    (attachments / "attachments.json").write_text(
        json.dumps(
            [
                {
                    "file": {
                        "id": "att-invoice",
                        "name": "invoice-notes.txt",
                        "kind": "Text",
                        "size": "16 B",
                        "made_by": "you",
                        "made_by_name": "You",
                        "when": "Today",
                        "filter": "from-you",
                    },
                    "path": str(outside),
                    "added_at": "just now",
                }
            ]
        ),
        encoding="utf-8",
    )
    return private


def job_chat(source: Path) -> dict:
    app_data = fresh_dir("hutch-job-chat")
    workspace = fresh_dir("hutch-job-workspace")
    write_policy(app_data, workspace)
    service = Serve(app_data, require_key=False, source=source)
    pids = service.pids()
    try:
        service.start_engine()
        service.wait_engine("running", timeout=60)
        report = run_selftest(
            service,
            app_data,
            "job-chat",
            timeout=180,
            extra_env={"HUTCH_INITIAL_ROUTE": "#/chat/main"},
        )
        if report.get("passed") is not True:
            raise AssertionError(f"job-chat selftest failed: {report}")
        routes = report.get("details", {}).get("routes", [])
        expected = ["card", "chat list", "Activity updates", "assistant page"]
        if sorted(routes) != sorted(expected):
            raise AssertionError(f"job-chat routes incomplete: {routes}")
        return {
            "chat_id": report.get("details", {}).get("chat_id"),
            "run_state": report.get("details", {}).get("run_state"),
            "routes": routes,
            "steps": report.get("steps"),
        }
    finally:
        pids.extend(service.pids())
        service.shutdown()
        if survivors(pids):
            raise AssertionError(f"processes left running: {survivors(pids)}")


def search_pass() -> dict:
    app_data = fresh_dir("hutch-search")
    workspace = fresh_dir("hutch-search-workspace")
    private_id, private_title = seed_search_data(app_data, workspace)
    ui = ui_selftest(app_data, "search")
    if ui.get("passed") is not True:
        raise AssertionError(f"search selftest failed: {ui}")
    queries = [private_title, *private_title.split(), "invoice"]
    direct = []
    for query in queries:
        response = search_json(query, app_data)
        text = json.dumps(response.get("groups", []))
        if private_id in text or private_title in text:
            raise AssertionError(f"private chat leaked in search for {query!r}")
        direct.append({"query": query, "total": response.get("total", 0)})
    invoice = search_json("invoice", app_data)
    kinds = sorted(group.get("kind") for group in invoice.get("groups", []) if group.get("results"))
    if kinds != ["assistants", "chats", "files", "memory"]:
        raise AssertionError(f"invoice search groups were {kinds}")
    return {
        "private_id": private_id,
        "private_title": private_title,
        "queries_checked": direct,
        "ui_steps": ui.get("steps"),
        "invoice_groups": kinds,
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    source_dir = fresh_dir("hutch-job-source")
    source = write_scripted_acp(source_dir)
    payload = {"date": time.strftime("%Y-%m-%d %H:%M:%S %z"), "hardware": hardware()}
    job = job_chat(source)
    print(f"job chat: {job['chat_id']} reached from {', '.join(job['routes'])}")
    payload["job_chat"] = job
    search = search_pass()
    print(f"search: private chat absent for {len(search['queries_checked'])} queries; UI flows pass")
    payload["search"] = search
    gallery_dir = fresh_dir("hutch-gallery")
    gallery = ui_selftest(gallery_dir, "gallery")
    if gallery.get("passed") is not True:
        raise AssertionError(f"gallery selftest failed: {gallery}")
    theme = ui_selftest(gallery_dir, "theme")
    if theme.get("passed") is not True:
        raise AssertionError(f"theme selftest failed: {theme}")
    payload["gallery"] = {"steps": gallery.get("steps"), "details": gallery.get("details")}
    payload["theme"] = {"steps": theme.get("steps"), "details": theme.get("details")}
    print("gallery: loaded inside the shell; theme: light and dark both render")
    evidence("shell.json", payload)
    print("SHELL SELFTESTS PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"SHELL SELFTESTS FAILED: {error}", file=sys.stderr)
        sys.exit(1)
