/**
 * Pure state helpers for the Generative B-roll drawer (Figma Desktop / 27b).
 * Defaults strictly to a cheap 480p / 5s draft pass and enforces explicit
 * user confirmation before promoting to 720p/1080p.
 */

export const VIDEOGEN_MODES = [
  ["text_to_video", "Text→Vid", "Prompt-only B-roll"],
  ["image_to_video", "Image→Vid", "Animate still frame"],
  ["reference_to_video", "Ref lock", "Lock product / style"],
  ["pinned_frames", "Pinned", "First / key / last"],
  ["edit_clip", "Edit clip", "Transform clip region"],
  ["extend_clip", "Extend", "Bridge jump-cut tail"],
];

export const DEFAULT_ADAPTERS = [
  { id: "xai", display_name: "xAI Grok Imagine Video", draft_model: "grok-imagine-video-1.5-lite", final_model: "grok-imagine-video-1.5", configured: false },
  { id: "meta_muse", display_name: "Meta Model API · Muse Video 2", draft_model: "muse-video-2-fast", final_model: "muse-video-2", configured: false },
  { id: "local", display_name: "Local Open-Source Video (LTX / Wan2.1)", draft_model: "ltx-video-local", final_model: "wan2.1-local", configured: true },
];

const RATES = {
  "grok-imagine-video-1.5-lite": { "480p": 0.02, "720p": 0.05, "1080p": 0.08 },
  "grok-imagine-video-1.5": { "480p": 0.05, "720p": 0.1, "1080p": 0.15 },
  "muse-video-2-fast": { "480p": 0.025, "720p": 0.06, "1080p": 0.1 },
  "muse-video-2": { "480p": 0.06, "720p": 0.12, "1080p": 0.18 },
  "ltx-video-local": { "480p": 0, "720p": 0, "1080p": 0 },
  "wan2.1-local": { "480p": 0, "720p": 0, "1080p": 0 },
};

export function defaultVideoGenDraft(overrides = {}) {
  return {
    open: false,
    adapter: "xai",
    mode: "text_to_video",
    prompt: "",
    resolution: "480p",
    duration_s: 5,
    aspect_ratio: "16:9",
    stage: "draft",
    seed: null,
    reference_path: "",
    first_frame_path: "",
    last_frame_path: "",
    source_clip_path: "",
    promoteJobId: "",
    confirmed: false,
    contains_ai_face: false,
    slot_kind: "b_roll",
    ...overrides,
  };
}

export function activeModelFor(draft, adapters = DEFAULT_ADAPTERS) {
  const entry = adapters.find((a) => a.id === draft.adapter) || DEFAULT_ADAPTERS[0];
  return draft.stage === "final" ? entry.final_model : entry.draft_model;
}

export function estimateDraftUsd(draft, adapters = DEFAULT_ADAPTERS) {
  const model = activeModelFor(draft, adapters);
  const table = RATES[model] || { "480p": 0.05, "720p": 0.1, "1080p": 0.15 };
  const rate = table[draft.resolution] ?? table["480p"];
  const dur = Math.max(1, Math.min(30, Number(draft.duration_s || 5)));
  return Math.round(rate * dur * 10000) / 10000;
}

export function requiresPromotionConfirm(draft) {
  return draft.stage === "final" || draft.resolution === "720p" || draft.resolution === "1080p" || Number(draft.duration_s || 5) > 5;
}

export function spendCapStatus(estimateUsd, spend = {}) {
  const cap = Number(spend.per_day_cap_usd ?? 0);
  const spent = Number(spend.day_spent_usd ?? 0);
  const projected = spent + Number(estimateUsd || 0);
  if (cap > 0 && projected > cap) {
    return {
      tone: "error",
      allowed: false,
      pct: 100,
      label: `402 spend_cap_exceeded · $${projected.toFixed(2)} > $${cap.toFixed(2)} cap`,
    };
  }
  const pct = cap > 0 ? Math.min(100, Math.round((projected / cap) * 100)) : 12;
  return {
    tone: estimateUsd > 0 ? "success" : "primary",
    allowed: true,
    pct,
    label: cap > 0 ? `Spend cap: $${projected.toFixed(2)} / $${cap.toFixed(2)} day · OK` : "Local / uncapped · ready",
  };
}

export function buildContinuityPayload(draft) {
  const c = {};
  if (draft.reference_path) c.reference_images = [{ path: draft.reference_path, role: "style" }];
  if (draft.first_frame_path) c.first_frame_path = draft.first_frame_path;
  if (draft.last_frame_path) c.last_frame_path = draft.last_frame_path;
  if (draft.source_clip_path) c.source_clip_path = draft.source_clip_path;
  if (draft.seed != null && draft.seed !== "") c.seed = Number(draft.seed);
  return c;
}

export function buildGeneratePayload(draft, adapters = DEFAULT_ADAPTERS) {
  return {
    adapter: draft.adapter,
    model: activeModelFor(draft, adapters),
    mode: draft.mode,
    prompt: String(draft.prompt || "").trim(),
    resolution: draft.resolution,
    duration_s: Math.max(1, Math.min(30, Number(draft.duration_s || 5))),
    aspect_ratio: draft.aspect_ratio || "16:9",
    stage: draft.stage || "draft",
    confirmed: Boolean(draft.confirmed),
    contains_ai_face: Boolean(draft.contains_ai_face),
    continuity: buildContinuityPayload(draft),
  };
}

export function projectSyntheticClips(project) {
  const tracks = Array.isArray(project?.tracks) ? project.tracks : [];
  const assets = project?.assets && typeof project.assets === "object" ? project.assets : {};
  const clips = [];
  for (const track of tracks) {
    if (track.kind !== "video") continue;
    for (const clip of Array.isArray(track.clips) ? track.clips : []) {
      const asset = assets[clip.asset];
      const synthetic =
        clip.synthetic_media === true ||
        clip.provenance?.synthetic_media === true ||
        asset?.provenance?.synthetic_media === true;
      if (synthetic) clips.push({ trackId: track.id, clip, provenance: clip.provenance || asset?.provenance || {} });
    }
  }
  return clips;
}
