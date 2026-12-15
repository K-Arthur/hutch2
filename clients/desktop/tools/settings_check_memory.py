"""Memory-section store expectations and the two-phase settings selftest."""

from __future__ import annotations

import json
from pathlib import Path

from channel_harness import replay
from settings_check_export import verify_export
from settings_check_support import MODEL, check, selftest


def expected_memory(app_data: Path) -> dict:
    bots: dict[str, dict] = {}
    bots_dir = app_data / "bots"
    if bots_dir.exists():
        for path in sorted(bots_dir.glob("*.json")):
            value = json.loads(path.read_text(encoding="utf-8"))
            bot_id = value.get("id") or path.stem
            shared = ((value.get("memory") or {}).get("shared_with")) or []
            bots[bot_id] = {
                "bot_id": bot_id,
                "bot_name": value.get("name") or bot_id,
                "configured": True,
                "relative": f"memory/bots/{bot_id}.md",
                "exists": (app_data / "memory" / "bots" / f"{bot_id}.md").exists(),
                "shared_with": shared,
            }
    if "default" not in bots:
        bots["default"] = {
            "bot_id": "default",
            "bot_name": "Hutch",
            "configured": False,
            "relative": "memory/bots/default.md",
            "exists": (app_data / "memory" / "bots" / "default.md").exists(),
            "shared_with": [],
        }
    known = set(bots)
    result = []
    for bot_id in sorted(bots):
        bot = bots[bot_id]
        readers = [bot_id]
        for granted in bot["shared_with"]:
            if granted in known and granted not in readers:
                readers.append(granted)
        bot["readers"] = readers
        result.append(bot)
    about = app_data / "memory" / "about-you.md"
    return {
        "about_you": {"relative": "memory/about-you.md", "exists": about.exists()},
        "bots": result,
        "private_chat_rule": "Private chats keep cost only, no content.",
    }


def assert_memory_rendered(details: dict, app_data: Path) -> None:
    expected = expected_memory(app_data)
    dom = details.get("memory") or {}
    check(
        dom.get("about_you", {}).get("relative") == expected["about_you"]["relative"],
        "Memory renders the About You path from the store",
    )
    check(
        dom.get("about_you", {}).get("exists") == expected["about_you"]["exists"],
        "Memory About You presence matches the store",
    )
    check(
        dom.get("private_chat", {}).get("rule") == expected["private_chat_rule"],
        "Memory states the private chat cost-only rule",
    )
    dom_bots = dom.get("bots") or []
    check(len(dom_bots) == len(expected["bots"]), "Memory renders every assistant once")
    view_bots = details.get("view_memory", {}).get("bots") or []
    for item in expected["bots"]:
        rendered = next((bot for bot in dom_bots if bot.get("bot_id") == item["bot_id"]), None)
        check(rendered is not None, f"Memory renders assistant {item['bot_id']}")
        check(
            rendered["shared_with"] == item["shared_with"],
            f"Memory {item['bot_id']} shared_with matches the store grant by grant",
        )
        check(
            rendered["readers"] == item["readers"],
            f"Memory {item['bot_id']} readers match the store grant by grant",
        )
        check(rendered["exists"] == item["exists"], f"Memory {item['bot_id']} file presence matches the store")
        view_bot = next((bot for bot in view_bots if bot.get("bot_id") == item["bot_id"]), None)
        check(
            view_bot is not None and view_bot["shared_with"] == item["shared_with"],
            f"Memory view for {item['bot_id']} matches the store",
        )
    no_grant = next((bot for bot in dom_bots if bot["bot_id"] == "default"), None)
    check(
        no_grant is not None
        and no_grant["shared_with"] == []
        and no_grant["readers"] == ["default"],
        "Memory shows the no-grant default as readable only by itself",
    )


def settings_phase(app_data: Path, workspace: Path, export_root: Path, service: str) -> dict:
    (app_data / "transcript").mkdir(parents=True, exist_ok=True)
    if not (app_data / "transcript" / "events.jsonl").exists():
        replay(app_data)
    report = selftest(
        "settings",
        app_data,
        {
            "HUTCH_KEYCHAIN_SERVICE": service,
            "HUTCH_EXPORT_ROOT": str(export_root),
            "HUTCH_INITIAL_ROUTE": "#/settings",
            "HUTCH_DEFAULT_WORKSPACE": str(workspace),
        },
    )
    check(report.get("exit_code") == 0 and report.get("passed") is True, "the settings selftest passed")
    details = report.get("details") or {}
    assert_memory_rendered(details, app_data)
    export = details.get("export") or {}
    export_path = Path(export.get("path") or "")
    read_back = verify_export(export_path, app_data, workspace, ["s28-sentinel-secret"])
    return {"details": details, "export": read_back}
