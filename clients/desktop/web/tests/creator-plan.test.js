import test from "node:test";
import assert from "node:assert/strict";

import { renderPlanCard } from "../src/shell/views/creator-plan.js";
import { renderDeliveryCard, renderInspector } from "../src/shell/views/creator-qc.js";
import { renderExportToolbar, renderNleMenu } from "../src/shell/views/creator-export.js";
import { renderReviseDrawer } from "../src/shell/views/creator-revise.js";
import { renderQueueDialog } from "../src/shell/views/creator-queue.js";
import { PLAN, QC, SYNTHETIC_JOB } from "./creator-plan-fixtures.js";

const approved = { ...PLAN, state: "approved", approval: { state: "approved", bound_hash: "sha256:aa11" } };

test("a plan that needs the person says so, shows its numbers, and offers four decisions", () => {
  const html = renderPlanCard(PLAN, {});
  assert.match(html, /data-plan-card[^>]*data-plan-id="ep_1"[^>]*data-plan-phase="needs_you"/);
  assert.match(html, /<h2[^>]*>Review the edit plan before Studio cuts anything<\/h2>/);
  assert.match(html, /6 of 9/);
  assert.match(html, /1:52 out/);
  assert.match(html, /\$0\.40/);
  for (const action of ["approve-draft", "approve-render", "reject", "request-changes"]) {
    assert.match(html, new RegExp(`data-plan-action="${action}"`), action);
  }
  assert.match(html, /Hard-no check passed/);
  assert.match(html, /Draft renders at 480p first/);
  assert.match(html, /Nothing posts without you/);
  assert.match(html, /aria-labelledby="plan-title-ep_1"/);
  assert.match(html, /aria-expanded="true"/);
});

test("the details lists show real cuts, B-roll slots, Shorts and chapters", () => {
  const html = renderPlanCard(PLAN, {});
  assert.match(html, /filler words/);
  assert.match(html, /Launch pad timelapse/);
  assert.match(html, /Why it took ninety days/);
  assert.match(html, /Chapter 3/);
  const collapsed = renderPlanCard(PLAN, { planDetailsOpen: false });
  assert.match(collapsed, /aria-expanded="false"/);
  assert.match(collapsed, /<div class="plan-details"[^>]*hidden/);
});

test("a hard-no violation blocks approval and says why, but never blocks asking for changes", () => {
  const blocked = { ...PLAN, hard_no_audit: { passed: false, violations: [{ rule: "no_all_caps_captions", detail: "Caption 4 is all caps" }], warnings: [] } };
  const html = renderPlanCard(blocked, {});
  assert.match(html, /Hard-no check blocked/);
  assert.match(html, /Caption 4 is all caps/);
  assert.match(html, /data-plan-action="approve-draft"[^>]*disabled/);
  assert.match(html, /data-plan-action="approve-render"[^>]*disabled/);
  assert.doesNotMatch(html, /data-plan-action="request-changes"[^>]*disabled/);
});

test("draft-first off drops the 480p chip and a failed estimate says so instead of inventing a price", () => {
  const html = renderPlanCard({ ...PLAN, b_roll_slots: [{ slot_id: "x", source: "generated", label: "Sky" }] }, { draftFirst: false });
  assert.doesNotMatch(html, /Draft renders at 480p first/);
  assert.doesNotMatch(html, /data-plan-action="approve-draft"/);
  assert.match(html, /Estimate unavailable/);
});

test("an approved plan offers renders, a rejected plan says nothing was cut", () => {
  const ok = renderPlanCard(approved, {});
  assert.match(ok, /data-plan-phase="approved"/);
  assert.match(ok, /data-plan-action="render-draft"/);
  assert.match(ok, /data-plan-action="render-final"/);
  assert.doesNotMatch(ok, /data-plan-action="approve-render"/);
  const no = renderPlanCard({ ...PLAN, approval: { state: "denied" } }, {});
  assert.match(no, /data-plan-phase="rejected"/);
  assert.match(no, /You rejected this plan\. Nothing was cut\./);
  assert.match(no, /data-plan-action="request-changes"/);
});

test("the delivery card shows each measure, the flagged cuts, and what stops queueing", () => {
  const html = renderDeliveryCard(QC, SYNTHETIC_JOB, {});
  assert.match(html, /data-qc-card/);
  assert.match(html, /data-qc-metric="loudness"[^>]*data-state="pass"/);
  assert.match(html, /−13\.8 LUFS/);
  assert.match(html, /Synthetic media disclosed/);
  assert.match(html, /data-qc-finding="qc_001"/);
  assert.match(html, /Blocks delivery/);
  assert.match(html, /Dismissed/);
  assert.match(html, /Resolve 1 blocking finding to queue drafts/);
  assert.match(html, /data-qc-action="recheck"/);
  assert.match(html, /data-qc-action="open-report"/);
  assert.match(html, /data-plan-action="queue-drafts"[^>]*disabled/);
});

