#!/usr/bin/env python3
"""Run the S2.2 shell selftests and record their evidence.

The job-chat pass runs with a real probe supervising the pinned binary, so the
shell's engine state is live. The search pass runs against the fixture store and
checks the private-chat exclusion both through the adapter and the webview.
"""

from __future__ import annotations

import argparse
import json
import sys
import time

from shell_harness import (
    DESKTOP,
    Probe,
    build,
    binary_path,
    cleanup,
    fresh_dir,
    hardware,
    search_json,
    ui_selftest,
    write_evidence,
)


def seed_private() -> tuple[str, str]:
    seed = json.loads((DESKTOP / "src-tauri" / "fixtures" / "seed.json").read_text(encoding="utf-8"))
    private = next(chat for chat in seed["chats"] if chat.get("private"))
    return private["id"], private["title"]


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", default=None)
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    binary = binary_path(args.binary)
    jobs = fresh_dir("hutch-s22-job")
    probe = Probe(jobs, binary, hold_ms=120000, no_run=True)
    survivors: list[int] = []
    evidence = {"date": time.strftime("%Y-%m-%d %H:%M:%S %z"), "hardware": hardware()}
    try:
        probe.wait_ready(30)
        job = ui_selftest(jobs, "job-chat")
        if job.get("passed") is not True:
            raise AssertionError(f"job-chat selftest failed: {job}")
        routes = job.get("details", {}).get("routes", [])
        if sorted(routes) != sorted(["card", "chat list", "Activity", "assistant page"]):
            raise AssertionError(f"job-chat routes incomplete: {routes}")
        evidence["job_chat"] = {
            "chat_id": job.get("details", {}).get("chat_id"),
            "routes": routes,
            "steps": job.get("steps"),
            "probe_ready": probe.ready_event,
        }
        print(f"job chat: {job['details'].get('chat_id')} reached from {', '.join(routes)}")
    finally:
        probe.stop()
        survivors.extend(cleanup(probe.pids() + [probe.process.pid]))
    job_path = write_evidence("job-chat.json", evidence)
    search_dir = fresh_dir("hutch-s22-search")
    ui = ui_selftest(search_dir, "search")
    if ui.get("passed") is not True:
        raise AssertionError(f"search selftest failed: {ui}")
    private_id, private_title = seed_private()
    queries = [private_title, *private_title.split(), "invoice"]
    direct = []
    for query in queries:
        response = search_json(query)
        groups = response.get("groups", [])
        text = json.dumps(groups)
        if private_id in text or private_title in text:
            raise AssertionError(f"private chat leaked in search for {query!r}")
        direct.append({"query": query, "total": response.get("total", 0)})
    evidence["search"] = {
        "private_id": private_id,
        "private_title": private_title,
        "queries_checked": direct,
        "ui_steps": ui.get("steps"),
    }
    gallery = ui_selftest(search_dir, "gallery")
    if gallery.get("passed") is not True:
        raise AssertionError(f"gallery selftest failed: {gallery}")
    theme = ui_selftest(search_dir, "theme")
    if theme.get("passed") is not True:
        raise AssertionError(f"theme selftest failed: {theme}")
    modes = {
        "date": evidence["date"],
        "hardware": evidence["hardware"],
        "gallery": {"steps": gallery.get("steps"), "details": gallery.get("details")},
        "theme": {"steps": theme.get("steps"), "details": theme.get("details")},
    }
    modes_path = write_evidence("shell-ui.json", modes)
    if survivors:
        raise AssertionError(f"processes left running: {survivors}")
    evidence["survivors"] = survivors
    path = write_evidence("search-exclusion.json", evidence)
    print(f"search: private chat absent for {len(queries)} queries; UI flows pass")
    print("gallery: loaded inside the shell; theme: light and dark both render")
    print(f"evidence: {job_path}")
    print(f"evidence: {path}")
    print(f"evidence: {modes_path}")
    print("SHELL SELFTESTS PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"SHELL SELFTESTS FAILED: {error}", file=sys.stderr)
        sys.exit(1)
