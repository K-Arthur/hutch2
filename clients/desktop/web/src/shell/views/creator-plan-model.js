// Pure helpers for the Creator edit-plan and delivery-check screens. Every
// number shown to the person is read from the plan or report the daemon holds;
// nothing here keeps its own copy.

const LUFS_TARGET = -14;
const LUFS_TOLERANCE = 1.5;
const PEAK_LIMIT_DBTP = -1;
const SYNC_LIMIT_MS = 40;

export function clock(us) {
  const total = Math.max(0, Math.round(Number(us || 0) / 1_000_000));
  const minutes = Math.floor(total / 60);
  const seconds = String(total % 60).padStart(2, "0");
  return `${minutes}:${seconds}`;
}

export function planPhase(plan) {
  if (!plan) return "none";
  if (plan.approval?.state === "approved" && plan.state === "approved") return "approved";
  if (plan.approval?.state === "denied") return "rejected";
  return "needs_you";
}

function isDropped(item) {
  return item?.kept === false || item?.action === "drop" || item?.action === "cut";
}

export function planStats(plan) {
  const takes = Array.isArray(plan?.selected_takes) && plan.selected_takes.length ? plan.selected_takes : plan?.cut_list || [];
  const cuts = plan?.cut_list || [];
  const outUs = cuts
    .filter((cut) => !isDropped(cut))
    .reduce((sum, cut) => sum + Math.max(0, Number(cut.timeline_out_us || 0) - Number(cut.timeline_in_us || 0)), 0);
  const broll = plan?.b_roll_slots || [];
  const generated = broll.filter((slot) => slot.source === "generated");
  const priced = generated.filter((slot) => Number.isFinite(Number(slot.estimated_cost_usd)));
  const generatedUsd = !generated.length
    ? 0
    : priced.length === generated.length
      ? Math.round(priced.reduce((sum, slot) => sum + Number(slot.estimated_cost_usd), 0) * 100) / 100
      : null;
  return {
    takesKept: takes.filter((take) => !isDropped(take)).length,
    takesTotal: takes.length,
    cuts: cuts.length,
    outUs,
    shorts: (plan?.proposed_shorts || []).filter((short) => short.enabled !== false).length,
    chapters: (plan?.chapter_markers || []).length,
    brollSlots: broll.length,
    generatedUsd,
  };
}

const KIND_LABELS = {
  black_frame: "Black frame",
  frozen_frame: "Frozen frame",
  sync_drift: "Audio out of sync",
  loudness_violation: "Loudness off target",
  true_peak_violation: "True peak too high",
  silent_tail: "Silent ending",
  clipped_tail: "Clipped ending",
  clipped_audio: "Clipped audio",
  safe_zone_overlap: "Caption outside safe zone",
};

export function kindLabel(kind) {
  return KIND_LABELS[kind] || String(kind || "Finding").replace(/_/g, " ");
}

function isBlocking(finding) {
  return finding.severity === "block" && finding.resolution !== "dismissed_intentional";
}

function lufs(value) {
  return `${Number(value).toFixed(1).replace("-", "−")} LUFS`;
}

function metric(id, label, value, state, limit, ratio = null) {
  return { id, label, value, state, limit, ratio };
}

const clamp = (value) => Math.max(0, Math.min(1, value));

function syncMetric(report) {
  const offset = report.sync_offset_ms;
  if (offset == null) return metric("sync", "Sync", "Not measured", "unchecked", `within ${SYNC_LIMIT_MS} ms`);
  const state = Math.abs(offset) <= SYNC_LIMIT_MS ? "pass" : "fail";
  return metric("sync", "Sync", `${Math.round(Math.abs(offset))} ms`, state, `within ${SYNC_LIMIT_MS} ms`, clamp(Math.abs(offset) / SYNC_LIMIT_MS));
}