test("a clean delivery check lets the person queue drafts", () => {
  const clean = { ...QC, ready_for_delivery: true, ok: true, findings: [] };
  const html = renderDeliveryCard(clean, null, {});
  assert.match(html, /Ready for delivery/);
  assert.doesNotMatch(html, /data-plan-action="queue-drafts"[^>]*disabled/);
  assert.doesNotMatch(html, /Synthetic media disclosed/);
});

test("the frame inspector shows three frames, the evidence and the two honest answers", () => {
  const html = renderInspector(QC, { qcIndex: 0, frameUrls: { qc_001: "http://127.0.0.1:1/p/t/contact-0.png" } });
  assert.match(html, /role="dialog"[^>]*aria-modal="true"/);
  assert.match(html, /Finding 1 of 3/);
  assert.equal((html.match(/data-qc-frame=/g) || []).length, 3);
  assert.match(html, /contact-0\.png/);
  assert.match(html, /Confirm it is a defect/);
  assert.match(html, /Dismiss it\. It is intentional/);
  assert.match(html, /peak/i);
  assert.match(html, /data-qc-action="previous"/);
  assert.match(html, /data-qc-action="next"/);
  assert.match(html, /data-qc-action="confirm"/);
  assert.match(html, /data-qc-action="dismiss"/);
  const noFrames = renderInspector(QC, { qcIndex: 1 });
  assert.match(noFrames, /data-qc-frame="0"[^>]*data-loaded="false"/);
});

test("the toolbar keeps Render preset, Export NLE timeline and Export publish bundle together", () => {
  const html = renderExportToolbar({ project: { project_id: "prj_1" }, presetLabel: "YouTube 1080p" }, {});
  assert.match(html, /Render preset/);
  assert.match(html, /data-creator-action="open-nle-menu"[^>]*aria-haspopup="menu"/);
  assert.match(html, /Export NLE timeline/);
  assert.match(html, /Export publish bundle/);
  assert.match(html, /data-creator-action="export-bundle"/);
});

test("the NLE menu lists the three exporters with keys and the output folder", () => {
  const html = renderNleMenu({ outputDir: "exports/nle/launch-short" });
  assert.match(html, /role="menu"/);
  assert.equal((html.match(/role="menuitem"/g) || []).length, 4);
  assert.match(html, /DaVinci Resolve/);
  assert.match(html, /Premiere Pro/);
  assert.match(html, /OpenTimelineIO/);
  assert.match(html, /exports\/nle\/launch-short/);
  assert.match(html, /data-nle-format="otio"/);
});

test("the request-changes drawer lists the edits the daemon can take and two ways to send them", () => {
  const html = renderReviseDrawer(PLAN, { revise: { cuts: { seg_03: "drop" } } });
  assert.match(html, /role="dialog"/);
  assert.match(html, /data-revise-cut="seg_03"[^>]*value="drop"[^>]*checked/);
  assert.match(html, /data-revise-short="short_02"/);
  assert.match(html, /data-revise-broll="br_1"/);
  assert.match(html, /data-revise-shift="zm_01"/);
  assert.match(html, /data-revise-action="send"/);
  assert.match(html, /data-revise-action="send-approve"/);
  assert.match(html, /Send and approve the difference/);
});

test("the queue dialog names each draft and promises nothing posts on its own", () => {
  const html = renderQueueDialog({ drafts: [
    { id: "youtube_short", label: "YouTube Short", detail: "Private draft", when: "Tomorrow 9:00" },
    { id: "instagram_reel", label: "Instagram Reel", detail: "Draft", when: "Tomorrow 12:00" },
    { id: "tiktok_video", label: "TikTok inbox draft", detail: "Inbox", when: "Tomorrow 18:00" },
  ] });
  assert.match(html, /Queue 3 drafts\?/);
  assert.match(html, /Nothing posts automatically/);
  assert.match(html, /Each draft needs your approval in the calendar/);
  assert.match(html, /data-queue-action="confirm"/);
  assert.match(html, /role="dialog"[^>]*aria-modal="true"/);
});

test("the queue dialog names the file and warns when it is only a 480p test render", () => {
  const final = renderQueueDialog({ drafts: [], file: "renders/launch-final-x.mp4" });
  assert.match(final, /File: <span class="studio-mono">renders\/launch-final-x\.mp4<\/span>/);
  assert.doesNotMatch(final, /480p test render/);
  const draft = renderQueueDialog({ drafts: [], file: "renders/launch-draft-480p-x.mp4" });
  assert.match(draft, /This is a 480p test render\. Render the final before anything is posted\./);
});
