import assert from "node:assert/strict";
import test from "node:test";

import { createExportController } from "../src/shell/creator-export-controller.js";
import { createPlanController } from "../src/shell/creator-plan-controller.js";
import { createQcController } from "../src/shell/creator-qc-controller.js";
import { createStartController } from "../src/shell/creator-start-controller.js";
import { PLAN, QC } from "./creator-plan-fixtures.js";

const root = { querySelector: () => null, querySelectorAll: () => [] };

function rig(overrides = {}) {
  const calls = [];
  const record = (name, result) => async (...args) => {
    calls.push([name, ...args]);
    return typeof result === "function" ? result(...args) : result;
  };
  const api = {
    creatorPreflight: record("creatorPreflight", { ok: true, ffmpeg: { available: true } }),
    mediaProbe: record("mediaProbe", { duration_us: 10_000_000, video: { width: 1080, height: 1920, fps: "30/1" }, vfr: false }),
    mediaProjectCreate: record("mediaProjectCreate", { project_id: "prj_9" }),
    editPlanCreate: record("editPlanCreate", { ...PLAN, edit_plan_id: "ep_9" }),
    editPlanApprove: record("editPlanApprove", {}),
    editPlanCutAndRender: record("editPlanCutAndRender", { job: { job_id: "job_1", state: "queued" } }),
    editPlanRevise: record("editPlanRevise", { diff: { affected_segments: ["seg_01"] } }),
    mediaDeliveryCheck: record("mediaDeliveryCheck", { qc_id: "qc_1", ready_for_delivery: true }),
    mediaQcResolve: record("mediaQcResolve", {}),
    mediaQcFrameOpen: record("mediaQcFrameOpen", { ok: true, preview_id: "p1", url: "http://127.0.0.1:1/x.png" }),
    mediaPreviewClose: record("mediaPreviewClose", { ok: true }),
    mediaNleExport: record("mediaNleExport", { output_dir: "exports/nle/x", files: {} }),
    studioPlanCreate: record("studioPlanCreate", { plan_id: "plan_1" }),
    studioItemAdd: record("studioItemAdd", { item_id: "item_1" }),
    ...overrides,
  };
  const toasts = [];
  const refreshes = [];
  const ctx = { api, state: { preferences: { creator: { hw_encoding: "auto" } } }, refreshRoute: async () => refreshes.push("route") };
  const hooks = {
    getPlan: () => ({ ...PLAN, edit_plan_id: "ep_1" }),
    getQc: () => QC,
    getProject: () => ({ project_id: "prj_1", name: "Launch cut", canvas: { width: 1080, height: 1920 }, assets: [{ path: "launch-short.mp4" }] }),
    getJobs: () => [{ job_id: "job_1", state: "completed", output: "renders/launch-cut-final-x.mp4" }],
    setNotice: () => {},
    refresh: async (text) => refreshes.push(text),
    toast: (entry) => toasts.push(entry),
    repaintOverlays: () => {},
    repaintCards: () => {},
    repaintToolbar: () => {},
    trackJob: (job) => calls.push(["trackJob", job.job_id]),
  };
  return { api, calls, ctx, hooks, toasts, refreshes };
}

const names = (calls) => calls.map((c) => c[0]);

test("Ask Studio for a plan checks the tools, creates the project, asks for the plan and opens it", async () => {
  const r = rig();
  const start = createStartController(root, r.ctx, r.hooks);
  r.ctx.state.creatorUi = { mode: "start", start: { selected: ["launch-short.mp4"], probes: { "launch-short.mp4": { video: { width: 1080, height: 1920, fps: "30/1" } } }, script: "Launch day.\nThree small fixes.", styleId: "style_default" } };
  await createStartController(root, r.ctx, r.hooks).askPlan();
  assert.deepEqual(names(r.calls).slice(0, 3), ["creatorPreflight", "mediaProjectCreate", "editPlanCreate"]);
  const made = r.calls.find((c) => c[0] === "mediaProjectCreate")[1];
  assert.deepEqual(made.canvas, { width: 1080, height: 1920, fps: "30/1" }, "a vertical clip gets a vertical canvas");
  const create = r.calls.find((c) => c[0] === "editPlanCreate")[1];
  assert.equal(create.project_id, "prj_9");
  assert.equal(create.style_profile_id, "style_default");
  assert.ok(create.words.some((w) => w.text.toLowerCase() === "launch"));
  const ui = r.ctx.state.creatorUi;
  assert.equal(ui.mode, "");
  assert.equal(ui.selectedProjectId, "prj_9");
  assert.equal(ui.selectedFile, "launch-short.mp4", "the stage must show the clip that was just planned");
  assert.ok(!names(r.calls).includes("editPlanApprove"), "asking for a plan never approves it");
  assert.ok(!names(r.calls).includes("editPlanCutAndRender"), "nothing renders before approval");
  void start;
});

