"""Connect-side and desktop-render checks for the Phase 3 smoke.

Split out of `creator_phase3_smoke.py` to keep each script small. Both functions
take the port of a running daemon and return `{check name: bool}` maps.
"""

from __future__ import annotations

import json
import shutil
import subprocess

from voice_smoke_lib import ROOT, TOKEN, http_json


def exercise_connect_contract(port: int, plan_id: str, item_id: str) -> dict:
    checks: dict[str, bool] = {}
    base = f"/v1/studio/plans/{plan_id}/items"
    status, pre, _ = http_json(port, "GET", f"{base}/{item_id}/preflight")
    if status != 200:
        raise RuntimeError(f"preflight failed: {status} {pre}")
    ids = {check["id"] for check in pre["checks"]}
    summary = pre["summary"]
    if not {"duration", "aspect", "loudness"} <= ids:
        raise RuntimeError(f"preflight is missing core checks: {sorted(ids)}")
    if sum(summary.values()) != len(pre["checks"]):
        raise RuntimeError(f"preflight summary does not add up: {summary} vs {len(pre['checks'])}")
    checks["preflight_core_checks"] = True

    by_platform = {}
    for platform in ("instagram_reel", "tiktok_video"):
        status, added, _ = http_json(
            port, "POST", f"/v1/studio/plans/{plan_id}/items",
            {"platform": platform, "publish_mode": "dry_run", "copy": {"title": f"{platform} smoke", "description": "smoke"}},
        )
        if status != 201:
            raise RuntimeError(f"{platform} add failed: {status} {added}")
        status, report, _ = http_json(port, "GET", f"{base}/{added['item_id']}/preflight")
        if status != 200:
            raise RuntimeError(f"{platform} preflight failed: {status} {report}")
        by_platform[platform] = {check["id"] for check in report["checks"]}
    checks["preflight_instagram_checks_staging"] = "staging" in by_platform["instagram_reel"]
    checks["preflight_tiktok_checks_delivery"] = bool({"codec", "creator_info"} & by_platform["tiktok_video"])
    if not all(checks.values()):
        raise RuntimeError(f"platform pre-flight checks wrong: {by_platform}")

    status, settings, _ = http_json(port, "GET", "/v1/studio/settings")
    if status != 200 or settings.get("tiktok_inbox_default") is not True:
        raise RuntimeError(f"TikTok inbox draft must default to on: {status} {settings}")
    checks["tiktok_inbox_default_on"] = True
    status, flipped, _ = http_json(port, "PUT", "/v1/studio/settings", {"tiktok_inbox_default": False})
    if status != 200 or flipped.get("tiktok_inbox_default") is not False:
        raise RuntimeError(f"settings write failed: {status} {flipped}")
    http_json(port, "PUT", "/v1/studio/settings", {"tiktok_inbox_default": True})
    checks["settings_round_trip"] = True

    status, apps, _ = http_json(port, "GET", "/v1/studio/oauth/apps")
    platforms = sorted(app["platform"] for app in apps.get("apps", [])) if status == 200 else []
    if platforms != ["instagram", "tiktok", "youtube"] or any(app["configured"] for app in apps["apps"]):
        raise RuntimeError(f"oauth app list wrong for a fresh install: {status} {apps}")
    checks["oauth_apps_listed_unconfigured"] = True

    status, staging, _ = http_json(port, "GET", "/v1/studio/staging")
    if status != 200 or staging.get("configured") or staging.get("tier") != "export":
        raise RuntimeError(f"staging must start as the export bundle tier: {status} {staging}")
    if any(key in staging for key in ("secret_access_key", "access_key_id")):
        raise RuntimeError("staging view leaked key material")
    checks["staging_defaults_to_export_bundle"] = True
    return checks


def render_desktop_screens(port: int, plan_id: str, item_id: str) -> dict:
    script = ROOT / "scripts" / "creator_phase3_ui_smoke.mjs"
    node = shutil.which("node")
    if not node:
        raise RuntimeError("node is not installed; cannot render the desktop screens")
    result = subprocess.run(
        [node, str(script), str(port), TOKEN, plan_id, item_id],
        capture_output=True, text=True, timeout=60,
    )
    if result.returncode != 0:
        raise RuntimeError(f"desktop screen smoke crashed: {(result.stderr or result.stdout)[-800:]}")
    report = json.loads(result.stdout.strip().splitlines()[-1])
    if report["failed"]:
        raise RuntimeError(f"desktop screens failed checks: {report['failed']} {report['checks']}")
    return {f"desktop_{name}": ok for name, ok in report["checks"].items() if isinstance(ok, bool)}
