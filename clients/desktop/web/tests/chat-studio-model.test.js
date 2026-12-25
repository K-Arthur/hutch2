import test from "node:test";
import assert from "node:assert/strict";
import {
  studioCalls,
  studioIds,
  studioStage,
  workingSteps,
  jobKind,
  newestJobFor,
} from "../src/shell/chat-studio-model.js";

const PLAN = {
  edit_plan_id: "ep_1",
  project_id: "prj_1",
  state: "awaiting_confirmation",
  approval: { state: "pending" },
  plan_hash: "h1",
  cut_list: [{ segment_id: "s1", action: "keep", timeline_in_us: 0, timeline_out_us: 4_000_000 }],
  hard_no_audit: { passed: true, violations: [] },
};
const APPROVED = { ...PLAN, state: "approved", approval: { state: "approved" } };

function executed(tool, output, seq, extra = {}) {
  return {
    type: "tool.executed",
    run_seq: seq,
    payload: {
      tool_name: `hutch.${tool}`,
      status: extra.status || "completed",
      started_at: extra.startedAt || "2026-12-25T09:00:00Z",
      ended_at: extra.endedAt || "2026-12-25T09:00:04Z",
      result: { output: typeof output === "string" ? output : JSON.stringify(output) },
    },
  };
}

function proposed(tool, args, seq) {
  return { type: "tool.proposed", run_seq: seq, payload: { tool_name: `hutch.${tool}`, raw_input: { arguments: args } } };
}

const RECORDS = [
  proposed("media_project_create", { name: "launch" }, 1),
  executed("media_project_create", { project_id: "prj_1" }, 2),
  executed("edit_plan_create", { edit_plan_id: "ep_1", project_id: "prj_1" }, 4),
  { type: "message.delta", run_seq: 5, payload: { text: "done" } },
];

test("the ids a run touched are read from what its tools returned and were asked", () => {
  assert.deepEqual(studioIds(RECORDS), { projectId: "prj_1", planId: "ep_1", jobId: "", qcId: "", output: "" });
  const later = [
    ...RECORDS,
    proposed("cut_and_render", { edit_plan_id: "ep_1", output: "renders/launch-draft-480p-x.mp4" }, 6),
    executed("cut_and_render", { job: { job_id: "job-9" } }, 7),
    executed("delivery_check", { qc_id: "qc_4", path: "renders/launch-draft-480p-x.mp4" }, 9),
  ];
  assert.deepEqual(studioIds(later), {
    projectId: "prj_1", planId: "ep_1", jobId: "job-9", qcId: "qc_4", output: "renders/launch-draft-480p-x.mp4",
  });
});

test("output that is not JSON, or from a tool that is not Studio's, contributes nothing", () => {
  const records = [
    executed("media_project_create", "not json at all", 1),
    { type: "tool.executed", run_seq: 2, payload: { tool_name: "shell", result: { output: '{"project_id":"x"}' } } },
    executed("web_search", { project_id: "nope" }, 3),
  ];
  assert.deepEqual(studioIds(records), { projectId: "", planId: "", jobId: "", qcId: "", output: "" });
  assert.deepEqual(studioIds(null), { projectId: "", planId: "", jobId: "", qcId: "", output: "" });
});

test("Studio's calls are listed in order with their outcome and how long each took", () => {
  const calls = studioCalls([
    executed("media_project_create", {}, 2, { endedAt: "2026-12-25T09:00:03Z" }),
    executed("edit_plan_create", {}, 4, { status: "failed", startedAt: "2026-12-25T09:00:03Z", endedAt: "2026-12-25T09:00:24Z" }),
  ]);
  assert.deepEqual(calls.map((c) => [c.tool, c.ok, c.seconds]), [
    ["media_project_create", true, 3],
    ["edit_plan_create", false, 21],
  ]);
});

test("nothing is shown for a run that never touched the video tools", () => {
  assert.equal(studioStage({ ids: studioIds([]), calls: [], plan: null, job: null, qc: null, run: { terminal: true } }), null);
});

test("a run still working before it has a plan shows the steps it has finished", () => {
  const ids = studioIds([executed("media_project_create", { project_id: "prj_1" }, 2)]);
  const calls = studioCalls([executed("media_project_create", { project_id: "prj_1" }, 2)]);
  const stage = studioStage({ ids, calls, plan: null, job: null, qc: null, run: { terminal: false } });
  assert.equal(stage.kind, "working");
  assert.equal(stage.title, "planning the cut");
  assert.deepEqual(stage.steps.map((s) => s.state), ["done", "active", "todo", "todo", "todo"]);
  assert.equal(stage.stepNumber, 2);
});

test("a plan the person has not approved is the card that needs them, even while the run is still open", () => {
  const stage = studioStage({ ids: studioIds(RECORDS), calls: studioCalls(RECORDS), plan: PLAN, job: null, qc: null, run: { terminal: false } });
  assert.equal(stage.kind, "plan");
  assert.equal(stage.plan.edit_plan_id, "ep_1");
});

test("a rejected plan is reported plainly and offers nothing to render", () => {
  const rejected = { ...PLAN, approval: { state: "denied" } };
  const stage = studioStage({ ids: studioIds(RECORDS), calls: [], plan: rejected, job: null, qc: null, run: { terminal: true } });
  assert.equal(stage.kind, "rejected");
});

test("an approved plan with no render yet offers the two renders", () => {
  const stage = studioStage({ ids: studioIds(RECORDS), calls: [], plan: APPROVED, job: null, qc: null, run: { terminal: true } });
  assert.equal(stage.kind, "approved");
});

