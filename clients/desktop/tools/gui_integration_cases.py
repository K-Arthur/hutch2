"""Offline and live GUI integration cases for the desktop shell."""

from __future__ import annotations

import json
import time
from pathlib import Path

from channel_fixtures import write_policy, write_scripted_acp
from channel_harness import Serve, fresh_dir, survivors
from gui_integration_support import check, run_live, run_shell
from onboarding_check_support import FakeLocalServer, related_pids
from shell_harness import ROOT


def offline_cases() -> dict:
    """Prove the disconnected, error and Retry states without a daemon."""
    return {
        "disconnected": offline_disconnected(),
        "error": offline_error(),
        "retry": offline_retry(),
    }


def offline_disconnected() -> dict:
    """Render the GUI with no spawned daemon and assert the Retry banner."""
    disconnected_dir = fresh_dir("hutch-p3-disconnected")
    disconnected = run_shell(
        disconnected_dir,
        "daemon",
        "disconnected",
        {"HUTCH_NO_DAEMON_SPAWN": "1"},
    )
    check(disconnected.get("passed") is True, "GUI disconnected state renders offline")
    check(
        "connection banner shows disconnected with Retry" in " ".join(disconnected.get("steps") or []),
        "disconnected banner and Retry are shown",
    )
    return disconnected


def offline_error() -> dict:
    """Point the GUI at an unreachable daemon URL and assert the error state."""
    error_dir = fresh_dir("hutch-p3-error")
    error = run_shell(
        error_dir,
        "daemon",
        "error",
        {"HUTCH_DAEMON_URL": "http://127.0.0.1:1", "HUTCH_CHANNEL_TOKEN": "dummy"},
    )
    check(error.get("passed") is True, "GUI error state renders for an unreachable daemon URL")
    check(
        error.get("details", {}).get("connection") == "error",
        "error state reports connection=error",
    )
    return error


def offline_retry() -> dict:
    """Click Retry with no daemon and prove the shell starts and cleans it up."""
    retry_dir = fresh_dir("hutch-p3-retry")
    retry = run_shell(
        retry_dir,
        "retry-connect",
        None,
        {
            "HUTCH_NO_DAEMON_SPAWN": "1",
            "HUTCH_DAEMON_BIN": str(ROOT / "target" / "debug" / "hutch-daemon"),
            "HUTCH_INITIAL_ROUTE": "#/chat/main",
        },
        timeout=90,
    )
    check(retry.get("passed") is True, f"Retry connection through the GUI passed: {retry.get('steps')}")
    check(retry.get("details", {}).get("connection") == "connected", "Retry reached connected")
    time.sleep(0.5)
    check(not related_pids([str(retry_dir)]), "Retry-spawned daemon was stopped when the shell exited")
    return retry


def connected_case() -> dict:
    """Run every connected-surface GUI case against one live daemon and clean up."""
    app_data = fresh_dir("hutch-p3-live")
    workspace = fresh_dir("hutch-p3-workspace")
    write_policy(app_data, workspace)
    source = write_scripted_acp(fresh_dir("hutch-p3-source"))
    service = Serve(app_data, require_key=False, source=source)
    pids = service.pids()
    try:
        service.start_engine()
        service.wait_engine("running", timeout=60)
        connected = connected_shell_case(service, app_data)
        job = connected_job_case(service, app_data)
        run_id = job.get("details", {}).get("chat_id")
        check(bool(run_id), "job-chat returned a run id")
        content = completed_run_content(service, run_id)
        subs = connected_subscriptions_case(service, app_data)
        invalid = connected_invalid_key_case(service, app_data)
        local = connected_local_case(service, app_data)
        check_connected_files(app_data)
        return {
            "connected": connected.get("details"),
            "run_id": run_id,
            "run_content": content[:240],
            "subscriptions": subs.get("details"),
            "invalid_key": invalid.get("details"),
            "provider_connect": local.get("details"),
            "provider_file": str(app_data / "providers" / "ollama.json"),
        }
    finally:
        pids.extend(service.pids())
        service.shutdown()
        check(not survivors(pids), "no daemon or engine process was left running")


