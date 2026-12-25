import assert from "node:assert/strict";
import test from "node:test";

import { projectWithOpenPlan } from "../src/shell/creator-plan-actions.js";
import { loadCreatorScreen } from "../src/shell/screens-studio.js";
import { PLAN } from "./creator-plan-fixtures.js";

const projects = [{ project_id: "prj_old", name: "old.mp4" }, { project_id: "prj_new", name: "new.mp4" }];
const waiting = { ...PLAN, edit_plan_id: "ep_w", project_id: "prj_new", created_at: "2026-12-24T10:00:00Z", state: "awaiting_confirmation", approval: { state: "pending" } };
const approved = { ...PLAN, edit_plan_id: "ep_a", project_id: "prj_old", created_at: "2026-12-24T11:00:00Z", state: "approved", approval: { state: "approved" } };

function stubApi(extra = {}) {
  const calls = [];
  const wrap = (name, value) => (...args) => { calls.push(name); return Promise.resolve(typeof value === "function" ? value(...args) : value); };
  return {
    calls,
    mediaStatus: wrap("mediaStatus", { available: true }),
    mediaProjectsList: wrap("mediaProjectsList", projects),
    mediaJobsList: wrap("mediaJobsList", []),
    mediaWorkspaceVideos: wrap("mediaWorkspaceVideos", []),
    mediaProjectGet: wrap("mediaProjectGet", (id) => ({ ...projects.find((p) => p.project_id === id), canvas: { width: 1080, height: 1920 }, assets: [], tracks: [], revision: 1 })),
    editPlansList: wrap("editPlansList", [approved, waiting]),
    mediaQcGet: wrap("mediaQcGet", null),
    creatorPreflight: wrap("creatorPreflight", { ok: true }),
    styleProfilesList: wrap("styleProfilesList", []),
    ...extra,
  };
}

test("the project whose plan is waiting for you is the one that opens", () => {
  assert.equal(projectWithOpenPlan([approved, waiting], projects), "prj_new");
  assert.equal(projectWithOpenPlan([approved], projects), "");
  assert.equal(projectWithOpenPlan([{ ...waiting, project_id: "gone" }], projects), "", "a plan for a project that no longer exists is ignored");
  assert.equal(projectWithOpenPlan(null, projects), "");
});

test("opening the Video studio lands on the waiting plan and shows it", async () => {
  const api = stubApi();
  const state = { preferences: { creator: { draft_first: true } } };
  const { data, html } = await loadCreatorScreen({ query: null }, api, state);
  assert.equal(data.creator.activeProject.project_id, "prj_new");
  assert.equal(data.creator.plan.edit_plan_id, "ep_w");
  assert.match(html, /data-plan-card/);
  assert.match(html, /data-plan-phase="needs_you"/);
});

test("once the plan is approved the studio stays on that project instead of jumping to the first one", async () => {
  const api = stubApi();
  const state = { creatorUi: {} };
  await loadCreatorScreen({ query: null }, api, state);
  assert.equal(state.creatorUi.selectedProjectId, "prj_new");
  const decided = stubApi({ editPlansList: () => Promise.resolve([{ ...waiting, state: "approved", approval: { state: "approved" } }]) });
  const { data } = await loadCreatorScreen({ query: null }, decided, state);
  assert.equal(data.creator.activeProject.project_id, "prj_new");
  assert.equal(data.creator.plan.state, "approved");
});

test("a project the person picked is kept even when another plan is waiting", async () => {
  const api = stubApi();
  const state = { creatorUi: { selectedProjectId: "prj_old" } };
  const { data } = await loadCreatorScreen({ query: null }, api, state);
  assert.equal(data.creator.activeProject.project_id, "prj_old");
  assert.equal(data.creator.plan.edit_plan_id, "ep_a");
});

test("opening the studio costs one read of each thing and does not ask for the tools check or styles", async () => {
  const api = stubApi();
  await loadCreatorScreen({ query: null }, api, { creatorUi: {} });
  assert.equal(api.calls.filter((c) => c === "editPlansList").length, 1);
  assert.ok(!api.calls.includes("creatorPreflight"), "the tools check only runs on the start page or when the tools look unavailable");
  assert.ok(!api.calls.includes("styleProfilesList"));
});

test("the start page asks for the tools check and the styles; a failed plans read shows an error, not an empty studio", async () => {
  const api = stubApi({ editPlansList: () => Promise.reject(new Error("daemon down")) });
  const { data } = await loadCreatorScreen({ query: null }, api, { creatorUi: { mode: "start" } });
  assert.ok(api.calls.includes("creatorPreflight") && api.calls.includes("styleProfilesList"));
  assert.match(data.creator.errors.plans || "", /daemon down/);
  const screen = await loadCreatorScreen({ query: null }, stubApi({ editPlansList: () => Promise.reject(new Error("daemon down")) }), {});
  assert.match(screen.html, /role="alert"[^>]*>\s*<strong>Studio could not load the edit plan\./);
  assert.match(screen.html, /daemon down\. Nothing was changed\./);
});
