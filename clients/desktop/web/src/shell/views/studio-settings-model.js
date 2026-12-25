/**
 * Platform settings model for the Creator studio drawer (Figma Desktop / 26c).
 * Pure functions: a draft is a private copy of an item's editable fields, and
 * `buildPatch` turns the difference into one item PATCH. PATCH replaces `copy`
 * and `media` wholesale, so a patch always carries the complete object.
 */

export const THUMBNAIL_MAX_BYTES = 2 * 1024 * 1024;
export const TAG_LIMIT = 500;

export const YOUTUBE_CATEGORIES = [
  ["1", "Film & Animation"],
  ["2", "Autos & Vehicles"],
  ["10", "Music"],
  ["15", "Pets & Animals"],
  ["17", "Sports"],
  ["19", "Travel & Events"],
  ["20", "Gaming"],
  ["22", "People & Blogs"],
  ["23", "Comedy"],
  ["24", "Entertainment"],
  ["25", "News & Politics"],
  ["26", "Howto & Style"],
  ["27", "Education"],
  ["28", "Science & Technology"],
];

export const TIKTOK_PRIVACY = [
  ["PUBLIC_TO_EVERYONE", "Everyone"],
  ["MUTUAL_FOLLOW_FRIENDS", "Friends"],
  ["FOLLOWER_OF_CREATOR", "Followers"],
  ["SELF_ONLY", "Only me"],
];

const INTERACTIONS = ["allow_comments", "allow_duet", "allow_stitch"];

export function settingsGroup(platform) {
  if (platform === "youtube_short" || platform === "youtube_long") return "youtube";
  if (["instagram_reel", "instagram_carousel", "instagram_image"].includes(platform)) return "instagram";
  if (platform === "tiktok_video") return "tiktok";
  return "";
}

