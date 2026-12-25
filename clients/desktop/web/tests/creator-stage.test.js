import test from "node:test";
import assert from "node:assert/strict";

import { renderCreatorVideo } from "../src/shell/views/creator-video.js";
import { thumbnailCardHtml } from "../src/shell/views/creator-actions.js";
import { createStageController } from "../src/shell/creator-stage-controller.js";

const VERTICAL = {
  project_id: "prj_1",
  revision: 2,
  canvas: { width: 1080, height: 1920 },
  tracks: [
    { kind: "video", clips: [{ clip_id: "clip_1", source_in_us: 0, source_out_us: 8_000_000 }] },
    { kind: "subtitle", cues: [{ start_us: 0, end_us: 2_000_000, text: "Three small fixes" }] },
  ],
};
const HORIZONTAL = { ...VERTICAL, canvas: { width: 1920, height: 1080 } };

function render(project, ui = {}) {
  return renderCreatorVideo({ status: { available: true }, videos: [], projects: [], activeProject: project, jobs: [] }, ui);
}

function checked(html, attr) {
  return [...html.matchAll(new RegExp(`aria-checked="(true|false)"[^>]*${attr}="([a-z_]+)"`, "g"))]
    .filter((m) => m[1] === "true")
    .map((m) => m[2]);
}

test("the safe-zone toggle offers Off, Shorts, Reels, TikTok and All with one selected", () => {
  const html = render(VERTICAL, { safeZone: "instagram_reel" });
  for (const label of [">Off<", ">Shorts<", ">Reels<", ">TikTok<", ">All<"]) assert.ok(html.includes(label), label);
  assert.deepEqual(checked(html, "data-creator-safezone"), ["instagram_reel"]);
  assert.doesNotMatch(html, /<select[^>]*data-creator-safezone/, "the dropdown is replaced by the segmented toggle");
  for (const [id, name] of [["youtube_short", "YouTube Shorts"], ["instagram_reel", "Instagram Reels"], ["tiktok", "TikTok"]]) {
    assert.match(html, new RegExp(`data-creator-safezone="${id}"[^>]*aria-label="${name} safe zone"`), `${name} keeps its full name for screen readers and tooltips`);
  }
});

test("a vertical project defaults to the All zone and a horizontal one to Off", () => {
  assert.deepEqual(checked(render(VERTICAL), "data-creator-safezone"), ["vertical_universal"]);
  assert.deepEqual(checked(render(HORIZONTAL), "data-creator-safezone"), ["none"]);
});

