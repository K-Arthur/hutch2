#!/usr/bin/env python3
"""Prove S2.8 settings and data controls against the real desktop shell and stores.

Covers: export everything read back with no app involved; the Memory section
matching the store grant by grant across two store states; the published
permission list against the policy engine truth and the W4 security page;
delete everything behind its confirmation clearing the named stores and keys
and starting clean; and provider key add/replace/test/remove through an
isolated OS keychain service and the real provider CLI.
"""

from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path

from channel_harness import base_evidence, build, evidence, fresh_dir
from settings_check_delete import delete_proof
from settings_check_keys import keys_proof
from settings_check_memory import settings_phase
from settings_check_permissions import permission_checks
from settings_check_support import (
    ASSERTIONS,
    check,
    clear_service,
    fresh_service,
    keychain_clear,
    leftover_processes,
    seed_settings_store,
    write_bot,
)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    root_dir = fresh_dir("hutch-s28-settings")
    workspace = fresh_dir("hutch-s28-workspace")
    app_data = root_dir / "app-data"
    app_data.mkdir(parents=True)
    service = fresh_service("hutch-s28-settings")
    payload = base_evidence()
    payload["scope"] = {
        "app_data": str(app_data),
        "workspace": str(workspace),
        "keychain_service": service,
        "key_source": "existing OS keychain entry passed only through the process environment for the provider keys proof",
        "export_read_back": "exported folder opened with Python stdlib only; no Hutch process or library",
    }
    try:
        seed_settings_store(app_data, workspace, service, "s28-sentinel-secret")
        phase_one = settings_phase(app_data, workspace, root_dir / "export-one", service)
        permission_w4 = permission_checks(phase_one["details"])
        print(
            f"phase one: {len(phase_one['details']['memory']['bots'])} memory grants match; "
            f"export {phase_one['export']['file_count']} files read back"
        )
        write_bot(app_data, "research", "Research", [], workspace)
        write_bot(app_data, "mail", "Mail", ["research"], workspace)
        (app_data / "memory" / "bots" / "research.md").write_text(
            "# Research memory\n\nSecond state after the grant change.\n", encoding="utf-8"
        )
        phase_two = settings_phase(app_data, workspace, root_dir / "export-two", service)
        check(phase_one["details"]["memory"] != phase_two["details"]["memory"], "the Memory section changed when the store grants changed")
        research_two = next(bot for bot in phase_two["details"]["memory"]["bots"] if bot["bot_id"] == "research")
        mail_two = next(bot for bot in phase_two["details"]["memory"]["bots"] if bot["bot_id"] == "mail")
        check(research_two["shared_with"] == [] and research_two["readers"] == ["research"], "the removed grant is reflected grant by grant")
        check(mail_two["shared_with"] == ["research"] and mail_two["readers"] == ["mail", "research"], "the new grant is reflected grant by grant")
        print("phase two: Memory section matches the changed store grant by grant")
        delete = delete_proof(root_dir / "delete", workspace)
        print("delete: named stores empty, keys gone, unrelated key kept, app starts clean")
        keys = keys_proof(root_dir / "keys", workspace)
        print("keys: add, test, failed replace, valid replace and remove proven through the keychain")
        pids = leftover_processes([app_data, root_dir / "delete" / "app-data", root_dir / "keys" / "keys-app-data"])
        check(not pids, f"no shell or daemon process is left running: {pids}")
        payload["phases"] = {"one": phase_one, "two": phase_two}
        payload["memory_grant_check"] = {
            "phase_one": phase_one["details"]["memory"],
            "phase_two": phase_two["details"]["memory"],
            "no_grant_default": "default renders shared_with [] and readers [default]",
        }
        payload["permissions"] = {**permission_w4, "rendered": phase_one["details"]["permissions"]}
        payload["export_read_back"] = {
            "phase_one": phase_one["export"],
            "phase_two": phase_two["export"],
        }
        payload["delete_everything"] = delete
        payload["provider_keys"] = keys
        payload["survivors"] = pids
    finally:
        clear_service(service)
        keychain_clear(service, "openrouter", "default")
        payload["assertions"] = ASSERTIONS
        evidence("settings.json", payload)
    print(f"{len(ASSERTIONS)} assertions passed")
    print("SETTINGS CHECKS PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"SETTINGS CHECKS FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