function plainTag(raw) {
  return String(raw ?? "").trim().replace(/^#+/, "").trim();
}

function initialTags(copy) {
  const source = Array.isArray(copy.tags) ? copy.tags : Array.isArray(copy.hashtags) ? copy.hashtags : [];
  return source.map(plainTag).filter(Boolean);
}

/** Copy the editable fields of an item so the drawer never mutates plan data. */
export function createDraft(item) {
  return {
    platform: item.platform,
    publishMode: item.publish_mode || "dry_run",
    copy: structuredClone(item.copy && typeof item.copy === "object" ? item.copy : {}),
    media: structuredClone(item.media && typeof item.media === "object" ? item.media : {}),
    tags: initialTags(item.copy || {}),
    tagsTouched: false,
  };
}

function setOrDrop(target, key, value) {
  if (value === "" || value === null || value === undefined) delete target[key];
  else target[key] = value;
}

function changeTags(draft, field, value) {
  if (field === "tags:add") {
    const tag = plainTag(value);
    if (!tag || draft.tags.includes(tag)) return;
    draft.tags.push(tag);
  } else {
    draft.tags.splice(Number(value), 1);
  }
  draft.tagsTouched = true;
}

function changeTikTok(draft, field, value) {
  draft.copy.tiktok = { ...(draft.copy.tiktok || {}), [field]: Boolean(value) };
}

/** Apply one named change from the drawer controls. */
export function applyChange(draft, field, value) {
  if (field.startsWith("tags:")) return changeTags(draft, field, value);
  if (INTERACTIONS.includes(field)) return changeTikTok(draft, field, value);
  if (field === "format") draft.platform = value;
  else if (field === "publish_mode") draft.publishMode = value;
  else if (field === "visibility") draft.copy.privacy = value;
  else if (field === "cover_path") {
    setOrDrop(draft.media, "cover_path", String(value).trim());
    if (!draft.media.cover_path) delete draft.media.cover_size_bytes;
  } else if (field === "share_to_feed") draft.copy.share_to_feed = Boolean(value);
  else if (field === "cover_offset_ms") setOrDrop(draft.media, "cover_offset_ms", Number(value));
  else if (field === "cover_public_url") setOrDrop(draft.media, "cover_public_url", String(value).trim());
  else setOrDrop(draft.copy, field, value);
  return undefined;
}

/** Build the PATCH body for the changed fields, or null when nothing changed. */
export function buildPatch(item, draft) {
  const patch = {};
  if (draft.platform !== item.platform) patch.platform = draft.platform;
  if (draft.publishMode !== (item.publish_mode || "dry_run")) patch.publish_mode = draft.publishMode;
  const copy = { ...draft.copy };
  if (draft.tagsTouched) setOrDrop(copy, "tags", draft.tags.length ? [...draft.tags] : "");
  if (JSON.stringify(copy) !== JSON.stringify(item.copy || {})) patch.copy = copy;
  if (JSON.stringify(draft.media) !== JSON.stringify(item.media || {})) patch.media = draft.media;
  return Object.keys(patch).length ? patch : null;
}

/** Character budget the daemon enforces for YouTube tags. */
export function tagBudget(tags) {
  const chars = tags.reduce((sum, tag) => sum + [...tag].length + (tag.includes(" ") ? 2 : 0), 0);
  return { count: tags.length, chars: chars + Math.max(tags.length - 1, 0), limit: TAG_LIMIT };
}

export function formatClock(durationUs) {
  const secs = Math.round(Number(durationUs || 0) / 1_000_000);
  return `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;
}

function ratioLabel(width, height) {
  const ratio = Number(width) / Number(height);
  if (Math.abs(ratio - 9 / 16) < 0.02) return "9:16";
  if (Math.abs(ratio - 16 / 9) < 0.02) return "16:9";
  if (Math.abs(ratio - 4 / 5) < 0.02) return "4:5";
  return `${width}×${height}`;
}

const row = (label, status, detail) => ({ label, status, detail });

function aspectRow(media, wantsVertical, compact = false) {
  if (!media.width || !media.height) return row("Aspect ratio", "warn", "size not recorded");
  const vertical = Number(media.height) > Number(media.width);
  const detail = compact ? ratioLabel(media.width, media.height) : `${media.width}×${media.height}`;
  return row("Aspect ratio", vertical === wantsVertical ? "pass" : "fail", detail);
}

function durationRow(label, media, minUs, maxUs, span) {
  const us = Number(media.duration_us || 0);
  if (!us) return row(label, "warn", "duration not recorded");
  return row(label, us >= minUs && us <= maxUs ? "pass" : "fail", `${formatClock(us)} · ${span}`);
}

function thumbnailRow(media) {
  if (!media.cover_path) return row("Thumbnail", "pass", "none · YouTube picks a frame");
  if (media.cover_size_bytes == null) return row("Thumbnail", "warn", "size checked on Dry Run");
  const mb = (Number(media.cover_size_bytes) / (1024 * 1024)).toFixed(1);
  return row("Thumbnail", Number(media.cover_size_bytes) <= THUMBNAIL_MAX_BYTES ? "pass" : "fail", `${mb} MB ≤ 2 MB`);
}

const SYNTH_FLAGS = {
  youtube: "containsSyntheticMedia",
  instagram: "is_ai_generated",
  tiktok: "is_aigc",
};

function syntheticDisclosureRow(platform, draft) {
  const mediaSynth = draft.media?.altered_or_synthetic_content === true;
  const copySynth = draft.copy?.altered_or_synthetic_content;
  if (!mediaSynth && copySynth !== true) return null;
  if (copySynth === true) {
    return row("Altered / synthetic content", "pass", `${SYNTH_FLAGS[platform]} = true`);
  }
  return row("Altered / synthetic content", "fail", "altered_or_synthetic_content required");
}

function youtubeRows(draft) {
  const isShort = draft.platform === "youtube_short";
  const title = String(draft.copy.title || "");
  const budget = tagBudget(draft.tags);
  const rows = [row("Title length", title.length <= 100 ? "pass" : "fail", `${title.length} / 100`)];
  rows.push(
    isShort
      ? durationRow("Short duration", draft.media, 1_000_000, 180_000_000, "≤ 3:00")
      : durationRow("Duration", draft.media, 1_000_000, 43_200_000_000, "≤ 12:00:00"),
  );
  rows.push(aspectRow(draft.media, isShort), thumbnailRow(draft.media));
  if (budget.chars > budget.limit) rows.push(row("Tags", "fail", `${budget.chars} / ${budget.limit}`));
  const synth = syntheticDisclosureRow("youtube", draft);
  if (synth) rows.push(synth);
  rows.push(row("API quota", "warn", "1,600 / 10,000 units"));
  return rows;
}

function instagramRows(draft) {
  const caption = String(draft.copy.description || draft.copy.text || "");
  const rows = [row("Caption length", caption.length <= 2200 ? "pass" : "fail", `${caption.length.toLocaleString("en-US")} / 2,200`)];
  if (draft.platform === "instagram_reel") {
    rows.push(durationRow("Reel duration", draft.media, 3_000_000, 900_000_000, "3 s–15 min"));
    rows.push(aspectRow(draft.media, true, true));
  }
  const staged = Boolean(draft.media.public_url);
  rows.push(row("Public media URL", staged ? "pass" : "fail", staged ? "staged" : "not set"));
  const synth = syntheticDisclosureRow("instagram", draft);
  if (synth) rows.push(synth);
  return rows;
}

function tiktokRows(draft) {
  const codec = draft.media.video_codec;
  const direct = draft.publishMode === "direct";
  const rows = [
    durationRow("Duration", draft.media, 3_000_000, 600_000_000, "3 s–10 min"),
    codec ? row("Video codec", "pass", String(codec)) : row("Video codec", "warn", "not recorded"),
    row("Creator Info", "warn", "queried when you post"),
    direct ? row("Publish mode", "pass", "direct post") : row("Publish mode", "warn", "inbox · finish in app"),
  ];
  const synth = syntheticDisclosureRow("tiktok", draft);
  if (synth) rows.push(synth);
  return rows;
}

const ROW_BUILDERS = { youtube: youtubeRows, instagram: instagramRows, tiktok: tiktokRows };

/** Pre-flight rows plus a summary; server violations are appended as failures. */
export function preflightRows(group, draft, violations = []) {
  const rows = (ROW_BUILDERS[group] || (() => []))(draft);
  for (const violation of violations) {
    rows.push(row(violation.field || "item", "fail", violation.code || violation.message || "invalid"));
  }
  const count = (status) => rows.filter((entry) => entry.status === status).length;
  const parts = [`${count("pass")} pass`];
  if (count("warn")) parts.push(`${count("warn")} warn`);
  if (count("fail")) parts.push(`${count("fail")} fail`);
  return { rows, summary: parts.join(" · ") };
}
