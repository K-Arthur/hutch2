#!/usr/bin/env python3
"""Prove S2.7's first-run path against the real daemon, stores and keychain.

The desktop selftest drives the wizard: own key stored in an isolated OS
keychain service, a real S1.7 router test call, a workspace policy, the
minimum permission set, the practice approval through the real S1.6 queue and
S2.4 inbox, then a real ZeroClaw run through the configured provider.

The provider key is read from the existing spike keychain entry, passed to the
desktop only through its process environment, and never printed or written to
evidence. The practice keychain service is deleted in a finally block.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import time
from pathlib import Path

from channel_harness import DAEMON, base_evidence, build, evidence, fresh_dir
from onboarding_check_support import (
    FakeLocalServer,
    clear_service,
    kill_pids,
    of_type,
    provider_key,
    read_json,
    related_pids,
    run_detail,
    run_list,
    scan_for_key,
    selftest,
)

MODEL = "deepseek/deepseek-v4.1-flash-1214"
ASSERTIONS: list[dict] = []


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def assert_real_runs(app_data: Path, practice_app: Path, details: dict) -> None:
    runs = run_list(app_data)
    first = next(
        (
            run
            for run in runs
            if run.get("id") == details["first_run"]["run_id"]
            and run.get("backend") == "zeroclaw"
        ),
        None,
    )
    check(first is not None, "the first real run is in the main store")
    detail = run_detail(app_data, details["first_run"]["run_id"])
    check(detail["run"]["state"] == "completed", "the first run is completed in the store")
    check(detail["run"]["provider"] == "openrouter", "the first run records the chosen provider")
    check(detail["run"]["model"] == MODEL, "the first run records the chosen model")
    ended = of_type(detail["events"], "run.ended")
    check(len(ended) == 1, "the first run has one terminal event")
    content = ended[0].get("payload", {}).get("content", "")
    check(bool(content.strip()), "the first run stored an answer")

    practice_id = details["practice"]["run_id"]
    practice = run_detail(practice_app, practice_id)
    kinds = [event.get("type") for event in practice["events"]]
    for kind in (
        "run.started",
        "policy.decision",
        "approval.requested",
        "approval.decided",
        "tool.executed",
        "run.ended",
    ):
        check(kind in kinds, f"the practice store has {kind}")
    requested = of_type(practice["events"], "approval.requested")[0]
    decided = of_type(practice["events"], "approval.decided")[0]
    executed = of_type(practice["events"], "tool.executed")[0]
    check(
        requested.get("payload", {}).get("policy_reason") == "park_new_consequential_action",
        "the practice approval carries its policy reason",
    )
    check(
        decided.get("payload", {}).get("decision") == "approve_once",
        "the practice approval records approve_once",
    )
    receipt = executed.get("payload", {}).get("receipt", {})
    check(
        receipt.get("approval_id") == details["practice"]["approval_id"],
        "the practice execution receipt names the approval",
    )


def main() -> int:
    build()
    app_data = fresh_dir("hutch-s27-onboarding")
    workspace = fresh_dir("hutch-s27-workspace")
    service = f"hutch-s27-test-{os.getpid()}-{int(time.time() * 1000)}"
    key = provider_key()
    pids: list[int] = []
    payload = base_evidence()
    payload["scope"] = {
        "app_data": str(app_data),
        "workspace": str(workspace),
        "practice_app_data": str(app_data / "practice" / "daemon"),
        "keychain_service": service,
        "provider": "openrouter",
        "model": MODEL,
        "key_source": "existing OS keychain entry, passed only through the process environment",
    }
    try:
        report = selftest(
            "onboarding",
            app_data,
            {
                "HUTCH_SELFTEST_PROVIDER_KEY": key,
                "HUTCH_SELFTEST_PROVIDER": "openrouter",
                "HUTCH_SELFTEST_PROVIDER_MODEL": MODEL,
                "HUTCH_SELFTEST_WORKSPACE": str(workspace),
                "HUTCH_KEYCHAIN_SERVICE": service,
                "HUTCH_DEFAULT_WORKSPACE": str(workspace),
                "HUTCH_DAEMON_BIN": str(DAEMON),
                "HUTCH_ZEROCLAW_BIN": str(Path.home() / ".cargo" / "bin" / "zeroclaw"),
                "HUTCH_INITIAL_ROUTE": "#/onboarding",
            },
        )
        check(report.get("exit_code") == 0, "the onboarding selftest exited zero")
        check(report.get("passed") is True, "the onboarding selftest passed")
        details = report.get("details") or {}
        check(details.get("setup_state") == "complete", "the selftest reached complete setup")
        check(details.get("provider") == "openrouter", "the wizard connected OpenRouter")
        check(details.get("model") == MODEL, "the wizard used the chosen model")
        check(details.get("test_run_id"), "the wizard recorded a real test run")
        check(details.get("key_in_dom") is False, "the key never appears in the rendered DOM")
        check(
            (details.get("permissions") or {}).get("platform") == "linux",
            "the permissions surface reports Linux",
        )
        check(
            (details.get("permissions") or {}).get("tested_here") is True,
            "the Linux permission path is marked tested",
        )

        status = read_json(app_data / "desktop" / "onboarding.json")
        provider = read_json(app_data / "providers" / "openrouter.json")
        policy = read_json(app_data / "policy" / "policy.json")
        router = read_json(app_data / "router.json")
        check(status.get("completed_at") is not None, "onboarding.json records completion")
        check(
            provider.get("provider", {}).get("auth", {}).get("credential_ref")
            == f"keychain:{service}/openrouter",
            "the provider record carries only the keychain reference",
        )
        check(
            json.dumps(provider).find(key) < 0,
            "the provider record contains no key material",
        )
        check(
            policy.get("workspace") == str(workspace),
            "policy.json names the chosen workspace",
        )
        check(
            router.get("bots", {}).get("default", {}).get("model") == MODEL,
            "router.json names the chosen model",
        )

        assert_real_runs(app_data, app_data / "practice" / "daemon", details)
        practice_file = app_data / "practice" / "workspace" / "practice.txt"
        check(practice_file.exists(), "the approved practice action wrote its file")
        check(
            "Hutch practice approval" in practice_file.read_text(encoding="utf-8"),
            "the practice file is the practice action's output",
        )

        keychain_value = subprocess.check_output(
            ["secret-tool", "lookup", "service", service, "provider", "openrouter"],
            text=True,
            stderr=subprocess.DEVNULL,
        ).strip()
        check(keychain_value == key, "the key is present in the isolated OS keychain service")
        hits = scan_for_key(app_data, key)
        hits.extend(scan_for_key(workspace, key))
        check(not hits, f"no key material in app data or the workspace: {hits}")

        survivors = related_pids([str(app_data)])
        payload["survivors_before_cleanup"] = survivors
        check(not survivors, f"the app left no process running: {survivors}")
        payload["selftest"] = {
            "steps": report.get("steps"),
            "details": details,
        }
        payload["first_run"] = run_detail(app_data, details["first_run"]["run_id"])
        payload["practice"] = run_detail(
            app_data / "practice" / "daemon", details["practice"]["run_id"]
        )
        payload["onboarding"] = status
        payload["key_scan"] = "no provider key material in app data or the workspace"
        print(
            f"onboarding: {details['provider']} {details['model']} · "
            f"test {details['test_run_id']} · practice {details['practice']['run_id']} · "
            f"first run {details['first_run']['run_id']}"
        )

        skip_app = fresh_dir("hutch-s27-skip")
        skip_report = selftest(
            "onboarding-skip",
            skip_app,
            {
                "HUTCH_NO_DAEMON_SPAWN": "1",
                "HUTCH_INITIAL_ROUTE": "#/onboarding",
            },
        )
        check(skip_report.get("exit_code") == 0, "the skip selftest exited zero")
        check(skip_report.get("passed") is True, "the skip selftest passed")
        skip_details = skip_report.get("details") or {}
        check(skip_details.get("state") == "skipped", "the skip state is persisted")
        check(skip_details.get("connected") is False, "the skip state is not connected")
        check(
            "runs cannot start" in (skip_details.get("banner") or ""),
            "the skip banner says what cannot run",
        )
        check(
            not (skip_app / "providers").exists(),
            "the skip state wrote no provider configuration",
        )
        check(
            not (skip_app / "policy").exists(),
            "the skip state wrote no workspace policy",
        )
        payload["skip_selftest"] = {
            "steps": skip_report.get("steps"),
            "details": skip_details,
        }
        print("skip: persisted, visible and not connected")

        local_app = fresh_dir("hutch-s27-local")
        local_workspace = fresh_dir("hutch-s27-local-workspace")
        with FakeLocalServer():
            local_report = selftest(
                "onboarding-local",
                local_app,
                {
                    "HUTCH_NO_DAEMON_SPAWN": "1",
                    "HUTCH_INITIAL_ROUTE": "#/onboarding",
                    "HUTCH_DEFAULT_WORKSPACE": str(local_workspace),
                },
            )
        check(local_report.get("exit_code") == 0, "the local-path selftest exited zero")
        check(local_report.get("passed") is True, "the local-path selftest passed")
        local_details = local_report.get("details") or {}
        check(
            any(unit in (local_details.get("size") or "") for unit in ("MB", "GB")),
            "the local path states a download size",
        )
        check(
            (local_details.get("size") or "").split(" · ")[-1] in (local_details.get("download_label") or ""),
            "the download control repeats the stated size",
        )
        check(
            "Not available in this build" in (local_details.get("subscription") or ""),
            "the subscription path is honest about its state",
        )
        check(
            "Needs a daemon route" in (local_details.get("subscription") or ""),
            "the subscription path names the missing daemon route",
        )
        check(
            local_details.get("local_connected") is True,
            "the fixture local model connected through the router",
        )
        check(
            local_details.get("local_provider") == "ollama",
            "the local path recorded the Ollama provider",
        )
        check(
            local_details.get("local_model") == FakeLocalServer.MODEL,
            "the local path recorded the detected model",
        )
        local_provider = read_json(local_app / "providers" / "ollama.json")
        check(
            local_provider.get("provider", {}).get("auth", {}).get("method") == "none",
            "the local provider record carries no key",
        )
        check(
            "keychain:" not in json.dumps(local_provider),
            "the local provider record has no keychain reference",
        )
        payload["local_selftest"] = {
            "steps": local_report.get("steps"),
            "details": local_details,
            "fixture": "local Ollama-compatible fixture server; the size is read from the real Ollama registry",
        }
        print(f"local: {local_details.get('size')} stated before download; fixture local model connected")
    finally:
        pids.extend(related_pids([str(app_data)]))
        kill_pids(pids)
        clear_service(service)
        cleared = (
            subprocess.run(
                ["secret-tool", "lookup", "service", service, "provider", "openrouter"],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
            ).returncode
            != 0
        )
        ASSERTIONS.append(
            {"passed": cleared, "message": "the isolated keychain service was removed"}
        )
        payload["assertions"] = ASSERTIONS
        payload["cleanup_pids"] = sorted(set(pids))
        evidence("onboarding.json", payload)
    print(f"{len(ASSERTIONS)} assertions passed")
    print("ONBOARDING CHECKS PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"ONBOARDING CHECKS FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
