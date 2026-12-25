import test from "node:test";
import assert from "node:assert/strict";
import { renderStudioCard } from "../src/shell/views/chat-studio-card.js";
import { studioStage, studioIds, studioCalls } from "../src/shell/chat-studio-model.js";

const PLAN = {
  edit_plan_id: "ep_1",
  project_id: "prj_1",
  state: "awaiting_confirmation",
  revision: 2,
  plan_hash: "h1",
  approval: { state: "pending" },
  selected_takes: [{ kept: true }, { kept: true }, { kept: false }],
  cut_list: [
    { segment_id: "a", action: "keep", timeline_in_us: 0, timeline_out_us: 30_000_000 },
    { segment_id: "b", action: "drop", timeline_in_us: 30_000_000, timeline_out_us: 40_000_000 },
  ],
  b_roll_slots: [{ slot_id: "s", source: "generated", estimated_cost_usd: 0.4 }],
  chapter_markers: [{ at_us: 0, label: "Intro" }],
  proposed_shorts: [{ short_id: "x", start_us: 0, end_us: 1_000_000 }],
  hard_no_audit: { passed: true, violations: [] },
};
const APPROVED = { ...PLAN, state: "approved", approval: { state: "approved" } };
const NONE = { ids: studioIds([]), calls: studioCalls([]) };
const stage = (extra) => studioStage({ ...NONE, ids: { ...NONE.ids, planId: "ep_1" }, run: { terminal: true }, ...extra });
const CTX = { assistant: "Studio", fileName: "launch-cut.mp4", stem: "launch-cut", draftNumber: 2, ui: {} };

const DRAFT_JOB = { job_id: "j1", state: "completed", output: "renders/launch-cut-draft-480p-x.mp4", verification: { duration_us: 34_000_000 } };
const FINAL_JOB = { job_id: "j2", state: "completed", output: "renders/launch-cut-final-x.mp4", total_us: 34_000_000 };
const QC_OK = {
  qc_id: "qc_1", path: "renders/launch-cut-draft-480p-x.mp4", ready_for_delivery: true,
  checks_run: ["ebur128_loudness", "sync"], sync_offset_ms: 12, loudness: { integrated_lufs: -14.1, true_peak_dbtp: -2.0 },
  findings: [{ finding_id: "f1", kind: "loudness_violation", severity: "warn", at_us: 26_400_000, detail: "Peaks 0.8 dB over", resolution: "pending" }],
};
const QC_BLOCK = {
  ...QC_OK, ready_for_delivery: false,
  findings: [{ finding_id: "f2", kind: "frozen_frame", severity: "block", at_us: 17_000_000, detail: "Same picture for 1.2 s", resolution: "pending" }],
};

test("nothing is drawn when there is no stage", () => {
  assert.equal(renderStudioCard(null, CTX), "");
});

test("the working card names the real step, the step count and has a stop", () => {
  const html = renderStudioCard(stage({ plan: null, calls: studioCalls([]), ids: studioIds([]), run: { terminal: false } }), CTX) || "";
  assert.equal(html, "", "no tools called yet means nothing to say");
  const calls = [{ tool: "media_project_create", ok: true, seconds: 4 }];
  const working = studioStage({ ids: { ...NONE.ids, projectId: "prj_1" }, calls, plan: null, job: null, qc: null, run: { terminal: false } });
  const card = renderStudioCard(working, CTX);
  assert.match(card, /Studio is planning the cut/);
  assert.match(card, /Step 2 of 5/);
  assert.match(card, /data-studio-action="stop"/);
  assert.match(card, /role="progressbar"[^>]*aria-valuenow="20"/);
  assert.match(card, /Looked at your clip/);
});

test("a render in flight shows its percent and is named as a draft", () => {
  const job = { job_id: "j1", state: "running", percent: 50, output: "renders/launch-cut-draft-480p-x.mp4" };
  const card = renderStudioCard(stage({ plan: APPROVED, job }), CTX);
  assert.match(card, /Studio is rendering a 480p draft/);
  assert.match(card, /Step 4 of 5 · 50%/);
  assert.match(card, /aria-valuenow="70"/);
});

test("the plan card shows the plan's own numbers and the person's three decisions", () => {
  const card = renderStudioCard(stage({ plan: PLAN }), CTX);
  assert.match(card, /Studio is ready to cut launch-cut\.mp4/);
  assert.match(card, /The plan · version 2/);
  assert.match(card, /<dd>2 of 3<\/dd><dt>clips kept/);
  assert.match(card, /<dd>1<\/dd><dt>cut · 0:10 shorter/);
  assert.match(card, /Generated B-roll costs about \$0\.40\. You see a 480p draft first\./);
  assert.match(card, /Est\. \$0\.40/);
  assert.match(card, /Nothing on your hard-no list/);
  for (const action of ["approve-draft", "approve-render", "reject", "open-studio"]) {
    assert.match(card, new RegExp(`data-studio-action="${action}"`));
  }
  assert.doesNotMatch(card, /looks-good/);
});

test("a plan that breaks a hard-no rule cannot be approved from the card", () => {
  const blocked = { ...PLAN, hard_no_audit: { passed: false, violations: [{ rule: "no_all_caps_captions", detail: "Captions are in all caps" }] } };
  const card = renderStudioCard(stage({ plan: blocked }), CTX);
  assert.match(card, /Blocked by your hard-no list/);
  assert.match(card, /Captions are in all caps/);
  assert.match(card, /data-studio-action="approve-draft"[^>]* disabled/);
  assert.match(card, /data-studio-action="approve-render"[^>]* disabled/);
  assert.doesNotMatch(card, /data-studio-action="reject"[^>]* disabled/);
});

