#!/usr/bin/env python3
"""Place each built phone screenshot beside its 03 Phone companion frame."""

from pathlib import Path
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1]
FRAMES = ROOT / "design" / "frames"
BUILT = ROOT / "design" / "evidence" / "build"
OUT = ROOT / "design" / "evidence" / "compare"
OUT.mkdir(parents=True, exist_ok=True)

PAIRS = [
    ("11-welcome", "built-11-welcome"),
    ("11b-pair", "built-11b-pair"),
    ("12-confirm-face", "built-12-confirm-face"),
    ("14-all-set", "built-14-all-set"),
    ("02-approval", "built-02-approval"),
    ("03-confirm", "built-03-confirm"),
    ("15-chat", "built-15-chat"),
    ("06-tasks", "built-06-tasks"),
    ("07-job-chat", "built-07-job-running"),
    ("07-job-chat", "built-07-job-needs-you"),
    ("16-assistants", "built-16-assistants"),
    ("09-computer", "built-09-computer"),
    ("18-settings", "built-18-settings"),
]

BG = (9, 9, 11)
FG = (237, 237, 240)
DIM = (163, 163, 174)


def compose(frame_name: str, built_name: str) -> None:
    frame = Image.open(FRAMES / f"{frame_name}.png").convert("RGB")
    built = Image.open(BUILT / f"{built_name}.png").convert("RGB")
    width = frame.width + built.width + 24
    height = max(frame.height, built.height) + 44
    canvas = Image.new("RGB", (width, height), BG)
    draw = ImageDraw.Draw(canvas)
    draw.text((8, 12), f"Figma 03 Phone companion / {frame_name}", fill=DIM)
    draw.text((frame.width + 16, 12), f"Built / {built_name}", fill=FG)
    canvas.paste(frame, (0, 40))
    canvas.paste(built, (frame.width + 24, 40))
    draw.line([(frame.width + 12, 40), (frame.width + 12, height)], fill=(40, 40, 46), width=1)
    canvas.save(OUT / f"{built_name}.png")


def main() -> None:
    count = 0
    for frame, built in PAIRS:
        if not (BUILT / f"{built}.png").exists():
            print(f"skip {built}: no built capture yet")
            continue
        compose(frame, built)
        count += 1
    print(f"composed {count} comparisons in {OUT}")


if __name__ == "__main__":
    main()
