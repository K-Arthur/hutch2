#!/usr/bin/env python3
"""Stage the programs the desktop installer carries beside the app.

The Tauri bundler copies each `externalBin` from
`clients/desktop/src-tauri/binaries/<name>-<target-triple>[.exe]` into the
installer and places it next to `hutch-desktop`, where the app already looks
for its helpers. This script fills that folder:

- builds `hutch-daemon`, `hutch-tui` and `hutch-practice-acp` in release mode;
- downloads the pinned ZeroClaw release archive for the target into
  `binaries/engine/` (bundled as a resource, copied byte for byte), checks the
  archive's SHA-256 and the engine's size and SHA-256 against the pins in
  `daemon/src/supervisor/release.rs` (the same trust anchor the daemon uses).
  The daemon unpacks it on first launch, after checking it again.

Nothing is trusted from the network: a hash or size mismatch stops the script.

Usage: python3 scripts/release/stage_sidecars.py [--target TRIPLE] [--skip-build]
"""

from __future__ import annotations

import argparse
import hashlib
import io
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RELEASE_RS = ROOT / "daemon" / "src" / "supervisor" / "release.rs"
OUT = ROOT / "clients" / "desktop" / "src-tauri" / "binaries"
PROGRAMS = [
    ("hutch-daemon", ["-p", "hutch-daemon", "--bin", "hutch-daemon"]),
    ("hutch-tui", ["-p", "hutch-tui", "--bin", "hutch-tui"]),
    ("hutch-practice-acp", ["-p", "hutch-desktop", "--bin", "hutch-practice-acp"]),
]


def host_triple() -> str:
    output = subprocess.run(
        ["rustc", "-vV"], check=True, capture_output=True, text=True
    ).stdout
    for line in output.splitlines():
        if line.startswith("host: "):
            return line.split(": ", 1)[1].strip()
    raise SystemExit("rustc -vV did not report a host triple")


def release_pins() -> tuple[str, dict[str, dict[str, str]]]:
    """Read RELEASE_BASE and every ReleaseAsset from release.rs."""
    text = RELEASE_RS.read_text(encoding="utf-8")
    base = re.search(r'RELEASE_BASE: &str =\s*"([^"]+)"', text)
    if not base:
        raise SystemExit(f"no RELEASE_BASE in {RELEASE_RS}")
    assets: dict[str, dict[str, str]] = {}
    for block in re.findall(r"ReleaseAsset \{(.*?)\}", text, flags=re.S):
        fields = dict(re.findall(r'(\w+): "?([^",\n]+)"?,', block))
        if re.fullmatch(r"[0-9a-f]{64}", fields.get("sha256", "")):
            fields["size"] = fields["size"].replace("_", "")
            assets[fields["target"]] = fields
    if not assets:
        raise SystemExit(f"no ReleaseAsset entries in {RELEASE_RS}")
    return base.group(1), assets


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def exe(name: str, target: str) -> str:
    return f"{name}.exe" if "windows" in target else name


def fetch_engine(target: str, work: Path) -> Path:
    base, assets = release_pins()
    asset = assets.get(target)
    if asset is None:
        raise SystemExit(
            f"ZeroClaw publishes no pinned release for {target}; known: {', '.join(sorted(assets))}"
        )
    archive_path = work / asset["archive"]
    url = base + asset["archive"]
    subprocess.run(
        [
            "curl",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--output",
            str(archive_path),
            url,
        ],
        check=True,
    )
    archive = archive_path.read_bytes()
    if sha256(archive) != asset["archive_sha256"]:
        raise SystemExit(f"{asset['archive']}: archive SHA-256 does not match the pin")
    binary = extract(archive, asset["archive"], asset["binary"])
    if len(binary) != int(asset["size"]):
        raise SystemExit(
            f"{asset['binary']}: size {len(binary)} does not match the pinned {asset['size']}"
        )
    if sha256(binary) != asset["sha256"]:
        raise SystemExit(f"{asset['binary']}: SHA-256 does not match the pin")
    # The engine ships as ZeroClaw's own release archive, as a resource:
    # the AppImage builder rewrites every ELF file it bundles (patchelf),
    # which would break the pinned size and hash. The daemon checks the
    # archive and the engine inside it again before installing.
    engine_dir = OUT / "engine"
    shutil.rmtree(engine_dir, ignore_errors=True)
    engine_dir.mkdir(parents=True)
    staged = engine_dir / asset["archive"]
    staged.write_bytes(archive)
    return staged


def extract(archive: bytes, name: str, binary: str) -> bytes:
    """Return the one member whose file name is `binary`, refusing anything else."""
    if name.endswith(".zip"):
        with zipfile.ZipFile(io.BytesIO(archive)) as handle:
            members = [m for m in handle.namelist() if Path(m).name == binary]
            if len(members) != 1:
                raise SystemExit(f"{name}: expected one {binary}, found {members}")
            return handle.read(members[0])
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as handle:
        members = [
            m for m in handle.getmembers() if m.isfile() and Path(m.name).name == binary
        ]
        if len(members) != 1:
            raise SystemExit(f"{name}: expected one {binary}, found {[m.name for m in members]}")
        extracted = handle.extractfile(members[0])
        if extracted is None:
            raise SystemExit(f"{name}: cannot read {binary}")
        return extracted.read()


def build_programs(target: str, host: str) -> list[Path]:
    args = ["cargo", "build", "--release", "--locked"]
    if target != host:
        args += ["--target", target]
    staged = []
    for name, selector in PROGRAMS:
        subprocess.run(args + selector, check=True, cwd=ROOT)
        folder = ROOT / "target" / (target if target != host else "") / "release"
        source = folder / exe(name, target)
        destination = OUT / exe(f"{name}-{target}", target)
        shutil.copy2(source, destination)
        staged.append(destination)
    return staged


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--target", help="Rust target triple (default: this machine)")
    parser.add_argument(
        "--skip-build",
        action="store_true",
        help="only fetch and check the engine (the Hutch programs are already staged)",
    )
    options = parser.parse_args()
    host = host_triple()
    target = options.target or host
    OUT.mkdir(parents=True, exist_ok=True)
    staged = [] if options.skip_build else build_programs(target, host)
    with tempfile.TemporaryDirectory(prefix="hutch-engine-") as work:
        staged.append(fetch_engine(target, Path(work)))
    for path in staged:
        print(f"staged {path.relative_to(ROOT)} ({path.stat().st_size:,} bytes)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
