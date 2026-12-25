const take = (n, kept) => ({ take_id: `take_${n}`, kept });

export const PLAN = {
  edit_plan_id: "ep_1",
  project_id: "prj_1",
  style_profile_id: "style_default",
  state: "awaiting_confirmation",
  revision: 2,
  plan_hash: "sha256:aa11",
  selected_takes: [1, 2, 3, 4, 5, 6, 7, 8, 9].map((n) => take(n, n <= 6)),
  cut_list: [
    { segment_id: "seg_01", action: "keep", timeline_in_us: 0, timeline_out_us: 40_000_000, reason: "base_cut" },
    { segment_id: "seg_02", action: "drop", timeline_in_us: 40_000_000, timeline_out_us: 46_000_000, reason: "filler words" },
    { segment_id: "seg_03", action: "keep", timeline_in_us: 46_000_000, timeline_out_us: 90_000_000, reason: "base_cut" },
    { segment_id: "seg_04", action: "keep", timeline_in_us: 90_000_000, timeline_out_us: 118_000_000, reason: "base_cut" },
  ],
  zooms_and_punch_ins: [{ zoom_id: "zm_01", segment_id: "seg_01", at_us: 5_000_000, duration_us: 1_500_000, scale: 1.12 }],
  b_roll_slots: [
    { slot_id: "br_1", at_us: 12_000_000, duration_us: 4_000_000, source: "generated", label: "Launch pad timelapse", estimated_cost_usd: 0.25 },
    { slot_id: "br_2", at_us: 61_000_000, duration_us: 3_000_000, source: "generated", label: "Product close-up", estimated_cost_usd: 0.15 },
  ],
  emphasized_caption_words: [{ text: "ninety days", style: "accent_color" }],
  chapter_markers: [0, 18, 41, 75, 101].map((s, i) => ({ at_us: s * 1_000_000, label: `Chapter ${i + 1}` })),
  proposed_shorts: [
    { short_id: "short_01", hook_text: "Why it took ninety days", start_us: 0, end_us: 30_000_000, aspect: "9:16", target_platforms: ["youtube_short", "instagram_reel", "tiktok_video"] },
    { short_id: "short_02", hook_text: "The mistake we fixed", start_us: 46_000_000, end_us: 76_000_000, aspect: "9:16", target_platforms: ["youtube_short"] },
    { short_id: "short_03", hook_text: "What we would do again", start_us: 90_000_000, end_us: 118_000_000, aspect: "9:16", target_platforms: ["tiktok_video"] },
  ],
  hard_no_audit: { passed: true, violations: [], warnings: [] },
  approval: { state: "pending", bound_hash: null, decided_by: null, decided_at: null },
};

export const QC = {
  qc_id: "qc_1",
  path: "renders/launch.mp4",
  checked_at: "2026-12-24T10:00:00Z",
  ok: false,
  ready_for_delivery: false,
  sync_offset_ms: 12,
  loudness: { integrated_lufs: -13.8, lra_lu: 5, true_peak_dbtp: -1.4 },
  width: 1080,
  height: 1920,
  checks_run: ["av_sync_drift", "blackdetect", "freezedetect", "ebur128_loudness", "silent_and_clipped_tails", "safe_zone_overlap"],
  findings: [
    { finding_id: "qc_001", kind: "black_frame", severity: "block", resolution: "pending", at_us: 41_000_000, duration_us: 400_000, detail: "black frame interval of 0.40s at 41.00s", evidence: { contact_sheet: "/data/media/qc/qc_1/contact-0.png", frame_timestamps_us: [40_850_000, 41_000_000, 41_150_000], audio_stats: { peak_db: -21.1, rms_db: -24.1, dc_offset: 0, flat_factor: 0 } } },
    { finding_id: "qc_002", kind: "silent_tail", severity: "warn", resolution: "pending", at_us: 108_000_000, duration_us: 900_000, detail: "silent tail", evidence: { contact_sheet: "/data/media/qc/qc_1/contact-1.png", frame_timestamps_us: [108_000_000] } },
    { finding_id: "qc_003", kind: "frozen_frame", severity: "block", resolution: "dismissed_intentional", at_us: 70_000_000, duration_us: 1_000_000, detail: "freeze", evidence: { contact_sheet: "/data/media/qc/qc_1/contact-2.png", frame_timestamps_us: [70_000_000] } },
  ],
};

export const SYNTHETIC_JOB = { job_id: "job_9", output: "renders/launch.mp4", state: "completed", summary: { contains_synthetic_media: true } };
