import test from "node:test";
import assert from "node:assert/strict";

import {
  ZONES,
  captionCheck,
  captionPlan,
  cuesCheck,
  defaultFontSize,
  isZone,
  overlayBoxes,
  zoneMargins,
  zoneName,
} from "../src/shell/safe-zones.js";

test("zones are Off, Shorts, Reels, TikTok and All in toggle order", () => {
  assert.deepEqual(
    ZONES.map((zone) => zone.label),
    ["Off", "Shorts", "Reels", "TikTok", "All"],
  );
  assert.ok(ZONES.every((zone) => isZone(zone.id)));
  assert.equal(isZone("youtube_long"), false);
  assert.equal(zoneName("tiktok"), "TikTok");
});

test("margins match the engine table at 1080x1920 and scale with the canvas", () => {
  assert.deepEqual(zoneMargins("youtube_short"), { top: 288, bottom: 672, left: 48, right: 192 });
  assert.deepEqual(zoneMargins("instagram_reel"), { top: 269, bottom: 672, left: 65, right: 192 });
  assert.deepEqual(zoneMargins("tiktok"), { top: 240, bottom: 660, left: 120, right: 205 });
  assert.deepEqual(zoneMargins("vertical_universal"), { top: 288, bottom: 672, left: 120, right: 205 });
  assert.equal(zoneMargins("none"), null);
  assert.deepEqual(zoneMargins("tiktok", 540, 960), { top: 120, bottom: 330, left: 60, right: 103 });
});

test("the All zone is the union of the three platforms", () => {
  const all = zoneMargins("vertical_universal");
  for (const id of ["youtube_short", "instagram_reel", "tiktok"]) {
    const one = zoneMargins(id);
    for (const edge of ["top", "bottom", "left", "right"]) assert.ok(all[edge] >= one[edge], `${id} ${edge}`);
  }
});

test("overlay boxes are percentages of the frame and the safe box fits inside", () => {
  const tiktok = overlayBoxes("tiktok");
  assert.equal(tiktok.top, 12.5);
  assert.equal(tiktok.bottom, 34.38);
  assert.equal(tiktok.left, 11.11);
  assert.equal(tiktok.right, 18.98);
  assert.equal(tiktok.safe.top, 12.5);
  assert.equal(Math.round((tiktok.safe.height + tiktok.top + tiktok.bottom) * 100) / 100, 100);
  assert.equal(overlayBoxes("none"), null);
});

test("the default caption sits 24 px from the bottom and collides with every platform's bottom chrome", () => {
  const caption = { text: "Three small fixes" };
  for (const [zone, required] of [
    ["youtube_short", 672],
    ["instagram_reel", 672],
    ["tiktok", 660],
    ["vertical_universal", 672],
  ]) {
    const result = captionCheck(zone, caption);
    assert.equal(result.collides, true, zone);
    assert.deepEqual(result.edges[0], { edge: "bottom", actual: 24, required, overlap: required - 24 });
    assert.equal(result.fix.margin_v, required, zone);
  }
  assert.equal(captionCheck("none", caption).collides, false);
});

test("a 17-character caption at the default 72 px is also too wide for TikTok's right margin", () => {
  const result = captionCheck("tiktok", { text: "Three small fixes" });
  assert.deepEqual(result.edges.map((item) => item.edge), ["bottom", "right"]);
  assert.deepEqual(result.edges[1], { edge: "right", actual: 198, required: 205, overlap: 7 });
  assert.deepEqual(result.fix, { margin_v: 660, font_size: 70 });
  const shorts = captionCheck("youtube_short", { text: "Three small fixes" });
  assert.deepEqual(shorts.edges.map((item) => item.edge), ["bottom"]);
  assert.deepEqual(shorts.fix, { margin_v: 672 });
});

test("applying the suggested fix clears the zone", () => {
  for (const zone of ["youtube_short", "instagram_reel", "tiktok", "vertical_universal"]) {
    const first = captionCheck(zone, { text: "Three small fixes" });
    const fixed = captionCheck(zone, {
      text: "Three small fixes",
      marginV: first.fix.margin_v,
      fontSize: first.fix.font_size,
    });
    assert.equal(fixed.collides, false, `${zone}: ${JSON.stringify(fixed.edges)}`);
    assert.equal(fixed.fix, null);
  }
});

test("a line too long for any legible font has no font fix", () => {
  const result = captionCheck("tiktok", { text: "x".repeat(120), marginV: 700 });
  assert.equal(result.collides, true);
  assert.equal(result.fix.font_size, null);
});

test("the collision rule mirrors the engine for tall blocks", () => {
  const tall = captionCheck("youtube_short", { text: "a\nb\nc\nd\ne\nf", marginV: 1500, fontSize: 72 });
  assert.equal(tall.edges[0].edge, "top");
  assert.equal(tall.box.textH, Math.floor((6 * 72 * 5) / 4));
});

test("a track is checked cue by cue and the fix clears the worst of them", () => {
  const cues = [{ text: "Short" }, { text: "Three small fixes" }, { text: "x".repeat(22) }];
  const track = cuesCheck("tiktok", cues);
  assert.equal(track.collides, true);
  assert.equal(track.cueCount, 3);
  assert.deepEqual(track.edges.map((item) => item.edge), ["bottom", "right", "left"]);
  const cleared = cuesCheck("tiktok", cues, { marginV: track.fix.margin_v, fontSize: track.fix.font_size });
  assert.equal(cleared.collides, false, JSON.stringify(cleared.edges));
  assert.equal(cleared.fix, null);
  assert.equal(cuesCheck("tiktok", []).cueCount, 1, "an empty track previews a sample caption");
  assert.equal(cuesCheck("none", cues).collides, false);
});

test("default font follows the engine: a fourteenth of the height, 16 to 72", () => {
  assert.equal(defaultFontSize(1920), 72);
  assert.equal(defaultFontSize(960), 68);
  assert.equal(defaultFontSize(100), 16);
});

test("the caption plan keeps defaults until Keep captions safe is on, then raises the margin", () => {
  const cues = [{ text: "Three small fixes" }];
  const off = captionPlan("youtube_short", cues, false);
  assert.equal(off.check.collides, true);
  assert.equal(off.renderStyle, null);
  assert.equal(off.style.marginV, 24);
  const on = captionPlan("youtube_short", cues, true);
  assert.equal(on.check.collides, false);
  assert.deepEqual(on.renderStyle, { margin_v: 672 });
  assert.equal(on.style.marginV, 672);
  assert.equal(on.base.collides, true, "the unfixed result stays available for the report");
  const tiktok = captionPlan("tiktok", cues, true);
  assert.deepEqual(tiktok.renderStyle, { margin_v: 660, font_size: 70 });
  assert.equal(tiktok.check.collides, false);
});

test("the caption plan sends nothing when the zone is off or already clear", () => {
  assert.equal(captionPlan("none", [{ text: "x" }], true).renderStyle, null);
  const clear = captionPlan("youtube_short", [{ text: "Hi" }], true, 1080, 1920);
  assert.equal(clear.renderStyle?.margin_v, 672, "a short caption still needs the margin");
  const raised = captionPlan("tiktok", [{ text: "x".repeat(120) }], true);
  assert.equal(raised.check.collides, true, "an unfittable line stays flagged");
});
