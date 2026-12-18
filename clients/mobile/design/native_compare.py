#!/usr/bin/env python3
"""Compose S3.6 Android surface captures beside their Figma references."""

from __future__ import annotations

from pathlib import Path
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1]
FRAMES = ROOT / "design" / "frames"
LIVE = ROOT / "design" / "evidence" / "live"
OUT = ROOT / "design" / "evidence" / "compare"
OUT.mkdir(parents=True, exist_ok=True)

BG = (9, 9, 11)
FG = (237, 237, 240)
DIM = (163, 163, 174)
WIDGET_BOX = (71, 981, 1011, 1471)
PHONE_WIDTH = 390


def load(path: Path) -> Image.Image:
    """Open one image as RGB."""
    return Image.open(path).convert("RGB")


def fit_phone(image: Image.Image) -> Image.Image:
    """Scale a screenshot to the 390 pixel phone width."""
    height = round(image.height * PHONE_WIDTH / image.width)
    return image.resize((PHONE_WIDTH, height), Image.Resampling.LANCZOS)


def compose(
    frame_name: str,
    built_image: Image.Image,
    built_label: str,
    out_name: str,
    frame_caption: str,
) -> None:
    """Place a built surface beside its Figma frame."""
    frame = load(FRAMES / f"{frame_name}.png")
    width = frame.width + built_image.width + 24
    height = max(frame.height, built_image.height) + 48
    canvas = Image.new("RGB", (width, height), BG)
    draw = ImageDraw.Draw(canvas)
    draw.text((8, 12), frame_caption, fill=DIM)
    draw.text((frame.width + 24, 12), built_label, fill=FG)
    canvas.paste(frame, (0, 40))
    canvas.paste(built_image, (frame.width + 24, 40))
    draw.line(
        [(frame.width + 12, 40), (frame.width + 12, height)],
        fill=(40, 40, 46),
        width=1,
    )
    canvas.save(OUT / out_name)


def widget_capture() -> None:
    """Crop the A36 widget capture and compare it with frame 36."""
    source = load(LIVE / "device-widget-needs-you.png")
    cropped = source.crop(WIDGET_BOX)
    width = 370
    height = round(cropped.height * width / cropped.width)
    resized = cropped.resize((width, height), Image.Resampling.LANCZOS)
    compose(
        "36-widget",
        resized,
        "Built on A36 / content-free widget",
        "device-widget-needs-you.png",
        "Figma 03 Phone companion / Mobile 36 Home-screen widget",
    )


def shade_capture(source_name: str, out_name: str, label: str) -> None:
    """Compare a full phone capture with the frame 04 vocabulary."""
    source = load(LIVE / source_name)
    compose(
        "04-lock-screen",
        fit_phone(source),
        label,
        out_name,
        "Figma 03 Phone companion / 04 content-free live status vocabulary",
    )


def main() -> int:
    """Compose every available native comparison and return its status."""
    widget_capture()
    shade_capture(
        "device-promoted-working.png",
        "device-promoted-working.png",
        "Built on A36 / promoted notification working (no dedicated frame)",
    )
    if (LIVE / "device-promoted-needs-you.png").exists():
        shade_capture(
            "device-promoted-needs-you.png",
            "device-promoted-needs-you.png",
            "Built on A36 / promoted notification needs you (no dedicated frame)",
        )
    print("composed native comparisons in design/evidence/compare")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
