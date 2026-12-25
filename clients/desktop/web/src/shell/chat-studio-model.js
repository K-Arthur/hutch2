import { findingRows, planPhase, planStats, qcSummary } from "./views/creator-plan-model.js";

// What the Studio card in a chat shows, decided from three honest sources: the
// run's own transcript (which tools it called and what they returned), and the
// plan, render and delivery report the daemon holds right now. Nothing here
// keeps a copy of a count, a cost or a verdict.

const PREFIX = "hutch.";
const STUDIO_TOOLS = new Set([
  "media_probe", "media_analyze", "media_project_create", "media_project_get", "media_timeline_apply",
  "media_timeline_undo", "media_render_preview", "media_render_final", "media_job_status", "media_job_cancel",
  "media_verify", "media_thumbnail", "video_tool_preflight", "style_profile_get", "style_profile_save",
  "style_profile_confirm", "style_analyze", "media_normalize_vfr", "media_sync_multicam", "media_match_script",
  "edit_plan_create", "edit_plan_get", "edit_plan_revise", "cut_and_render", "media_nle_export",
  "delivery_check", "delivery_check_resolve",
]);
const LOOKED = new Set(["media_probe", "media_analyze", "media_project_create", "video_tool_preflight", "media_match_script"]);
const FINAL_STATES = new Set(["completed", "failed", "cancelled"]);
const EMPTY = { projectId: "", planId: "", jobId: "", qcId: "", output: "" };

function studioTool(name) {
  const bare = String(name || "").startsWith(PREFIX) ? String(name).slice(PREFIX.length) : "";
  return STUDIO_TOOLS.has(bare) ? bare : "";
}

function parse(output) {
  try {
    const value = JSON.parse(output);
    return value && typeof value === "object" ? value : null;
  } catch {
    // A tool that answered in prose has no ids to give; that is not an error.
    return null;
  }
}

function take(ids, source) {
  if (!source) return;
  const set = (key, value) => {
    if (typeof value === "string" && value) ids[key] = value;
  };
  set("projectId", source.project_id);
  set("planId", source.edit_plan_id);
  set("jobId", source.job_id || source.job?.job_id);
  set("qcId", source.qc_id);
  set("output", source.output || source.path);
}

/** The project, plan, render and report this run has worked on, newest last. */
export function studioIds(records) {
  const ids = { ...EMPTY };
  for (const record of Array.isArray(records) ? records : []) {
    const payload = record?.payload || {};
    if (!studioTool(payload.tool_name)) continue;
    if (record.type === "tool.proposed") take(ids, payload.raw_input?.arguments);
    if (record.type === "tool.executed") take(ids, parse(payload.result?.output));
  }
  return ids;
}

function seconds(from, to) {
  const start = Date.parse(from);
  const end = Date.parse(to);
  return Number.isFinite(start) && Number.isFinite(end) && end >= start ? Math.round((end - start) / 1000) : null;
}

/** The Studio tools the run has finished calling, in order. */
export function studioCalls(records) {
  const calls = [];
  for (const record of Array.isArray(records) ? records : []) {
    const payload = record?.payload || {};
    const tool = studioTool(payload.tool_name);
    if (record?.type !== "tool.executed" || !tool) continue;
    calls.push({ tool, ok: payload.status === "completed", seconds: seconds(payload.started_at, payload.ended_at), seq: record.run_seq });
  }
  return calls;
}

/** The sections the plan takes out, and how much shorter that makes the video. */
export function planCuts(plan) {
  const dropped = (plan?.cut_list || []).filter((cut) => cut.action === "drop" || cut.action === "cut");
  const removedUs = dropped.reduce((sum, cut) => sum + Math.max(0, Number(cut.timeline_out_us || 0) - Number(cut.timeline_in_us || 0)), 0);
  return { dropped: dropped.length, removedUs };
}

export function jobKind(job) {
  return /-draft-480p-/.test(String(job?.output || "")) ? "draft" : "final";
}