test("missing video tools stop the flow before any project is created", async () => {
  const r = rig({ creatorPreflight: async () => ({ ok: false, ffmpeg: { available: false } }) });
  r.ctx.state.creatorUi = { start: { selected: ["a.mp4"], probes: {}, script: "", styleId: "" } };
  await assert.rejects(() => createStartController(root, r.ctx, r.hooks).askPlan(), /video tools/i);
  assert.ok(!names(r.calls).includes("mediaProjectCreate"));
});

test("Approve draft approves as the person, then renders a 480p draft under renders/", async () => {
  const r = rig();
  await createPlanController(root, r.ctx, r.hooks).handle("approve-draft");
  const order = names(r.calls);
  assert.ok(order.indexOf("editPlanApprove") < order.indexOf("editPlanCutAndRender"));
  const approve = r.calls.find((c) => c[0] === "editPlanApprove");
  assert.equal(approve[1], "ep_1");
  assert.deepEqual(approve[2], { approved: true, decided_by: "user" });
  const render = r.calls.find((c) => c[0] === "editPlanCutAndRender")[2];
  assert.equal(render.options.preview_max_width, 480, "the project is vertical, so the draft is 480 wide");
  assert.match(render.output, /^renders\/.+-draft-480p-.+\.mp4$/);
  assert.equal(r.ctx.state.creatorUi.planJobs.job_1.kind, "draft");
});

test("Approve and render makes a full-size final and no draft", async () => {
  const r = rig();
  await createPlanController(root, r.ctx, r.hooks).handle("approve-render");
  const render = r.calls.find((c) => c[0] === "editPlanCutAndRender")[2];
  assert.equal(render.options.preview_max_width, undefined);
  assert.match(render.output, /-final-/);
});

test("Reject records the decision and renders nothing", async () => {
  const r = rig();
  await createPlanController(root, r.ctx, r.hooks).handle("reject");
  assert.deepEqual(r.calls.map((c) => c[0]), ["editPlanApprove"]);
  assert.deepEqual(r.calls[0][2], { approved: false, decided_by: "user" });
});

test("a plan the daemon refuses to approve renders nothing and says why", async () => {
  const r = rig({ editPlanApprove: async () => { throw new Error("hard_no_violation: no_all_caps_captions"); } });
  await assert.rejects(() => createPlanController(root, r.ctx, r.hooks).handle("approve-render"), /hard_no_violation/);
  assert.ok(!names(r.calls).includes("editPlanCutAndRender"));
});

test("a finished render of the plan gets its delivery check, once", async () => {
  const r = rig();
  r.ctx.state.creatorUi = { planJobs: { job_1: { kind: "final", planId: "ep_1" } } };
  const qc = createQcController(root, r.ctx, r.hooks);
  const job = { job_id: "job_1", state: "completed", output: "renders/launch-cut-final-x.mp4" };
  await qc.onJob(job);
  await qc.onJob(job);
  const checks = r.calls.filter((c) => c[0] === "mediaDeliveryCheck");
  assert.equal(checks.length, 1);
  assert.equal(checks[0][1].path, "renders/launch-cut-final-x.mp4");
  assert.equal(r.ctx.state.creatorUi.qcId, "qc_1");
  await qc.onJob({ job_id: "other", state: "completed", output: "renders/x.mp4" });
  assert.equal(r.calls.filter((c) => c[0] === "mediaDeliveryCheck").length, 1, "jobs the plan did not start are left alone");
});

test("a failed plan render raises an error toast and no delivery check", async () => {
  const r = rig();
  r.ctx.state.creatorUi = { planJobs: { job_1: { kind: "draft", planId: "ep_1" } } };
  await createQcController(root, r.ctx, r.hooks).onJob({ job_id: "job_1", state: "failed", error: { message: "disk full" } });
  assert.equal(r.toasts[0].tone, "error");
  assert.ok(!names(r.calls).includes("mediaDeliveryCheck"));
});

test("resolving a finding sends the finding id and the decision, and closing the page releases frame previews", async () => {
  const r = rig();
  r.ctx.state.creatorUi = { qcIndex: 0, frameUrls: {} };
  const qc = createQcController(root, r.ctx, r.hooks);
  await qc.loadFrames();
  await qc.resolve("dismissed_intentional");
  const resolve = r.calls.find((c) => c[0] === "mediaQcResolve");
  assert.equal(resolve[1], QC.qc_id);
  assert.equal(resolve[2].resolution, "dismissed_intentional");
  assert.ok(resolve[2].finding_id.startsWith("qc_") || resolve[2].finding_id.length > 0);
  qc.dispose();
  await new Promise((done) => setTimeout(done, 0));
  assert.ok(names(r.calls).includes("mediaPreviewClose"));
});

