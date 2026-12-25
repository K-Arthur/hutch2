import test from "node:test";
import assert from "node:assert/strict";

import {
  preflightItems,
  renderEmptyState,
  renderPlanningCard,
  renderResultToasts,
  renderStartPage,
  renderToolsMissing,
  scriptLines,
  toolsProblem,
} from "../src/shell/views/creator-start.js";

const PREFLIGHT = {
  ok: true,
  checked_at: "2026-12-24T10:00:00Z",
  ffmpeg: { available: true, version: "n9.1" },
  hw_encoder: { available: true, selected: "nvenc", cpu_fallback: "libx264" },
  stt: { available: false, fallback: "caller_supplied_words" },
  warnings: [],
};
const PROBE = { path: "footage/raw-demo.mov", duration_us: 131_000_000, size_bytes: 1_400_000_000, vfr: true, video: { width: 1920, height: 1080, fps_value: 29.97 } };

function model(over = {}) {
  return {
    videos: [{ path: "footage/raw-demo.mov", name: "raw-demo.mov", kind: "MOV", size: "1.4 GB" }],
    selected: ["footage/raw-demo.mov"],
    probes: { "footage/raw-demo.mov": PROBE },
    script: "Launch day.\nFirst, the pauses.\n\nSecond, the hook.",
    preflight: PREFLIGHT,
    styles: [{ profile_id: "style_default", name: "Launch style", version: 4, confirmed_at: "2026-12-01T00:00:00Z" }],
    styleId: "style_default",
    platforms: { youtube_short: true, instagram_reel: true, tiktok_video: false },
    draftFirst: true,
    ...over,
  };
}

test("script lines ignore blanks and trim", () => {
  assert.deepEqual(scriptLines(" a \n\n b\n"), ["a", "b"]);
});

test("the start page asks for footage, script and style, then offers one clear next step", () => {
  const html = renderStartPage(model());
  assert.match(html, /<h1[^>]*>Start a video with Studio<\/h1>/);
  assert.match(html, /raw-demo\.mov/);
  assert.match(html, /1920×1080/);
  assert.match(html, /2:11/);
  assert.match(html, /Variable frame rate/);
  assert.match(html, /<textarea[^>]*data-start-script/);
  assert.match(html, /3 lines/);
  assert.match(html, /Launch style · v4 · confirmed/);
  assert.match(html, /data-start-platform="youtube_short"[^>]*aria-pressed="true"/);
  assert.match(html, /data-start-platform="tiktok_video"[^>]*aria-pressed="false"/);
  assert.match(html, /Nothing is cut or posted yet/);
  assert.match(html, /Draft renders at 480p first/);
  assert.match(html, /data-creator-action="ask-plan"(?![^>]*disabled)/);
});

test("without footage the plan button is disabled and says what is missing", () => {
  const html = renderStartPage(model({ selected: [] }));
  assert.match(html, /data-creator-action="ask-plan"[^>]*disabled/);
  assert.match(html, /Pick at least one clip/);
});

test("the preflight rail reports tools, decoder, frame rate, cameras and script from real checks", () => {
  const items = preflightItems(model());
  assert.deepEqual(items.map((i) => [i.id, i.state]), [
    ["tools", "ok"], ["decoder", "ok"], ["fps", "warn"], ["cameras", "ok"], ["script", "ok"],
  ]);
  assert.match(items[1].detail, /nvenc/i);
  assert.match(items[2].detail, /Variable/);
  const html = renderStartPage(model());
  assert.match(html, /4 ok · 1 to fix/);
  assert.match(html, /data-creator-action="normalize-vfr"/);
  const clean = renderStartPage(model({ probes: { "footage/raw-demo.mov": { ...PROBE, vfr: false } } }));
  assert.doesNotMatch(clean, /data-creator-action="normalize-vfr"/);
  assert.match(clean, /5 ok/);
});

test("a CPU-only machine is a note, not a failure", () => {
  const cpu = { ...PREFLIGHT, hw_encoder: { available: false, selected: null, cpu_fallback: "libx264" } };
  const decoder = preflightItems(model({ preflight: cpu })).find((i) => i.id === "decoder");
  assert.equal(decoder.state, "ok");
  assert.match(decoder.detail, /libx264/);
});

test("missing tools stop the start and name what was found", () => {
  const bad = { ...PREFLIGHT, ok: false, ffmpeg: { available: false, version: "5.1" }, warnings: ["ffmpeg is too old: found 5.1, needs 6.0 or newer"] };
  assert.ok(toolsProblem(bad));
  assert.equal(toolsProblem(PREFLIGHT), null);
  const html = renderToolsMissing(bad);
  assert.match(html, /role="alert"/);
  assert.match(html, /Studio can't find the video tools/);
  assert.match(html, /ffmpeg is too old/);
  assert.match(html, /Nothing was changed/);
  assert.match(html, /data-creator-action="recheck-tools"/);
});

test("planning shows real steps with status semantics and a cancel", () => {
  const html = renderPlanningCard({ file: "launch-cut.mp4", steps: [
    { label: "Checked the video tools", state: "done" },
    { label: "Matched your script to takes", state: "working" },
    { label: "Proposed cuts, Shorts and chapters", state: "waiting" },
  ] });
  assert.match(html, /role="status"/);
  assert.match(html, /Studio is reading launch-cut\.mp4/);
  assert.match(html, /data-state="working"/);
  assert.match(html, /Nothing is cut or posted/);
  assert.match(html, /data-creator-action="cancel-plan"/);
  assert.match(html, /aria-valuenow="33"/);
});

test("the empty state offers the two ways in", () => {
  const html = renderEmptyState();
  assert.match(html, /Start your first video/);
  assert.match(html, /data-creator-action="start-video"/);
  assert.match(html, /Files stay on this computer/);
});

test("result toasts say what happened and offer one action each, and can be dismissed", () => {
  const html = renderResultToasts([
    { id: "t1", tone: "success", title: "NLE timeline exported", detail: "3 files in exports/nle/launch-short", action: { label: "Show", id: "show-nle" } },
    { id: "t2", tone: "error", title: "Draft render failed", detail: "Job 14 stopped at 0:21. Nothing posted", action: { label: "Retry", id: "retry-render" } },
  ]);
  assert.match(html, /role="status"/);
  assert.match(html, /aria-live="polite"/);
  assert.match(html, /data-toast="t1"/);
  assert.match(html, /data-toast-action="show-nle"/);
  assert.match(html, /data-toast-dismiss="t1"/);
  assert.match(html, /role="alert"[^>]*data-toast="t2"|data-toast="t2"[^>]*role="alert"/);
  assert.equal(renderResultToasts([]), "");
});

import { renderStartMode } from "../src/shell/views/creator-plan-stack.js";

test("the Start a video page does not also show the first-video empty state", () => {
  const html = renderStartMode({ videos: [], projects: [], preflight: { ok: true } }, { mode: "start" });
  assert.match(html, /Start a video with Studio/);
  assert.doesNotMatch(html, /Start your first video/);
  const broken = renderStartMode({ videos: [], projects: [], preflight: { ok: false, ffmpeg: { available: false } } }, { mode: "start" });
  assert.match(broken, /role="alert"/);
  assert.equal((broken.match(/data-start-page/g) || []).length, 1);
});