function loudnessMetrics(report) {
  const value = report.loudness?.integrated_lufs;
  const peak = report.loudness?.true_peak_dbtp;
  const loud =
    value == null
      ? metric("loudness", "Loudness", "Not measured", "unchecked", "−14 LUFS ± 1.5")
      : metric("loudness", "Loudness", lufs(value), Math.abs(value - LUFS_TARGET) <= LUFS_TOLERANCE ? "pass" : "fail", "−14 LUFS ± 1.5", clamp(Math.abs(value - LUFS_TARGET) / LUFS_TOLERANCE));
  const top =
    peak == null
      ? metric("peak", "True peak", "Not measured", "unchecked", "below −1 dBTP")
      : metric("peak", "True peak", `${Number(peak).toFixed(1).replace("-", "−")} dBTP`, peak <= PEAK_LIMIT_DBTP ? "pass" : "fail", "below −1 dBTP", clamp((peak - (PEAK_LIMIT_DBTP - 5)) / 5));
  return [loud, top];
}

function safeZoneMetric(report) {
  const ran = (report.checks_run || []).includes("safe_zone_overlap");
  if (!ran) return metric("safe_zone", "Safe zone", "Not checked", "unchecked", "captions inside the platform margins");
  const hit = (report.findings || []).some((finding) => finding.kind === "safe_zone_overlap" && finding.resolution !== "dismissed_intentional");
  return metric("safe_zone", "Safe zone", hit ? "Caption overlaps" : "Clear", hit ? "fail" : "pass", "captions inside the platform margins");
}

export function qcSummary(report, job) {
  const findings = report?.findings || [];
  const synthetic = job?.summary?.contains_synthetic_media;
  return {
    ready: Boolean(report?.ready_for_delivery),
    blocking: findings.filter(isBlocking).length,
    warnings: findings.filter((f) => f.severity !== "block" && f.resolution !== "dismissed_intentional").length,
    dismissed: findings.filter((f) => f.resolution === "dismissed_intentional").length,
    metrics: [syncMetric(report || {}), ...loudnessMetrics(report || {}), safeZoneMetric(report || {})],
    synthetic: typeof synthetic === "boolean" ? synthetic : null,
  };
}

export function findingRows(report) {
  return (report?.findings || []).map((finding) => {
    const dismissed = finding.resolution === "dismissed_intentional";
    return {
      id: finding.finding_id,
      label: kindLabel(finding.kind),
      at: clock(finding.at_us),
      tone: dismissed ? "dismissed" : finding.severity === "block" ? "block" : "warn",
      resolution: finding.resolution || "pending",
      detail: finding.detail || "",
      frames: finding.evidence?.frame_timestamps_us || [],
      sheet: finding.evidence?.contact_sheet || "",
      audio: finding.evidence?.audio_stats || null,
    };
  });
}

/** Turns the Request changes drawer's form into the daemon's `changes` array. */
export function reviseChanges(plan, form) {
  const changes = [];
  for (const [segment, action] of Object.entries(form.cuts || {})) {
    changes.push({ op: "update_cut", segment_id: segment, action });
  }
  for (const [shortId, enabled] of Object.entries(form.shorts || {})) {
    changes.push({ op: "toggle_short", short_id: shortId, enabled });
  }
  const broll = form.broll || {};
  if (Object.keys(broll).length) {
    const slots = (plan.b_roll_slots || []).map((slot) => (broll[slot.slot_id] ? { ...slot, source: broll[slot.slot_id] } : slot));
    changes.push({ op: "update_b_roll", b_roll_slots: slots });
  }
  for (const [zoomId, delta] of Object.entries(form.shift || {})) {
    changes.push({ op: "shift_zoom", zoom_id: zoomId, delta_us: delta });
  }
  for (const chapter of form.chapters || []) {
    changes.push({ op: "add_chapter", at_us: chapter.at_us, label: chapter.label });
  }
  if (form.emphasis?.length) {
    changes.push({
      op: "swap_caption_emphasis",
      emphasized_caption_words: form.emphasis.map((text) => ({ text, style: "accent_color" })),
    });
  }
  return changes;
}

export function nleFormats() {
  return [
    { key: "1", id: "fcpxml", label: "DaVinci Resolve", detail: "FCPXML · .fcpxml" },
    { key: "2", id: "xmeml", label: "Premiere Pro", detail: "Final Cut XML (xmeml) · .xml" },
    { key: "3", id: "otio", label: "OpenTimelineIO", detail: ".otio" },
    { key: "A", id: "all", label: "All three formats", detail: "One folder with all three" },
  ];
}