test("with 480p first turned off the card offers one approval", () => {
  const card = renderStudioCard(stage({ plan: PLAN }), { ...CTX, ui: { draftFirst: false } });
  assert.doesNotMatch(card, /approve-draft/);
  assert.doesNotMatch(card, /480p first/);
  assert.match(card, /data-studio-action="approve-render" data-icon|data-studio-action="approve-render"/);
});

test("details can be hidden and the toggle says what it will do", () => {
  const card = renderStudioCard(stage({ plan: PLAN }), { ...CTX, ui: { detailsOpen: false } });
  assert.match(card, /aria-expanded="false"[^>]*>Show details/);
  assert.match(card, /id="sc-plan-panel" hidden/);
});

test("an approved plan with no render offers a draft and a final", () => {
  const card = renderStudioCard(stage({ plan: APPROVED }), CTX);
  assert.match(card, /You approved the plan for launch-cut\.mp4/);
  assert.match(card, /render-draft/);
  assert.match(card, /render-final/);
});

test("a rejected plan and a stopped card are one line in the thread", () => {
  const rejected = renderStudioCard(stage({ plan: { ...PLAN, approval: { state: "denied" } } }), CTX);
  assert.match(rejected, /You rejected the plan\. Nothing was cut\./);
  assert.doesNotMatch(rejected, /<hutch-button[^>]*approve/);
  const stopped = renderStudioCard(stage({ plan: APPROVED, job: DRAFT_JOB, dismissed: new Set(["ep_1:h1"]) }), CTX);
  assert.match(stopped, /You stopped here\. launch-cut\.mp4 stays in Video studio\./);
});

test("a failed render shows the daemon's reason and a way to try the same render again", () => {
  const job = { ...FINAL_JOB, state: "failed", error: { message: "encoder crashed" } };
  const card = renderStudioCard(stage({ plan: APPROVED, job }), CTX);
  assert.match(card, /encoder crashed/);
  assert.match(card, /data-studio-action="render-final"/);
});

test("a checked draft asks 'Is this the one?' and its chips and look come from the report", () => {
  const card = renderStudioCard(stage({ plan: APPROVED, job: DRAFT_JOB, qc: QC_OK }), CTX);
  assert.match(card, /launch-cut, draft 2/);
  assert.match(card, /480p draft · 0:34/);
  assert.match(card, /Took out 1 section, 0:10 shorter\./);
  assert.match(card, /Kept 2 of 3 takes\./);
  assert.match(card, /In sync/);
  assert.match(card, /Sound −14\.1 LUFS/);
  assert.match(card, /Loudness off target at 0:26/);
  assert.match(card, /data-studio-action="looks-good"/);
  assert.match(card, /data-studio-action="change"/);
  assert.match(card, /data-studio-action="stop"/);
  assert.match(card, /Nothing posts without you\./);
  assert.match(card, /data-say="Make it shorter"/);
  assert.match(card, /data-say="Also make a Reels version"/);
});

test("an unchecked draft says so, and offers to check instead of claiming it is fine", () => {
  const card = renderStudioCard(stage({ plan: APPROVED, job: DRAFT_JOB, qc: null }), CTX);
  assert.match(card, /Not checked yet/);
  assert.match(card, /data-studio-action="check-now"/);
  assert.doesNotMatch(card, /In sync|Sound −/);
});

test("a render that is labelled synthetic says so", () => {
  const job = { ...DRAFT_JOB, summary: { contains_synthetic_media: true } };
  assert.match(renderStudioCard(stage({ plan: APPROVED, job, qc: QC_OK }), CTX), /AI clip, labelled/);
});

test("the delivery card puts the blocking finding first and says what it blocks", () => {
  const card = renderStudioCard(stage({ plan: APPROVED, job: FINAL_JOB, qc: { ...QC_BLOCK, path: "renders/launch-cut-final-x.mp4" } }), CTX);
  assert.match(card, /Delivery check · launch-cut-final-x\.mp4/);
  assert.match(card, /2 checks run · final render/);
  assert.match(card, /1 blocks delivery/);
  assert.match(card, /Frozen frame at 0:17/);
  assert.match(card, /Same picture for 1\.2 s/);
  assert.match(card, /data-studio-action="open-check"/);
  assert.match(card, /Inspect frozen frame/);
  assert.match(card, /data-finding-id="f2"/);
  assert.match(card, /Check again/);
  assert.match(card, /qc-metric/);
});

test("a delivery card with nothing wrong says it is ready and offers no inspect", () => {
  const ready = { ...QC_OK, findings: [] };
  const card = renderStudioCard(stage({ plan: APPROVED, job: FINAL_JOB, qc: ready }), CTX);
  assert.match(card, /Ready for delivery/);
  assert.doesNotMatch(card, /Inspect /);
});

test("text from the plan, the file and the daemon is escaped", () => {
  const evil = { ...PLAN, hard_no_audit: { passed: false, violations: [{ detail: "<img src=x onerror=alert(1)>" }] } };
  const card = renderStudioCard(stage({ plan: evil }), { ...CTX, fileName: "<b>x</b>.mp4" });
  assert.doesNotMatch(card, /<img src=x/);
  assert.doesNotMatch(card, /<b>x<\/b>/);
  assert.match(card, /&lt;b&gt;x&lt;\/b&gt;\.mp4/);
});

test("no card state ever contains a button that publishes, queues or posts", () => {
  const cards = [
    renderStudioCard(stage({ plan: PLAN }), CTX),
    renderStudioCard(stage({ plan: APPROVED, job: DRAFT_JOB, qc: QC_OK }), CTX),
    renderStudioCard(stage({ plan: APPROVED, job: FINAL_JOB, qc: QC_OK }), CTX),
  ];
  for (const card of cards) assert.doesNotMatch(card, /publish|queue-drafts|schedule|submit/i);
});