test("each platform draws its own unsafe strips from the engine margins", () => {
  const tiktok = render(VERTICAL, { safeZone: "tiktok" });
  assert.match(tiktok, /sz-top" style="height:12\.5%"/);
  assert.match(tiktok, /sz-bottom" style="height:34\.38%"/);
  const shorts = render(VERTICAL, { safeZone: "youtube_short" });
  assert.match(shorts, /sz-top" style="height:15%"/);
  assert.match(shorts, /sz-bottom" style="height:35%"/);
  const off = render(VERTICAL, { safeZone: "none" });
  assert.doesNotMatch(off, /sz-strip/);
  assert.match(off, /SAFE-ZONE CHECK · OFF/);
});

test("the report says how far the caption overlaps and offers to keep captions safe", () => {
  const html = render(VERTICAL, { safeZone: "youtube_short" });
  assert.match(html, /SAFE-ZONE CHECK · YOUTUBE SHORTS/);
  assert.match(html, /Captions overlap the bottom UI by 648 px\./);
  assert.match(html, /Raises margin to 672 px/);
  assert.match(html, /role="switch" aria-checked="false" aria-label="Keep captions safe"/);
  assert.match(html, /data-collides="true"/);
});

test("with Keep captions safe on, the preview moves the caption and the report turns clear", () => {
  const html = render(VERTICAL, { safeZone: "youtube_short", keepCaptionsSafe: true });
  assert.match(html, /--cap-margin:672/);
  assert.match(html, /Captions stay clear of the platform interface\./);
  assert.match(html, /data-collides="false"/);
  assert.match(html, /role="switch" aria-checked="true"/);
});

test("quick actions use the spec's names and the export preset row", () => {
  const html = render(VERTICAL, { exportPreset: "tiktok" });
  for (const name of ["Remove silences", "Generate captions", "Reframe 9:16", "Extract thumbnail", "Undo", "Render export"]) {
    assert.ok(html.includes(name), name);
  }
  assert.deepEqual(checked(html, "data-creator-preset"), ["tiktok"]);
  assert.match(html, /1080×1920 · 30\/60 fps · −14 LUFS/);
});

test("the thumbnail card shows the file, size, frame time and the 2 MB check", () => {
  assert.match(thumbnailCardHtml(null), /data-creator-thumb-slot hidden/);
  const html = thumbnailCardHtml({ path: "media-out/thumbs/thumb-1.png", width: 1280, height: 720, size_bytes: 421_888, at_us: 17_000_000 });
  assert.match(html, /EXTRACTED THUMBNAIL/);
  assert.match(html, /thumb-1\.png/);
  assert.match(html, /1280×720 · 412 KB/);
  assert.match(html, /frame at 00:17\.0 · under 2 MB/);
  assert.match(html, /data-creator-action="copy-thumbnail-path" data-path="media-out\/thumbs\/thumb-1\.png"/);
  const big = thumbnailCardHtml({ path: "t.png", size_bytes: 3 * 1024 * 1024, at_us: 0 });
  assert.match(big, /over the 2 MB YouTube limit/);
});

function fakeRoot() {
  const nodes = {
    "[data-creator-stage]": { dataset: {}, setAttribute(name, value) { this[name] = value; } },
    "[data-creator-window]": { innerHTML: "" },
    "[data-creator-safe-report]": { innerHTML: "" },
    "[data-creator-preset-info]": { textContent: "" },
    "[data-creator-thumb-slot]": { outerHTML: "" },
  };
  const zoneBtns = ["none", "youtube_short", "tiktok"].map((id) => ({
    dataset: { creatorSafezone: id },
    attrs: {},
    setAttribute(name, value) { this.attrs[name] = value; },
  }));
  const presetBtns = ["youtube", "tiktok"].map((id) => ({
    dataset: { creatorPreset: id },
    attrs: {},
    setAttribute(name, value) { this.attrs[name] = value; },
  }));
  return {
    nodes,
    zoneBtns,
    presetBtns,
    querySelector: (sel) => nodes[sel] || null,
    querySelectorAll(sel) {
      if (sel === "[data-creator-safezone]") return zoneBtns;
      if (sel === "[data-creator-preset]") return presetBtns;
      return [];
    },
  };
}

function controller(project = VERTICAL, ui = {}, api = {}) {
  const root = fakeRoot();
  const notices = [];
  const ctx = { state: { creatorUi: ui, preferences: { creator: { hw_encoding: "vaapi" } } }, api };
  const stage = createStageController(root, ctx, {
    getProject: () => project,
    getSelectedFile: () => "clips/launch.mp4",
    setNotice: (text) => notices.push(text),
  });
  return { root, stage, ui, notices };
}

test("changing the zone repaints the window, report and toggle without touching the video", () => {
  const { root, stage, ui } = controller();
  stage.setZone("tiktok");
  assert.equal(ui.safeZone, "tiktok");
  assert.equal(root.nodes["[data-creator-stage]"].dataset.zone, "tiktok");
  assert.match(root.nodes["[data-creator-window]"].innerHTML, /sz-bottom" style="height:34\.38%"/);
  assert.match(root.nodes["[data-creator-safe-report]"].innerHTML, /by 636 px/);
  assert.deepEqual(root.zoneBtns.map((b) => b.attrs["aria-checked"]), ["false", "false", "true"]);
  stage.setZone("bogus");
  assert.equal(ui.safeZone, "tiktok", "unknown zones are ignored");
});

test("Keep captions safe raises the preview margin and clears the verdict", () => {
  const { root, stage, ui } = controller(VERTICAL, { safeZone: "youtube_short" });
  stage.toggleKeepSafe();
  assert.equal(ui.keepCaptionsSafe, true);
  assert.match(root.nodes["[data-creator-stage]"].style, /--cap-margin:672/);
  assert.match(root.nodes["[data-creator-safe-report]"].innerHTML, /stay clear/);
  stage.toggleKeepSafe();
  assert.match(root.nodes["[data-creator-stage]"].style, /--cap-margin:24/);
});

test("choosing a vertical preset also selects its safe zone", () => {
  const { root, stage, ui } = controller();
  stage.setPreset("tiktok");
  assert.equal(ui.exportPreset, "tiktok");
  assert.equal(ui.safeZone, "tiktok");
  assert.equal(root.nodes["[data-creator-preset-info]"].textContent, "1080×1920 · 30/60 fps · −14 LUFS");
  assert.deepEqual(root.presetBtns.map((b) => b.attrs["aria-checked"]), ["false", "true"]);
  stage.setPreset("youtube");
  assert.equal(ui.safeZone, "tiktok", "YouTube long-form keeps the chosen zone");
});

test("an export request carries hardware mode, loudness and the safe caption style", () => {
  const { stage } = controller(VERTICAL, { exportPreset: "tiktok", keepCaptionsSafe: true });
  const request = stage.exportRequest();
  assert.match(request.output, /^renders\/launch-tiktok-[0-9a-z]{4}\.mp4$/);
  assert.deepEqual(request.options, {
    hw: "vaapi",
    captions: "both",
    loudnorm_lufs: -14,
    caption_style: { margin_v: 660, font_size: 70 },
  });
});

test("an export request on the wrong canvas explains itself instead of rendering", () => {
  const { stage } = controller(HORIZONTAL, { exportPreset: "shorts" });
  assert.throws(() => stage.exportRequest(), /Run Reframe 9:16 first/);
});

test("Extract thumbnail grabs the current frame and shows the result card", async () => {
  const calls = [];
  const result = { path: "media-out/thumbs/a.png", at_us: 17_250_000, size_bytes: 1000, width: 1280, height: 720 };
  const { root, stage, ui } = controller(VERTICAL, {}, { mediaThumbnail: async (payload) => (calls.push(payload), result) });
  await stage.extractThumbnail({ currentTime: 17.25 });
  assert.deepEqual(calls, [{ path: "clips/launch.mp4", at_us: 17_250_000 }]);
  assert.equal(ui.thumbnail, result);
  assert.match(root.nodes["[data-creator-thumb-slot]"].outerHTML, /a\.png/);
  stage.dismissThumbnail();
  assert.equal(ui.thumbnail, null);
  assert.match(root.nodes["[data-creator-thumb-slot]"].outerHTML, /hidden/);
});

test("copying a path without clipboard access is reported, not swallowed", async () => {
  const { stage } = controller();
  await assert.rejects(() => stage.copyThumbnailPath("a.png"), /Clipboard access is not available/);
});
