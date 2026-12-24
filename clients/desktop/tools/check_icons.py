#!/usr/bin/env python3
"""Check that the desktop bundle's icon list is one a bundler accepts.

`tauri.conf.json` names the icons the Linux, macOS and Windows bundlers use. A
list with one small PNG builds a window but cannot make a macOS or Windows
bundle, and a blurry or non-square icon ships without any build error. This reads
the list and the files, with the standard library only, and fails with every
problem it finds:

- the list names the five files the bundlers need (32x32, 128x128, 128x128@2x,
  icon.icns, icon.ico), and `icons/icon.png`, which the window uses. Tauri embeds
  the *first* `.png` in the list as the window icon, so `icons/icon.png` must come
  before the small ones, or the window gets a 32 pixel icon;
- each file exists, and is what its name says: PNGs are RGBA at the size in the
  name (256 for @2x, 512 for icon.png), the .ico holds a 256x256 image, the .icns
  starts with its magic and says how long it is;
- the SVG the set was made from sits next to it, so it can be remade (the
  desktop README says how).
"""

from __future__ import annotations

import json
import struct
import sys
from pathlib import Path

TAURI = Path(__file__).resolve().parents[1] / "src-tauri"
PNG_SIZES = {
    "icons/32x32.png": 32,
    "icons/128x128.png": 128,
    "icons/128x128@2x.png": 256,
    "icons/icon.png": 512,
}
REQUIRED = [*PNG_SIZES, "icons/icon.icns", "icons/icon.ico"]
PNG_MAGIC = b"\x89PNG\r\n\x1a\n"
RGBA = 6


def png_problems(path: Path, size: int) -> list[str]:
    data = path.read_bytes()
    if len(data) < 26 or data[:8] != PNG_MAGIC or data[12:16] != b"IHDR":
        return [f"{path.name}: not a PNG"]
    width, height = struct.unpack(">II", data[16:24])
    depth, color = data[24], data[25]
    problems = []
    if depth != 8:
        problems.append(f"{path.name}: must be 8 bits per channel, is {depth}")
    if (width, height) != (size, size):
        problems.append(f"{path.name}: is {width}x{height}, must be {size}x{size}")
    if color != RGBA:
        problems.append(f"{path.name}: must be RGBA (color type 6), is {color}")
    return problems


def ico_problems(path: Path) -> list[str]:
    data = path.read_bytes()
    if len(data) < 6:
        return [f"{path.name}: too short to be an .ico"]
    reserved, kind, count = struct.unpack("<HHH", data[:6])
    if (reserved, kind) != (0, 1) or count == 0 or len(data) < 6 + 16 * count:
        return [f"{path.name}: not an .ico with images"]
    widths = [data[6 + 16 * i] or 256 for i in range(count)]
    if 256 not in widths:
        return [f"{path.name}: has no 256x256 image (sizes {sorted(widths)})"]
    return []


def icns_problems(path: Path) -> list[str]:
    data = path.read_bytes()
    if data[:4] != b"icns" or len(data) < 8:
        return [f"{path.name}: not an .icns"]
    if struct.unpack(">I", data[4:8])[0] != len(data):
        return [f"{path.name}: its length field does not match the file"]
    return []


def main() -> int:
    config = json.loads((TAURI / "tauri.conf.json").read_text())
    listed = config.get("bundle", {}).get("icon", [])
    problems = [f"tauri.conf.json bundle.icon does not list {name}" for name in REQUIRED if name not in listed]
    first_png = next((name for name in listed if name.endswith(".png")), None)
    if first_png != "icons/icon.png":
        problems.append(
            f"the first .png in bundle.icon is {first_png}, and Tauri uses it as the window "
            "icon: put icons/icon.png first"
        )
    for name in listed:
        if not (TAURI / name).is_file():
            problems.append(f"bundle.icon names {name}, which does not exist")
    for name, size in PNG_SIZES.items():
        if (TAURI / name).is_file():
            problems += png_problems(TAURI / name, size)
    for name, check in (("icons/icon.ico", ico_problems), ("icons/icon.icns", icns_problems)):
        if (TAURI / name).is_file():
            problems += check(TAURI / name)
    if not (TAURI / "icons" / "icon-source.svg").is_file():
        problems.append("icons/icon-source.svg (what the set was made from) is missing")
    for problem in problems:
        print(f"icons: {problem}")
    if problems:
        return 1
    print("ICON CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