def connected_shell_case(service, app_data: Path) -> dict:
    """Assert the live connected shell hides the connection banner."""
    connected = run_live(service, app_data, "daemon", expect="running", timeout=90)
    check(connected.get("passed") is True, "GUI connected state renders with the live daemon")
    check(
        "connected state hides the connection banner" in " ".join(connected.get("steps") or []),
        "connected state hides the connection banner",
    )
    return connected


def connected_job_case(service, app_data: Path) -> dict:
    """Run one agent task through the GUI and assert it passed."""
    job = run_live(
        service,
        app_data,
        "job-chat",
        extra={"HUTCH_INITIAL_ROUTE": "#/chat/main"},
        timeout=180,
    )
    check(job.get("passed") is True, f"agent task through the GUI passed: {job.get('steps')}")
    return job


def completed_run_content(service, run_id: str) -> str:
    """Assert the daemon stored the GUI run as completed with real content."""
    detail = service.detail(run_id)
    ended = [event for event in detail.get("events", []) if event.get("type") == "run.ended"]
    content = (ended[0].get("payload", {}).get("content", "") if ended else "").strip()
    check(detail.get("run", {}).get("state") == "completed", "the GUI run completed in the daemon store")
    check(bool(content), "the GUI run returned real output from the daemon")
    return content


def connected_subscriptions_case(service, app_data: Path) -> dict:
    """Run the ChatGPT sign-in flow through Settings and assert cancellation."""
    subs = run_live(
        service,
        app_data,
        "subscriptions",
        extra={"HUTCH_INITIAL_ROUTE": "#/settings", "HUTCH_NO_BROWSER": "1"},
        timeout=90,
    )
    check(subs.get("passed") is True, f"provider login flow through Settings passed: {subs.get('steps')}")
    check(subs.get("details", {}).get("cancelled") == "cancelled", "the daemon sign-in attempt cancelled")
    return subs


def connected_invalid_key_case(service, app_data: Path) -> dict:
    """Submit an invalid provider key through Settings and assert no persistence."""
    invalid = run_live(
        service,
        app_data,
        "invalid-key",
        extra={"HUTCH_INITIAL_ROUTE": "#/settings", "HUTCH_CREDENTIAL_STORE": "file"},
        timeout=90,
    )
    check(invalid.get("passed") is True, f"invalid API key surfaced a real error: {invalid.get('steps')}")
    return invalid


def connected_local_case(service, app_data: Path) -> dict:
    """Connect a local Ollama fixture through onboarding and return the result."""
    local_ws = fresh_dir("hutch-p3-local-workspace")
    with FakeLocalServer():
        local = run_live(
            service,
            app_data,
            "onboarding-local-connect",
            extra={
                "HUTCH_INITIAL_ROUTE": "#/onboarding",
                "HUTCH_DEFAULT_WORKSPACE": str(local_ws),
                "HUTCH_CREDENTIAL_STORE": "file",
            },
            timeout=120,
        )
    check(local.get("passed") is True, f"local provider connect through onboarding passed: {local.get('steps')}")
    return local


def check_connected_files(app_data: Path) -> None:
    """Assert the local provider, marker and router files persisted correctly."""
    provider = json.loads((app_data / "providers" / "ollama.json").read_text(encoding="utf-8"))
    marker = json.loads((app_data / "desktop" / "onboarding.json").read_text(encoding="utf-8"))
    router = json.loads((app_data / "router.json").read_text(encoding="utf-8"))
    check(provider["provider"]["auth"]["method"] == "none", "local provider record stores no key")
    check(marker.get("provider") == "ollama" and marker.get("test_run_id"), "onboarding marker persisted the validated provider")
    check(router["bots"]["default"]["provider"] == "ollama", "router persisted the connected provider")
