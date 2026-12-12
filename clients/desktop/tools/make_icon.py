#!/usr/bin/env python3
"""Write the placeholder Tauri window icon (128 x 128 RGBA PNG).

The real Hutch mark arrives with packaging. Tauri needs at least one PNG for
generate_context!, and a stdlib generator keeps the placeholder reproducible.
"""

from __future__ import annotations

import struct
import zlib
from pathlib import Path

SIZE = 128
GROUND = (9, 9, 11, 255)
MINT = (52, 211, 153, 255)
INK = (5, 46, 33, 255)


def pixels() -> list[bytearray]:
    rows = []
    centre = (SIZE - 1) / 2
    for y in range(SIZE):
        row = bytearray()
        for x in range(SIZE):
            distance = ((x - centre) ** 2 + (y - centre) ** 2) ** 0.5
            if distance <= 44:
                colour = MINT
                if 40 <= y <= 50 and 34 <= x <= 94:
                    colour = INK
                if 70 <= y <= 80 and 46 <= x <= 82:
                    colour = INK
            else:
                colour = GROUND
            row.extend(colour)
        rows.append(row)
    return rows


def chunk(kind: bytes, payload: bytes) -> bytes:
    return (
        struct.pack(">I", len(payload))
        + kind
        + payload
        + struct.pack(">I", zlib.crc32(kind + payload) & 0xFFFFFFFF)
    )


def main() -> int:
    header = struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0)
    raw = b"".join(b"\x00" + bytes(row) for row in pixels())
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )
    target = Path(__file__).resolve().parents[1] / "src-tauri" / "icons" / "icon.png"
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(png)
    print(f"wrote {target}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
