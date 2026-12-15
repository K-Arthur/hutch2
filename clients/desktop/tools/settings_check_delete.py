"""Delete-everything proof against a seeded store, keys and a fresh launch."""

from __future__ import annotations

from pathlib import Path

from channel_harness import ROOT, replay
from settings_check_support import (
    check,
    clear_service,
    fresh_service,
    keychain_clear,
    keychain_lookup,
    keychain_store,
    seed_settings_store,
    selftest,
)


def delete_proof(root_dir: Path, workspace: Path) -> dict:
    app_data = root_dir / "app-data"
    app_data.mkdir(parents=True, exist_ok=True)
    service = fresh_service("hutch-s28-delete")
    unrelated_service = fresh_service("hutch-s28-unrelated")
    sentinel = "s28-delete-sentinel"
    unrelated = "s28-unrelated-value"
    seed_settings_store(app_data, workspace, service, sentinel)
    (app_data / "transcript").mkdir(parents=True, exist_ok=True)
    replay(app_data)
    seed_runtime_noise(app_data, workspace, root_dir)
    keychain_store(unrelated_service, "openrouter", unrelated)
    try:
        report = selftest(
            "settings-delete",
            app_data,
            {
                "HUTCH_KEYCHAIN_SERVICE": service,
                "HUTCH_INITIAL_ROUTE": "#/settings",
                "HUTCH_DEFAULT_WORKSPACE": str(workspace),
            },
        )
        check(report.get("exit_code") == 0 and report.get("passed") is True, "the delete-everything selftest passed")
        details = report.get("details") or {}
        check("DELETE EVERYTHING" in details.get("wrong_error", ""), "delete everything refused a wrong confirmation")
        check(details.get("refused_intact") is True, "wrong confirmation left the stores intact")
        check(details.get("deleted", {}).get("after_about_exists") is False, "About You is gone after delete")
        verify_post_delete(app_data, workspace, root_dir, service, unrelated_service, unrelated)
        clean = selftest(
            "settings-clean",
            app_data,
            {
                "HUTCH_KEYCHAIN_SERVICE": service,
                "HUTCH_INITIAL_ROUTE": "#/settings",
                "HUTCH_DEFAULT_WORKSPACE": str(workspace),
            },
        )
        check(clean.get("exit_code") == 0 and clean.get("passed") is True, "the app starts clean after delete")
        clean_details = clean.get("details") or {}
        check(clean_details.get("onboarding") == "new", "the fresh app starts with setup new")
        check(
            clean_details.get("memory", {}).get("about_you", {}).get("exists") is False,
            "fresh settings show no memory",
        )
        check(
            "delete_everything" not in (ROOT / "daemon" / "src" / "channel" / "routes.rs").read_text(encoding="utf-8"),
            "delete everything is not a daemon channel route",
        )
        return {
            "service": service,
            "wrong_confirmation": details.get("wrong_error"),
            "deleted": details.get("deleted"),
            "app_data_remaining": [],
            "workspace_preserved": (workspace / "keep.txt").exists(),
            "external_export_preserved": (root_dir / "export-outside" / "keep.txt").exists(),
            "keys_removed": True,
            "unrelated_keychain_preserved": True,
            "fresh_start": clean_details,
            "not_reachable_by_bot": "Tauri command commands_settings::delete_everything only; no /v1 route; wrong confirmation refused",
        }
    finally:
        clear_service(service)
        keychain_clear(service, "openrouter", "default")
        keychain_clear(unrelated_service, "openrouter")
        clear_service(unrelated_service)


def seed_runtime_noise(app_data: Path, workspace: Path, root_dir: Path) -> None:
    (app_data / "state").mkdir(parents=True, exist_ok=True)
    (app_data / "state" / "supervisor.json").write_text('{"pid":0}\n', encoding="utf-8")
    (app_data / "logs").mkdir(parents=True, exist_ok=True)
    (app_data / "logs" / "zeroclaw.log").write_text("log line\n", encoding="utf-8")
    (app_data / "practice").mkdir(parents=True, exist_ok=True)
    (app_data / "practice" / "note.txt").write_text("practice\n", encoding="utf-8")
    (app_data / "zeroclaw").mkdir(parents=True, exist_ok=True)
    (app_data / "zeroclaw" / "config.json").write_text("{}\n", encoding="utf-8")
    (app_data / "bin").mkdir(parents=True, exist_ok=True)
    (app_data / "bin" / "tool").write_text("binary\n", encoding="utf-8")
    (app_data / "installed.json").write_text("{}\n", encoding="utf-8")
    marker = workspace / "keep.txt"
    marker.parent.mkdir(parents=True, exist_ok=True)
    marker.write_text("workspace stays\n", encoding="utf-8")
    external = root_dir / "export-outside"
    external.mkdir(parents=True, exist_ok=True)
    (external / "keep.txt").write_text("export stays\n", encoding="utf-8")


def verify_post_delete(
    app_data: Path,
    workspace: Path,
    root_dir: Path,
    service: str,
    unrelated_service: str,
    unrelated: str,
) -> None:
    check(
        not keychain_lookup(service, "openrouter")
        and not keychain_lookup(service, "openrouter", "default"),
        "delete removed the provider and bot keys from the keychain",
    )
    check(
        keychain_lookup(unrelated_service, "openrouter") == unrelated,
        "delete left an unrelated keychain entry untouched",
    )
    remaining = sorted(path.name for path in app_data.iterdir()) if app_data.exists() else []
    check(remaining == [], f"the Hutch app-data folder is empty after delete (found {remaining})")
    for name in [
        "transcript",
        "memory",
        "bots",
        "providers",
        "router.json",
        "policy",
        "desktop",
        "state",
        "logs",
        "practice",
        "zeroclaw",
        "installed.json",
        "bin",
    ]:
        check(not (app_data / name).exists(), f"delete removed {name}")
    marker = workspace / "keep.txt"
    check(
        marker.exists() and marker.read_text(encoding="utf-8") == "workspace stays\n",
        "delete left workspace files untouched",
    )
    check((root_dir / "export-outside" / "keep.txt").exists(), "delete left exports outside app-data untouched")
