import test from "node:test";
import assert from "node:assert/strict";

import {
  planPhase,
  planStats,
  clock,
  qcSummary,
  findingRows,
  reviseChanges,
  nleFormats,
} from "../src/shell/views/creator-plan-model.js";
import { PLAN, QC, SYNTHETIC_JOB } from "./creator-plan-fixtures.js";

test("a plan waits for the person until approval is bound, and a denial stays visible", () => {
  assert.equal(planPhase(PLAN), "needs_you");
  assert.equal(planPhase({ ...PLAN, state: "approved", approval: { state: "approved" } }), "approved");
  assert.equal(planPhase({ ...PLAN, approval: { state: "denied" } }), "rejected");
  assert.equal(planPhase(null), "none");
});

test("plan numbers come from the plan itself and a missing cost is never invented", () => {
  const stats = planStats(PLAN);
  assert.deepEqual(
    { kept: stats.takesKept, total: stats.takesTotal, cuts: stats.cuts, shorts: stats.shorts, chapters: stats.chapters, broll: stats.brollSlots },
    { kept: 6, total: 9, cuts: 4, shorts: 3, chapters: 5, broll: 2 },
  );
  assert.equal(stats.outUs, 112_000_000);
  assert.equal(clock(stats.outUs), "1:52");
  assert.equal(stats.generatedUsd, 0.4);
  const bare = planStats({ ...PLAN, b_roll_slots: [{ slot_id: "x", source: "generated" }] });
  assert.equal(bare.generatedUsd, null, "a generated slot with no estimate has no cost");
  assert.equal(planStats({ ...PLAN, b_roll_slots: [] }).generatedUsd, 0);
});

test("a short with enabled=false does not count", () => {
  const plan = { ...PLAN, proposed_shorts: PLAN.proposed_shorts.map((s, i) => (i === 0 ? { ...s, enabled: false } : s)) };
  assert.equal(planStats(plan).shorts, 2);
});

test("delivery check summary reads sync, loudness, true peak, and what blocks", () => {
  const summary = qcSummary(QC, SYNTHETIC_JOB);
  assert.equal(summary.ready, false);
  assert.equal(summary.blocking, 1);
  assert.equal(summary.warnings, 1);
  assert.equal(summary.dismissed, 1);
  assert.deepEqual(summary.metrics.map((m) => m.id), ["sync", "loudness", "peak", "safe_zone"]);
  const loud = summary.metrics.find((m) => m.id === "loudness");
  assert.equal(loud.value, "−13.8 LUFS");
  assert.equal(loud.state, "pass");
  assert.equal(summary.metrics.find((m) => m.id === "sync").value, "12 ms");
  assert.equal(summary.metrics.find((m) => m.id === "peak").state, "pass");
  assert.equal(summary.synthetic, true);
  assert.equal(qcSummary(QC, null).synthetic, null, "no render job means the disclosure is unknown, not false");
  assert.equal(summary.metrics.find((m) => m.id === "safe_zone").state, "pass");
  const unchecked = qcSummary({ ...QC, checks_run: ["blackdetect"] }, null).metrics.find((m) => m.id === "safe_zone");
  assert.equal(unchecked.state, "unchecked");
});

test("a loud mix or a hot peak fails its own metric, and a missing sync reference is not a failure", () => {
  const hot = qcSummary({ ...QC, loudness: { integrated_lufs: -21.8, true_peak_dbtp: -0.2 }, sync_offset_ms: null }, null);
  assert.equal(hot.metrics.find((m) => m.id === "loudness").state, "fail");
  assert.equal(hot.metrics.find((m) => m.id === "peak").state, "fail");
  assert.equal(hot.metrics.find((m) => m.id === "sync").state, "unchecked");
});

test("a dismissed blocking finding no longer blocks delivery", () => {
  const dismissed = { ...QC, findings: QC.findings.map((f) => ({ ...f, resolution: f.severity === "block" ? "dismissed_intentional" : f.resolution })) };
  assert.equal(qcSummary(dismissed).blocking, 0);
});

test("finding rows carry the label, time and resolution the inspector needs", () => {
  const rows = findingRows(QC);
  assert.equal(rows[0].id, "qc_001");
  assert.equal(rows[0].label, "Black frame");
  assert.equal(rows[0].at, "0:41");
  assert.equal(rows[0].tone, "block");
  assert.equal(rows[1].tone, "warn");
  assert.equal(rows[2].tone, "dismissed");
});

test("request-changes form becomes the daemon's change list and nothing else", () => {
  const changes = reviseChanges(PLAN, {
    cuts: { seg_02: "keep", seg_03: "drop" },
    shorts: { short_02: false },
    broll: { br_1: "library" },
    shift: { zm_01: -500_000 },
    chapters: [{ at_us: 95_000_000, label: "Wrap up" }],
    emphasis: ["fifty percent"],
  });
  assert.deepEqual(changes, [
    { op: "update_cut", segment_id: "seg_02", action: "keep" },
    { op: "update_cut", segment_id: "seg_03", action: "drop" },
    { op: "toggle_short", short_id: "short_02", enabled: false },
    { op: "update_b_roll", b_roll_slots: PLAN.b_roll_slots.map((s) => (s.slot_id === "br_1" ? { ...s, source: "library" } : s)) },
    { op: "shift_zoom", zoom_id: "zm_01", delta_us: -500_000 },
    { op: "add_chapter", at_us: 95_000_000, label: "Wrap up" },
    { op: "swap_caption_emphasis", emphasized_caption_words: [{ text: "fifty percent", style: "accent_color" }] },
  ]);
  assert.deepEqual(reviseChanges(PLAN, {}), []);
});

test("NLE formats map to the daemon's three exporters", () => {
  assert.deepEqual(nleFormats().map((f) => [f.key, f.id]), [["1", "fcpxml"], ["2", "xmeml"], ["3", "otio"], ["A", "all"]]);
});
