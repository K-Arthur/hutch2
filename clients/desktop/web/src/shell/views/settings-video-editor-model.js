// Pure model for Settings > Video editor. The profile is the daemon's; this
// module only reads it into a form, and merges edits back without dropping keys
// it does not show.

export const HARD_NO_CATALOG = [
  { rule: "no_all_caps_captions", scope: "captions", label: "No all-caps captions" },
  { rule: "no_stock_whoosh_sfx", scope: "audio", label: "No stock whoosh sound effects" },
  { rule: "no_fast_zoom_cuts", scope: "zoom", label: "No fast zoom cuts" },
  { rule: "no_broll_over_talking_head_hook", scope: "b-roll", label: "No B-roll over a talking-head hook" },
  { rule: "no_ai_generated_faces", scope: "b-roll", label: "No AI-generated faces" },
  { rule: "no_vertical_crop_without_safe_zone", scope: "reframe", label: "No vertical crop without a safe zone" },
  { rule: "no_publish_without_nle_polish", scope: "publish", label: "No publishing before an NLE polish export" },
];

const RANGES = {
  "pacing.min_silence_ms": [100, 2000],
  "pacing.keep_pad_ms": [0, 500],
  "pacing.punch_in_cadence_s": [4, 60],
  "pacing.punch_in_scale": [1.05, 1.3],
  "captions.size": [24, 120],
  "captions.max_words_per_line": [1, 8],
  "audio.target_lufs": [-24, -9],
  "audio.music_duck_db": [-40, -6],
};

export const SAFE_ZONE_CHOICES = [
  ["youtube_long", "YouTube (16:9)"],
  ["youtube_short", "YouTube Shorts"],
  ["instagram_reel", "Instagram Reels"],
  ["tiktok", "TikTok"],
  ["vertical_universal", "All vertical platforms"],
  ["none", "Off"],
];

export function ruleLabel(rule) {
  return HARD_NO_CATALOG.find((entry) => entry.rule === rule)?.label || String(rule).replace(/_/g, " ");
}

/** What Studio uses before anyone has saved a style. Matches the engine's own defaults. */
export function defaultProfile() {
  return {
    schema_version: "1.0.0",
    profile_id: "style_default",
    scope: "user",
    name: "My style",
    reference_videos: [],
    pacing: { min_silence_ms: 350, keep_pad_ms: 80, punch_in_cadence_s: 12, punch_in_scale: 1.12, cut_style: "j_l_cut" },
    captions: { preset: "word_highlight", font: "Inter", size: 58, max_words_per_line: 4, casing: "sentence" },
    safe_zone_default: "youtube_long",
    audio_and_music: { target_lufs: -14, true_peak_dbtp: -1, music_duck_db: -24, sfx_intensity: "subtle" },
    folder_layout: {},
    hard_no: [],
  };
}

export function profileToForm(profile, prefs = {}) {
  const p = profile || defaultProfile();
  return {
    name: p.name || "My style",
    pacing: { ...(p.pacing || {}) },
    captions: { ...(p.captions || {}) },
    audio: { ...(p.audio_and_music || {}) },
    safe_zone: p.safe_zone_default || "youtube_long",
    hard_no: (p.hard_no || []).map((r) => ({ ...r })),
    generation: {
      draft_first: prefs.draft_first !== false,
      max_parallel_renders: Number(prefs.max_parallel_renders) || 2,
    },
  };
}

function number(path, raw, saved) {
  const value = Number(raw);
  if (raw === "" || raw == null || !Number.isFinite(value)) return saved;
  const [lo, hi] = RANGES[path];
  const clamped = Math.min(hi, Math.max(lo, value));
  return Number.isInteger(lo) && Number.isInteger(hi) ? Math.round(clamped) : clamped;
}

function mergeGroup(saved, edited, group, keys) {
  const out = { ...(saved || {}), ...edited };
  for (const key of keys) out[key] = number(`${group}.${key}`, edited?.[key], saved?.[key]);
  return out;
}

/** Writes the form back over the saved profile. Editing un-confirms it. */
export function formToProfile(base, form) {
  const next = { ...base };
  next.name = String(form.name || base.name || "My style").trim().slice(0, 80);
  next.pacing = mergeGroup(base.pacing, form.pacing, "pacing", ["min_silence_ms", "keep_pad_ms", "punch_in_cadence_s", "punch_in_scale"]);
  next.captions = mergeGroup(base.captions, form.captions, "captions", ["size", "max_words_per_line"]);
  next.audio_and_music = mergeGroup(base.audio_and_music, form.audio, "audio", ["target_lufs", "music_duck_db"]);
  next.safe_zone_default = form.safe_zone || base.safe_zone_default;
  next.hard_no = form.hard_no.map((r) => ({ ...r }));
  next.confirmed_at = null;
  next.confirmed_hash = null;
  return next;
}

export function withHardNo(list, rule, severity = "block") {
  const known = HARD_NO_CATALOG.find((entry) => entry.rule === rule);
  if (!known || list.some((entry) => entry.rule === rule)) return list.map((r) => ({ ...r }));
  const id = `hn_${rule.replace(/^no_/, "")}`.slice(0, 40);
  return [...list.map((r) => ({ ...r })), { id, rule, scope: known.scope, severity }];
}

const LEARNED = [
  ["pacing.min_silence_ms", "pacing", "min_silence_ms", (v) => `Cut silences longer than ${v} ms`],
  ["pacing.keep_pad_ms", "pacing", "keep_pad_ms", (v) => `Keep ${v} ms before and after speech`],
  ["pacing.punch_in_cadence_s", "pacing", "punch_in_cadence_s", (v) => `Punch in about every ${v} s`],
  ["pacing.punch_in_scale", "pacing", "punch_in_scale", (v) => `Punch in to ${v}×`],
  ["captions.max_words_per_line", "captions", "max_words_per_line", (v) => `Captions of ${v} words per line`],
  ["audio.target_lufs", "audio_and_music", "target_lufs", (v) => `Mix to ${String(v).replace("-", "−")} LUFS`],
];

function evidence(profile) {
  const refs = profile.reference_videos || [];
  if (!refs.length) return "Learned from your settings";
  const first = refs[0];
  const more = refs.length > 1 ? ` and ${refs.length - 1} more` : "";
  return `Measured in reference video ${first.path}${more}`;
}

/** Plain-language rules Studio learned: only values that differ from what the person has now. */
export function learnedRules(proposed, current) {
  const note = evidence(proposed);
  return LEARNED.flatMap(([id, group, key, text]) => {
    const value = proposed?.[group]?.[key];
    if (value == null || value === current?.[group]?.[key]) return [];
    return [{ id, group, key, value, text: text(value), evidence: note }];
  });
}

/** Applies only the ticked rules over the current profile. Hard-no rules are never touched. */
export function applyLearned(current, proposed, selectedIds) {
  const next = { ...current, pacing: { ...current.pacing }, captions: { ...current.captions }, audio_and_music: { ...current.audio_and_music } };
  for (const [id, group, key] of LEARNED) {
    if (selectedIds.includes(id) && proposed?.[group]?.[key] != null) next[group][key] = proposed[group][key];
  }
  next.hard_no = (current.hard_no || []).map((r) => ({ ...r }));
  return next;
}
