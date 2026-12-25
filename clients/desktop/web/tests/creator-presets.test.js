import test from "node:test";
import assert from "node:assert/strict";

import {
  EXPORT_PRESETS,
  canvasProblem,
  defaultPreset,
  outputPath,
  presetById,
  presetInfo,
  renderOptions,
} from "../src/shell/creator-presets.js";
import { captionPlan } from "../src/shell/safe-zones.js";

test("presets are YouTube, Shorts, Reels and TikTok in toggle order", () => {
  assert.deepEqual(
    EXPORT_PRESETS.map((p) => p.label),
    ["YouTube", "Shorts", "Reels", "TikTok"],
  );
  assert.equal(presetById("reels").zone, "instagram_reel");
  assert.equal(presetById("nope"), null);
});

test("the info line names the canvas, frame rate and loudness target", () => {
  assert.equal(presetInfo(presetById("tiktok")), "1080×1920 · 30/60 fps · −14 LUFS");
  assert.equal(presetInfo(presetById("youtube")), "1920×1080 · 30/60 fps · −14 LUFS");
});

test("the default preset follows the canvas orientation", () => {
  assert.equal(defaultPreset({ canvas: { width: 1080, height: 1920 } }), "shorts");
  assert.equal(defaultPreset({ canvas: { width: 1920, height: 1080 } }), "youtube");
  assert.equal(defaultPreset(null), "youtube");
});

test("a preset refuses a canvas of the wrong orientation instead of reframing silently", () => {
  const wide = { canvas: { width: 1920, height: 1080 } };
  const tall = { canvas: { width: 1080, height: 1920 } };
  assert.match(canvasProblem(presetById("tiktok"), wide), /Reframe 9:16/);
  assert.equal(canvasProblem(presetById("tiktok"), tall), null);
  assert.match(canvasProblem(presetById("youtube"), tall), /16:9/);
  assert.equal(canvasProblem(presetById("youtube"), wide), null);
  assert.equal(canvasProblem(presetById("youtube"), null), null, "no project yet: it is created at 16:9 on render");
});

test("render options carry the loudness target, the hardware mode and the safe caption style", () => {
  const plan = captionPlan("tiktok", [{ text: "Three small fixes" }], true);
  assert.deepEqual(renderOptions(presetById("tiktok"), "nvenc", plan), {
    hw: "nvenc",
    captions: "both",
    loudnorm_lufs: -14,
    caption_style: { margin_v: 660, font_size: 70 },
  });
  const off = captionPlan("tiktok", [{ text: "Three small fixes" }], false);
  assert.equal("caption_style" in renderOptions(presetById("tiktok"), "auto", off), false);
  assert.equal("caption_style" in renderOptions(presetById("youtube"), "auto", null), false);
});

test("outputs are named after the source and the preset and stay unique", () => {
  const a = outputPath("clips/launch-cut.mp4", presetById("shorts"), 1_700_000_000_000);
  assert.match(a, /^renders\/launch-cut-shorts-[0-9a-z]{4}\.mp4$/);
  const b = outputPath("clips/launch-cut.mp4", presetById("shorts"), 1_700_000_000_001);
  assert.notEqual(a, b);
  assert.match(outputPath("", presetById("youtube"), 1), /^renders\/output-youtube-/);
});
