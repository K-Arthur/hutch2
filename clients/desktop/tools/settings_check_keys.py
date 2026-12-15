"""Provider key add/replace/test/remove proof through an isolated keychain."""

from __future__ import annotations

import json
from pathlib import Path

from onboarding_check_support import provider_key
from settings_check_support import (
    MODEL,
    check,
    clear_service,
    fresh_service,
    keychain_clear,
    keychain_lookup,
    scan_tree,
    selftest,
)


def keys_proof(root_dir: Path, workspace: Path) -> dict:
    app_data = root_dir / "keys-app-data"
    app_data.mkdir(parents=True, exist_ok=True)
    service = fresh_service("hutch-s28-keys")
    key = provider_key()
    report = selftest(
        "settings-keys",
        app_data,
        {
            "HUTCH_KEYCHAIN_SERVICE": service,
            "HUTCH_DEFAULT_WORKSPACE": str(workspace),
            "HUTCH_SELFTEST_PROVIDER_KEY": key,
            "HUTCH_SELFTEST_PROVIDER": "openrouter",
            "HUTCH_SELFTEST_PROVIDER_MODEL": MODEL,
            "HUTCH_INITIAL_ROUTE": "#/settings",
        },
        timeout=420,
    )
    try:
        check(report.get("exit_code") == 0 and report.get("passed") is True, "the provider keys selftest passed")
        details = report.get("details") or {}
        check(details.get("initial", {}).get("key_present") is False, "fresh keychain reports no key")
        check(details.get("added", {}).get("snapshot", {}).get("status") == "connected", "add key connected with a real test call")
        check(
            details.get("added", {}).get("key_ref") == f"keychain:{service}/openrouter",
            "the provider record carries the keychain reference",
        )
        check(bool(details.get("added", {}).get("test_run_id")), "add key recorded a real test run")
        check("succeeded" in details.get("test_call", ""), "the standalone test call succeeded")
        check(
            details.get("invalid_replace", {}).get("snapshot", {}).get("status") != "connected",
            "an invalid replacement key was not shown connected",
        )
        check(
            "failed" in details.get("invalid_replace", {}).get("notice", "").lower(),
            "an invalid replacement key reported failure",
        )
        check(details.get("replaced", {}).get("snapshot", {}).get("status") == "connected", "valid replace connected again")
        check(details.get("removed", {}).get("snapshot", {}).get("status") == "no_key", "removed provider key shows no key")
        check(details.get("key_in_dom") is False, "no key material appeared in the DOM")
        check(not keychain_lookup(service, "openrouter"), "removed key is gone from the keychain")
        check(not (app_data / "providers" / "openrouter.json").exists(), "remove key deleted the provider configuration")
        hits = scan_tree(app_data, key)
        check(not hits, f"no key material appears in app files: {hits}")
        report_text = json.dumps(report)
        check(key not in report_text, "no key material appears in the selftest report")
        return {
            "provider": details.get("provider"),
            "keychain_service": service,
            "key_ref": details.get("added", {}).get("key_ref"),
            "test_run_id": details.get("added", {}).get("test_run_id"),
            "test_call": details.get("test_call"),
            "invalid_replace_status": details.get("invalid_replace", {}).get("snapshot", {}).get("status"),
            "replaced_status": details.get("replaced", {}).get("snapshot", {}).get("status"),
            "removed_status": details.get("removed", {}).get("snapshot", {}).get("status"),
            "key_in_dom": False,
            "key_in_app_files": False,
            "key_in_report": False,
        }
    finally:
        clear_service(service)
        keychain_clear(service, "openrouter", "default")