test("a render in flight is working, with its progress, and the last step is the one running", () => {
  const job = { job_id: "job-9", state: "running", percent: 42, output: "renders/launch-draft-480p-x.mp4" };
  const stage = studioStage({ ids: studioIds(RECORDS), calls: studioCalls(RECORDS), plan: APPROVED, job, qc: null, run: { terminal: true } });
  assert.equal(stage.kind, "working");
  assert.equal(stage.title, "rendering a 480p draft");
  assert.equal(stage.percent, 42);
  assert.deepEqual(stage.steps.map((s) => s.state), ["done", "done", "done", "active", "todo"]);
});

test("a final render in flight is named as the final", () => {
  const job = { job_id: "job-9", state: "queued", percent: 0, output: "renders/launch-final-x.mp4" };
  const stage = studioStage({ ids: studioIds(RECORDS), calls: [], plan: APPROVED, job, qc: null, run: { terminal: true } });
  assert.equal(stage.title, "rendering the final");
});

test("a render that failed says so, with the reason the daemon gave", () => {
  const job = { job_id: "job-9", state: "failed", output: "renders/launch-draft-480p-x.mp4", error: { message: "encoder crashed" } };
  const stage = studioStage({ ids: studioIds(RECORDS), calls: [], plan: APPROVED, job, qc: null, run: { terminal: true } });
  assert.equal(stage.kind, "failed");
  assert.equal(stage.message, "encoder crashed");
});

const DONE_DRAFT = { job_id: "job-9", state: "completed", output: "renders/launch-draft-480p-x.mp4", percent: 100 };
const DONE_FINAL = { job_id: "job-10", state: "completed", output: "renders/launch-final-x.mp4", percent: 100 };

test("a finished draft that has not been checked asks to be checked and does not guess", () => {
  const stage = studioStage({ ids: studioIds(RECORDS), calls: [], plan: APPROVED, job: DONE_DRAFT, qc: null, run: { terminal: true } });
  assert.equal(stage.kind, "draft");
  assert.equal(stage.checked, false);
});

test("a checked draft with no blocking finding asks 'Is this the one?'", () => {
  const qc = { qc_id: "qc_1", ready_for_delivery: true, findings: [{ finding_id: "f1", kind: "loudness_violation", severity: "warn", at_us: 26_400_000, resolution: "pending" }] };
  const stage = studioStage({ ids: studioIds(RECORDS), calls: [], plan: APPROVED, job: DONE_DRAFT, qc, run: { terminal: true } });
  assert.equal(stage.kind, "draft");
  assert.equal(stage.checked, true);
  assert.equal(stage.qc.ready, true);
});

test("a blocking finding on a draft moves the card to the delivery check", () => {
  const qc = { qc_id: "qc_1", ready_for_delivery: false, findings: [{ finding_id: "f1", kind: "frozen_frame", severity: "block", at_us: 17_000_000, resolution: "pending" }] };
  const stage = studioStage({ ids: studioIds(RECORDS), calls: [], plan: APPROVED, job: DONE_DRAFT, qc, run: { terminal: true } });
  assert.equal(stage.kind, "delivery");
  assert.equal(stage.qc.blocking, 1);
});

test("a finished final always shows the delivery check, ready or not", () => {
  const ready = { qc_id: "qc_2", ready_for_delivery: true, findings: [] };
  assert.equal(studioStage({ ids: studioIds(RECORDS), calls: [], plan: APPROVED, job: DONE_FINAL, qc: ready, run: { terminal: true } }).kind, "delivery");
  assert.equal(studioStage({ ids: studioIds(RECORDS), calls: [], plan: APPROVED, job: DONE_FINAL, qc: null, run: { terminal: true } }).kind, "delivery");
});

test("a card the person stopped is hidden until the plan changes", () => {
  const dismissed = new Set(["ep_1:h1"]);
  const stage = studioStage({ ids: studioIds(RECORDS), calls: [], plan: APPROVED, job: DONE_DRAFT, qc: null, run: { terminal: true }, dismissed });
  assert.equal(stage.kind, "stopped");
  const changed = { ...APPROVED, plan_hash: "h2" };
  assert.equal(studioStage({ ids: studioIds(RECORDS), calls: [], plan: changed, job: DONE_DRAFT, qc: null, run: { terminal: true }, dismissed }).kind, "draft");
});

test("a draft is told from a final by the name the render gave its output", () => {
  assert.equal(jobKind({ output: "renders/a-draft-480p-x.mp4" }), "draft");
  assert.equal(jobKind({ output: "renders/a-final-x.mp4" }), "final");
  assert.equal(jobKind({ output: "" }), "final");
  assert.equal(jobKind(null), "final");
});

test("the newest render for a project is the one the card follows", () => {
  const jobs = [
    { job_id: "a", project_id: "prj_1", created_at: "2026-12-25T09:00:00Z", state: "completed" },
    { job_id: "b", project_id: "prj_1", created_at: "2026-12-25T09:10:00Z", state: "running" },
    { job_id: "c", project_id: "prj_2", created_at: "2026-12-25T09:20:00Z", state: "running" },
  ];
  assert.equal(newestJobFor(jobs, "prj_1").job_id, "b");
  assert.equal(newestJobFor(jobs, "prj_9"), null);
  assert.equal(newestJobFor(null, "prj_1"), null);
});

test("working steps name the real step, never a fixed script", () => {
  const steps = workingSteps({ planned: true, approved: true, rendered: false, checked: false });
  assert.deepEqual(steps.map((s) => s.label), [
    "Looked at your clip",
    "Planned the cut",
    "You approved the plan",
    "Rendering a 480p draft",
    "Checking sound, sync and the safe zone",
  ]);
});