export function newestJobFor(jobs, projectId) {
  const mine = (Array.isArray(jobs) ? jobs : []).filter((job) => job.project_id === projectId);
  mine.sort((a, b) => String(b.created_at || "").localeCompare(String(a.created_at || "")));
  return mine[0] || null;
}

const LABELS = ["Looked at your clip", "Planned the cut", "You approved the plan", null, "Checking sound, sync and the safe zone"];
const TITLES = ["looking at your clip", "planning the cut", "waiting for your approval", null, "checking sound, sync and the safe zone"];

/** Five steps, the first one not yet done is the one running. */
export function workingSteps({ looked, planned, approved, rendered, checked, kind = "draft", seconds: taken = [] }) {
  const render = kind === "final" ? "Rendering the final" : "Rendering a 480p draft";
  const done = [looked ?? planned, planned, approved, rendered, checked].map(Boolean);
  const active = done.indexOf(false);
  return done.map((flag, index) => ({
    label: index === 3 ? render : approved || index !== 2 ? LABELS[index] : "Waiting for your approval",
    state: flag ? "done" : index === active ? "active" : "todo",
    seconds: taken[index] ?? null,
  }));
}

function working(plan, ids, calls, job, run) {
  const kind = jobKind(job);
  const called = (tool) => calls.some((call) => call.tool === tool && call.ok);
  const approved = plan ? planPhase(plan) === "approved" : false;
  const rendered = job?.state === "completed";
  const steps = workingSteps({
    looked: Boolean(plan) || calls.some((call) => LOOKED.has(call.tool)),
    planned: Boolean(plan) || called("edit_plan_create"),
    approved,
    rendered,
    checked: false,
    kind,
    seconds: [null, calls.find((call) => call.tool === "edit_plan_create")?.seconds ?? null],
  });
  const stepNumber = steps.findIndex((step) => step.state === "active") + 1;
  const title = job && !rendered ? `rendering ${kind === "final" ? "the final" : "a 480p draft"}` : TITLES[stepNumber - 1] || "working";
  return { kind: "working", title, steps, stepNumber, percent: Number.isFinite(Number(job?.percent)) ? Number(job.percent) : null, active: !run?.terminal, ids };
}

function checkedStage(base, plan, job, qc) {
  const summary = qc ? qcSummary(qc, job) : null;
  const common = { ...base, plan, job, qc: summary, findings: qc ? findingRows(qc) : [], qcId: qc?.qc_id || "", checks: (qc?.checks_run || []).length, checked: Boolean(qc), synthetic: summary?.synthetic ?? null };
  if (jobKind(job) === "final" || (summary && summary.blocking > 0)) return { ...common, kind: "delivery" };
  return { ...common, kind: "draft" };
}

export function stoppedKey(plan) {
  return `${plan?.edit_plan_id || ""}:${plan?.plan_hash || ""}`;
}

/** The card to draw, or null when the run never touched the video tools. */
export function studioStage({ ids, calls, plan, job, qc, run, dismissed = new Set() }) {
  const touched = (calls || []).length > 0 || Object.values(ids || {}).some(Boolean);
  if (!touched && !plan) return null;
  const base = { ids, stats: plan ? planStats(plan) : null };
  if (!plan) return run?.terminal ? null : working(null, ids, calls || [], job, run);
  const phase = planPhase(plan);
  if (phase === "rejected") return { ...base, kind: "rejected", plan };
  if (dismissed.has(stoppedKey(plan))) return { ...base, kind: "stopped", plan };
  if (phase === "needs_you") return { ...base, kind: "plan", plan };
  if (!job) return { ...base, kind: "approved", plan };
  if (!FINAL_STATES.has(job.state)) return { ...working(plan, ids, calls || [], job, run), plan, job };
  if (job.state !== "completed") return { ...base, kind: "failed", plan, job, message: job.error?.message || `The render ${job.state}.` };
  return checkedStage(base, plan, job, qc);
}