test("Export NLE sends one format, or all of them, with the plan and the delivery report", async () => {
  const r = rig();
  r.ctx.state.creatorUi = { qcId: "qc_1" };
  const exporter = createExportController(root, r.ctx, r.hooks);
  await exporter.exportNle("otio");
  await exporter.exportNle("all");
  const [one, all] = r.calls.filter((c) => c[0] === "mediaNleExport");
  assert.equal(one[1], "prj_1");
  assert.deepEqual(one[2].formats, ["otio"]);
  assert.equal(one[2].edit_plan_id, "ep_1");
  assert.equal(one[2].qc_id, "qc_1");
  assert.equal(all[2].formats, undefined);
  assert.equal(r.toasts.length, 2);
});

test("Queue drafts creates Studio drafts, never submits, schedules or publishes", async () => {
  const r = rig();
  r.ctx.state.creatorUi = { platforms: { youtube_short: true, instagram_reel: false, tiktok_video: true }, queueOpen: true };
  await createExportController(root, r.ctx, r.hooks).confirmQueue();
  const added = r.calls.filter((c) => c[0] === "studioItemAdd");
  assert.deepEqual(added.map((c) => c[2].platform).sort(), ["tiktok_video", "youtube_short"]);
  assert.deepEqual(added.map((c) => [c[2].platform, c[2].publish_mode]).sort(), [["tiktok_video", "inbox"], ["youtube_short", "dry_run"]], "drafts only: a dry run, or a TikTok inbox draft the person sends themselves");
  assert.ok(added.every((c) => c[2].media.path === QC.path), "the file that passed the delivery check is the file that is queued");
  assert.deepEqual(names(r.calls).filter((n) => /Item(Action|Submit|Schedule|Publish)/.test(n)), []);
  assert.equal(r.ctx.state.creatorUi.queueOpen, false);
});

test("Queue drafts with nothing selected says so instead of creating an empty plan", async () => {
  const r = rig();
  r.ctx.state.creatorUi = { platforms: { youtube_short: false, instagram_reel: false, tiktok_video: false } };
  await assert.rejects(() => createExportController(root, r.ctx, r.hooks).confirmQueue(), /at least one/i);
  assert.ok(!names(r.calls).includes("studioPlanCreate"));
});

test("Send changes passes the plan hash and only the changes the person made", async () => {
  const r = rig();
  r.ctx.state.creatorUi = { revise: { chapters: [{ at_us: 95_000_000, label: "Pricing" }] }, reviseOpen: true };
  await createPlanController(root, r.ctx, r.hooks).sendRevision(false);
  const revise = r.calls.find((c) => c[0] === "editPlanRevise");
  assert.equal(revise[2].base_plan_hash, PLAN.plan_hash);
  assert.equal(revise[2].approve_diff, false);
  assert.deepEqual(revise[2].changes, [{ op: "add_chapter", at_us: 95_000_000, label: "Pricing" }]);
  assert.equal(r.ctx.state.creatorUi.reviseOpen, false);
  assert.match(r.refreshes.at(-1), /^Plan updated: 1 segment will re-render, waiting for your approval\.$/);
});

test("a chapter-only change says no video needs to re-render", async () => {
  const r = rig({ editPlanRevise: async () => ({ diff: { affected_segments: [] } }) });
  r.ctx.state.creatorUi = { revise: { chapters: [{ at_us: 5_000_000, label: "Fixes" }] } };
  await createPlanController(root, r.ctx, r.hooks).sendRevision(true);
  assert.match(r.refreshes.at(-1), /^Plan updated: no video needs to re-render, you approved the difference\.$/);
});

test("Send changes with nothing changed is refused before the daemon is called", async () => {
  const r = rig();
  r.ctx.state.creatorUi = { revise: {} };
  await assert.rejects(() => createPlanController(root, r.ctx, r.hooks).sendRevision(true), /change something/i);
  assert.ok(!names(r.calls).includes("editPlanRevise"));
});

test("typing a script updates the line count and the Script row of the preflight list as you type", () => {
  const r = rig();
  const nodes = { "[data-start-lines]": { textContent: "" }, '[data-preflight="script"] small': { textContent: "" } };
  const fake = { querySelector: (selector) => nodes[selector] || null };
  r.ctx.state.creatorUi = { start: { selected: [], probes: {}, script: "", styleId: "" } };
  createStartController(fake, r.ctx, r.hooks).setScript("One.\nTwo.");
  assert.equal(nodes["[data-start-lines]"].textContent, "2 lines");
  assert.equal(nodes['[data-preflight="script"] small'].textContent, "2 lines, used for caption emphasis");
});

test("Queue drafts without a delivery check is refused", async () => {
  const r = rig();
  r.hooks.getQc = () => null;
  r.ctx.state.creatorUi = { platforms: { youtube_short: true } };
  await assert.rejects(() => createExportController(root, r.ctx, r.hooks).confirmQueue(), /delivery check/i);
  assert.ok(!names(r.calls).includes("studioPlanCreate"));
});
