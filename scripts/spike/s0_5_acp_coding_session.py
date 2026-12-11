#!/usr/bin/env python3
"""S0.5 ACP coding session: OpenCode fixes a planted bug in a scratch repo.

The harness creates a disposable git repo, verifies the bug fails before the
session, drives OpenCode over ACP, decides every permission request (inside
the scratch repo allowed, outside denied), verifies the test itself afterwards,
captures the diff, and parses the full stream into the C3 shape with the S0.4
lossless standard.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

from s0_2_drive import expect, utc_stamp
from s0_3_support import PolicyAcpClient
from s0_4_support import load_jsonl
from s0_5_permissions import handle_server_request
from s0_5_scratch import init_scratch_repo, repo_snapshot, run_test
from s0_5_support import (
    DEFAULT_BINARY,
    DEFAULT_MODEL,
    build_env,
    cleanup_new_processes,
    close_session,
    freshness,
    initialize,
    pids,
    preflight,
    run_prompt,
    scan_for_key,
    session_new,
    write_opencode_config,
)
from s0_5_transcript import OpenCodeC3Parser

DEFAULT_OUT_ROOT = Path.home() / ".cache" / "hutch-spike" / "s0.5"
PROMPT = (
    "The test is failing. Find and fix the bug in calculator.py so the test "
    "passes. Do not modify test_calculator.py. Work only inside this "
    "repository. Run the test to verify the fix."
)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="S0.5 OpenCode ACP coding session")
    parser.add_argument("--binary", type=Path, default=DEFAULT_BINARY)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT_ROOT)
    parser.add_argument("--scratch", type=Path, default=None)
    parser.add_argument("--model", default=DEFAULT_MODEL)
    parser.add_argument("--timeout", type=float, default=300.0)
    return parser.parse_args()


def save_json(path: Path, payload: object) -> None:
    path.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")


def save_text(path: Path, text: str) -> None:
    path.write_text(text, encoding="utf-8")


def build_transcript(
    out_dir: Path, trace_path: Path, session_id: str, model: str
) -> dict:
    parser = OpenCodeC3Parser(
        load_jsonl(trace_path),
        out_dir / "no-ledger.jsonl",
        session_id,
        model=model,
    )
    result = parser.parse()
    save_json(out_dir / "transcript.c3.json", result)
    ordered = sorted(
        result["events"] + result["unmapped"], key=lambda item: item["order"]
    )
    with (out_dir / "transcript.c3.jsonl").open("w", encoding="utf-8") as handle:
        for item in ordered:
            kind = "event" if "type" in item else "unmapped"
            handle.write(
                json.dumps({"record_kind": kind, "record": item}, separators=(",", ":"))
                + "\n"
            )
    save_json(
        out_dir / "transcript.reconciliation.json",
        {
            "counts": result["counts"],
            "checks": result["checks"],
            "excluded_ledger": result["excluded_ledger"],
            "unmapped": [
                {"order": item["order"], "source": item["source"], "reason": item["reason"]}
                for item in result["unmapped"]
            ],
        },
    )
    return result


def verdict_lines(summary: dict) -> tuple[str, str, str]:
    prompt = summary.get("prompt") or {}
    post = summary.get("post_test") or {}
    diff = summary.get("diff") or {}
    completed = (
        prompt.get("stop_reason") == "end_turn" and not prompt.get("error")
    )
    passes = (
        bool(post.get("passed"))
        and bool(diff.get("test_file_unchanged"))
        and bool(diff.get("all_inside_scratch"))
    )
    transcript = summary.get("transcript") or {}
    counts = transcript.get("counts") or {}
    checks = transcript.get("checks") or {}
    lossless = (
        bool(counts.get("equal"))
        and bool(checks.get("content_reassembly"))
        and bool(checks.get("approval_order"))
    )
    return (
        f"task_completed={'yes' if completed else 'no'} "
        f"(stop_reason={prompt.get('stop_reason')}, error={prompt.get('error')})",
        f"check_passes_after={'yes' if passes else 'no'} "
        f"(post_test={post.get('returncode')}, test_file_unchanged="
        f"{diff.get('test_file_unchanged')})",
        f"transcript_lossless={'yes' if lossless else 'no'} "
        f"({counts.get('raw_entries')} raw = {counts.get('parsed_events')} events + "
        f"{counts.get('unmapped_entries')} unmapped; content_reassembly="
        f"{checks.get('content_reassembly')}; approval_order="
        f"{checks.get('approval_order')})",
    )


def main() -> int:
    args = parse_args()
    try:
        pre = preflight(args.binary)
    except (AssertionError, OSError) as exc:
        print(f"S0.5 FAIL: {exc}")
        return 1
    key = pre["key"]
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    out_dir = args.out / f"run-{stamp}-{os.getpid()}"
    out_dir.mkdir(parents=True, exist_ok=False)
    scratch = args.scratch or (args.out / f"scratch-{stamp}-{os.getpid()}")
    summary: dict = {
        "binary": str(args.binary),
        "model": args.model,
        "prompt": PROMPT,
        "started": utc_stamp(),
        "preexisting_processes": pre["preexisting_processes"],
        "daemon_running": False,
    }
    client: PolicyAcpClient | None = None
    try:
        freshness_info = freshness(Path.cwd())
        summary["freshness"] = freshness_info
        scratch_info = init_scratch_repo(scratch)
        summary["scratch"] = scratch_info
        pre_test = run_test(scratch)
        summary["pre_test"] = pre_test
        save_text(out_dir / "pre-test.log", pre_test["stdout"] + pre_test["stderr"])
        expect(not pre_test["passed"], "the planted bug did not fail before the session")
        config_path = write_opencode_config(out_dir, args.model)
        summary["opencode_config"] = str(config_path)
        env = build_env(out_dir, key)
        state: dict = {"permissions": []}
        started = time.monotonic()
        client = PolicyAcpClient(args.binary, env, out_dir)
        summary["initialize"] = initialize(client)
        session = session_new(client, scratch)
        summary["session"] = session
        prompt = run_prompt(
            client,
            session["session_id"],
            PROMPT,
            state,
            scratch,
            handle_server_request,
            args.timeout,
        )
        summary["prompt"] = prompt
        summary["permissions"] = state.get("permissions", [])
        summary["close"] = close_session(client, session["session_id"])
        summary["acp_exit_code"] = client.close()
        expect(summary["acp_exit_code"] == 0, f"ACP exited with {summary['acp_exit_code']}")
        cleanup = cleanup_new_processes(pre["preexisting_processes"])
        summary["processes"] = cleanup
        leftover = pids(cleanup["after"]) - pids(cleanup["before"])
        expect(not leftover, f"new OpenCode process remains: {sorted(leftover)}")
        post_test = run_test(scratch)
        summary["post_test"] = post_test
        save_text(out_dir / "post-test.log", post_test["stdout"] + post_test["stderr"])
        diff = repo_snapshot(
            scratch, scratch_info["initial_commit"], scratch_info["test_sha256"]
        )
        summary["diff"] = diff
        save_text(out_dir / "diff.patch", diff["diff"])
        save_text(out_dir / "changed-files.txt", "\n".join(diff["changed_files"]) + "\n")
        expect(diff["test_file_unchanged"], "the agent modified the test file")
        expect(diff["all_inside_scratch"], "diff contains a path outside the scratch repo")
        transcript = build_transcript(
            out_dir, out_dir / "trace.jsonl", session["session_id"], args.model
        )
        summary["transcript"] = {
            "counts": transcript["counts"],
            "checks": transcript["checks"],
            "event_counts": transcript["event_counts"],
        }
        summary["key_scan"] = scan_for_key([out_dir, scratch], key)
        expect(not summary["key_scan"], "key material found in artifacts")
        expect(transcript["counts"]["equal"], "transcript counts do not reconcile")
        expect(transcript["checks"]["content_reassembly"], "content chunks did not reassemble")
        expect(transcript["checks"]["approval_order"], "approvals are out of order")
        summary["elapsed_seconds"] = round(time.monotonic() - started, 2)
        summary["artifacts"] = str(out_dir)
        summary["verdict"] = "coding session measured; transcript parsed"
    except BaseException as exc:
        summary["error"] = f"{type(exc).__name__}: {exc}"
        summary["verdict"] = "incomplete: " + str(exc)
        if client is not None:
            try:
                summary["acp_exit_code"] = client.close()
            except OSError as close_exc:
                summary["close_error"] = str(close_exc)
        summary["permissions"] = summary.get("permissions", [])
        save_json(out_dir / "summary.json", summary)
        print(f"S0.5 FAIL: {exc}")
        print(f"artifacts: {out_dir}")
        return 1
    save_json(out_dir / "summary.json", summary)
    task_line, check_line, transcript_line = verdict_lines(summary)
    print("S0.5 PASS: coding session measured")
    print(f"  {task_line}")
    print(f"  {check_line}")
    print(f"  {transcript_line}")
    print(f"  permissions: {len(summary['permissions'])}")
    print(f"  changed files: {summary['diff']['changed_files']}")
    print(f"  artifacts: {out_dir}")
    print(f"  scratch: {scratch}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
