"""Read back the exported folder with Python only, no Hutch process involved."""

from __future__ import annotations

import json
from pathlib import Path

from settings_check_support import check, scan_tree


def verify_export(export_path: Path, app_data: Path, workspace: Path, sentinels: list[str]) -> dict:
    check(export_path.is_dir(), f"export folder exists: {export_path}")
    files = sorted(str(path.relative_to(export_path)) for path in export_path.rglob("*") if path.is_file())
    manifest = json.loads((export_path / "manifest.json").read_text(encoding="utf-8"))
    check(manifest.get("key_material_included") is False, "export manifest says key material is not included")
    check(sorted(manifest.get("files") or []) == files, "export manifest lists every exported file")
    readme = (export_path / "README.txt").read_text(encoding="utf-8")
    check("plain text and can be read without Hutch" in readme, "export README says it is readable without Hutch")
    check("Provider keys are NOT included" in readme, "export README states keys are not included")
    transcript_proof = verify_transcripts(export_path, app_data)
    verify_memory(export_path, app_data)
    verify_settings(export_path, app_data)
    provider = json.loads((export_path / "settings" / "providers" / "openrouter.json").read_text(encoding="utf-8"))
    check(provider["provider"]["auth"]["credential_ref"].startswith("keychain:"), "exported provider config carries only the keychain reference")
    for sentinel in sentinels:
        check(not scan_tree(export_path, sentinel), "no key material appears in the export")
    check(not any(path.name == "keep.txt" for path in export_path.rglob("*")), "workspace files are not packed into the export")
    return {
        "path": str(export_path),
        "file_count": len(files),
        "files": files,
        "counts": manifest.get("counts"),
        "transcripts": transcript_proof,
        "opened_by": "Python stdlib only; no Hutch process or library involved",
    }


def verify_transcripts(export_path: Path, app_data: Path) -> dict:
    source_events = app_data / "transcript" / "events.jsonl"
    if not source_events.exists():
        check((export_path / "transcripts" / "runs.md").exists(), "export has a runs.md even with no records")
        return {"records": 0, "runs": 0}
    source_lines = [line for line in source_events.read_text(encoding="utf-8").splitlines() if line.strip()]
    exported = export_path / "transcripts" / "events.jsonl"
    check(exported.exists(), "export carries raw transcript JSONL")
    exported_lines = [line for line in exported.read_text(encoding="utf-8").splitlines() if line.strip()]
    check(exported_lines == source_lines, "exported transcript JSONL equals the store")
    run_ids = set()
    for line in exported_lines:
        record = json.loads(line)
        if record.get("run_id"):
            run_ids.add(record["run_id"])
    runs_md = (export_path / "transcripts" / "runs.md").read_text(encoding="utf-8")
    check("## Run " in runs_md, "exported runs.md has readable run headings")
    for run_id in run_ids:
        check(f"## Run {run_id}" in runs_md, f"exported runs.md names run {run_id}")
    check(f"Records: {len(exported_lines)}" in runs_md, "exported runs.md states the record count")
    return {"records": len(exported_lines), "runs": len(run_ids)}


def verify_memory(export_path: Path, app_data: Path) -> None:
    for relative in ["memory/about-you.md", "memory/bots/research.md", "memory/bots/mail.md"]:
        source = app_data / relative
        if source.exists():
            check((export_path / relative).read_bytes() == source.read_bytes(), f"exported {relative} equals the store file")
    memory_readme = (export_path / "memory" / "README.txt").read_text(encoding="utf-8")
    check("shared_with:" in memory_readme and "readers:" in memory_readme, "exported memory README states grants and readers")
    check(
        "Private chats: Private chats keep cost only, no content." in memory_readme,
        "exported memory README states the private chat rule",
    )


def verify_settings(export_path: Path, app_data: Path) -> None:
    expected = [
        ("settings/bots/research.json", app_data / "bots" / "research.json"),
        ("settings/bots/mail.json", app_data / "bots" / "mail.json"),
        ("settings/policy.json", app_data / "policy" / "policy.json"),
        ("settings/router.json", app_data / "router.json"),
        ("settings/providers/openrouter.json", app_data / "providers" / "openrouter.json"),
        ("settings/desktop/onboarding.json", app_data / "desktop" / "onboarding.json"),
        ("settings/desktop/approvals-settings.json", app_data / "desktop" / "approvals-settings.json"),
    ]
    for relative, source in expected:
        if source.exists():
            check((export_path / relative).exists(), f"export carries plain {relative}")
            check(
                (export_path / relative).read_text(encoding="utf-8") == source.read_text(encoding="utf-8"),
                f"exported {relative} equals configuration",
            )
