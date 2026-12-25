import test from "node:test";
import assert from "node:assert/strict";

import {
  DRAFT_PLATFORMS,
  deliveryCheckRequest,
  draftItems,
  draftRenderOptions,
  newestPlanFor,
  planOutputPath,
  scriptWords,
  startSteps,
  toastsAfter,
} from "../src/shell/creator-plan-actions.js";

const PROJECT = { project_id: "prj_1", name: "Launch", canvas: { width: 1920, height: 1080 }, tracks: [{ kind: "video", clips: [{ clip_id: "c1", asset: "a1" }] }], assets: [{ id: "a1", path: "footage/raw-demo.mov" }] };

test("the newest plan for the open project wins", () => {
  const plans = [
    { edit_plan_id: "a", project_id: "p1", created_at: "2026-12-01T00:00:00Z" },
    { edit_plan_id: "b", project_id: "p1", created_at: "2026-12-03T00:00:00Z" },
    { edit_plan_id: "c", project_id: "p2", created_at: "2026-12-04T00:00:00Z" },
  ];
  assert.equal(newestPlanFor(plans, "p1").edit_plan_id, "b");
  assert.equal(newestPlanFor(plans, "nope"), null);
  assert.equal(newestPlanFor(null, "p1"), null);
});

test("renders go under renders/ and say whether they are drafts", () => {
  const draft = planOutputPath(PROJECT, "draft", 1_798_000_000_000);
  const final = planOutputPath(PROJECT, "final", 1_798_000_000_000);
  assert.match(draft, /^renders\/raw-demo-draft-480p-[a-z0-9]+\.mp4$/);
  assert.match(final, /^renders\/raw-demo-final-[a-z0-9]+\.mp4$/);
  assert.notEqual(draft, final);
});

test("a render is named after the clip when the daemon keys its assets by id", () => {
  const project = {
    name: "weekly update",
    assets: { a1: { path: "footage/raw/launch-short.mp4" } },
    tracks: [{ clips: [{ asset: "a1" }] }],
  };
  assert.match(planOutputPath(project, "final", 1_798_000_000_000), /^renders\/launch-short-final-[a-z0-9]+\.mp4$/);
  const unused = { name: "x", assets: { a1: { path: "b.mp4" }, a2: { path: "first.mov" } }, tracks: [{ clips: [{ asset: "a2" }] }] };
  assert.match(planOutputPath(unused, "draft", 1_798_000_000_000), /^renders\/first-draft-480p-/);
  assert.match(planOutputPath({ name: "Only a name" }, "final", 1_798_000_000_000), /^renders\/Only-a-name-final-/);
});

test("a 480p draft limits the width by canvas shape and keeps the hardware choice", () => {
  assert.deepEqual(draftRenderOptions(PROJECT, "nvenc"), { hw: "nvenc", preview_max_width: 854 });
  const vertical = { ...PROJECT, canvas: { width: 1080, height: 1920 } };
  assert.deepEqual(draftRenderOptions(vertical, undefined), { hw: "auto", preview_max_width: 480 });
});

test("script words feed caption emphasis and nothing else", () => {
  assert.deepEqual(scriptWords("Launch day.\nFirst,   the pauses"), [
    { text: "Launch" }, { text: "day." }, { text: "First," }, { text: "the" }, { text: "pauses" },
  ]);
  assert.deepEqual(scriptWords(""), []);
  assert.ok(scriptWords("word ".repeat(5000)).length <= 2000, "a pasted novel is capped");
});

test("planning steps are the calls Studio really makes", () => {
  const steps = startSteps("planning");
  assert.deepEqual(steps.map((s) => s.state), ["done", "done", "working", "waiting", "waiting"]);
  assert.equal(startSteps("tools")[0].state, "working");
  assert.ok(startSteps("done").every((s) => s.state === "done"));
});

test("the delivery check carries the captions and safe zone when there are any", () => {
  const project = { ...PROJECT, canvas: { width: 1080, height: 1920 }, tracks: [{ kind: "subtitle", cues: [{ id: "q1", start_us: 0, end_us: 1000, text: "Hi", style: "x" }] }] };
  const request = deliveryCheckRequest("renders/a.mp4", project, "youtube_short");
  assert.deepEqual(request, { path: "renders/a.mp4", safe_zone: "youtube_short", cues: [{ id: "q1", start_us: 0, end_us: 1000, text: "Hi" }] });
  assert.deepEqual(deliveryCheckRequest("renders/a.mp4", PROJECT, "none"), { path: "renders/a.mp4" });
});

test("drafts follow the chosen destinations and never carry a time of their own", () => {
  const items = draftItems({ youtube_short: true, instagram_reel: false, tiktok_video: true });
  assert.deepEqual(items.map((i) => i.id), ["youtube_short", "tiktok_video"]);
  assert.ok(items.every((i) => i.when === "Time is set in the calendar"));
  assert.deepEqual(DRAFT_PLATFORMS.map((p) => p.id), ["youtube_short", "instagram_reel", "tiktok_video"]);
});

test("toasts say what happened, with Retry only on failures", () => {
  const ok = toastsAfter("nle", { output_dir: "exports/nle/launch", formats: ["fcpxml", "xmeml", "otio"] });
  assert.equal(ok.title, "NLE timeline exported");
  assert.equal(ok.detail, "3 timeline files and a cut report in exports/nle/launch");
  assert.deepEqual(ok.action, { id: "show-nle", label: "Show", arg: "exports/nle/launch" });
  assert.equal(toastsAfter("nle", { output_dir: "x", formats: ["otio"] }).detail, "1 timeline file and a cut report in x");
  assert.equal(ok.tone, "success");
  const bad = toastsAfter("render_failed", { job_id: "job_14", message: "stopped at 0:21" });
  assert.equal(bad.tone, "error");
  assert.equal(bad.action.id, "retry-render");
  assert.equal(bad.action.arg, "job_14");
  assert.match(bad.detail, /Nothing posted/);
  const queued = toastsAfter("queued", { count: 3 });
  assert.equal(queued.title, "3 drafts queued");
});

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

test("every toast action a result can offer has a handler in the binding", () => {
  const here = dirname(fileURLToPath(import.meta.url));
  const shell = join(here, "../src/shell");
  const ids = [...readFileSync(join(shell, "creator-plan-actions.js"), "utf8").matchAll(/action: \{ id: "([a-z-]+)"/g)].map((m) => m[1]);
  assert.ok(ids.length >= 4, `found ${ids.join(", ")}`);
  const bind = readFileSync(join(shell, "creator-plan-bind.js"), "utf8");
  for (const id of ids) assert.ok(bind.includes(`"${id}"`), `no handler for the "${id}" toast action`);
});
