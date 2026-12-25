import { TIKTOK_PRIVACY, settingsGroup, tagBudget } from "./studio-settings-model.js";

const PRIVACY = { private: "Private", unlisted: "Unlisted", public: "Public" };
const FORMATS = { instagram_reel: "Reel", instagram_carousel: "Carousel", instagram_image: "Image" };
const MODES = { inbox: "Inbox draft", direct: "Direct post", dry_run: "Dry run", export: "Export bundle" };
const CHAPTER = /^\s*\d{1,2}:\d{2}(?::\d{2})?\s+\S/;

const row = (label, value) => ({ label, value });
const onOff = (flag) => (flag ? "On" : "Off");
const textOf = (value) => String(value ?? "");
const base = (path) => textOf(path).split("/").pop();

function copyOf(item) {
  return item?.copy && typeof item.copy === "object" ? item.copy : {};
}

function chapterRow(description) {
  const count = textOf(description).split("\n").filter((line) => CHAPTER.test(line)).length;
  return row("Chapters", count ? `${count} chapter${count === 1 ? "" : "s"}` : "None");
}

function tagRow(copy) {
  const source = Array.isArray(copy.tags) ? copy.tags : Array.isArray(copy.hashtags) ? copy.hashtags : [];
  const tags = source.map((t) => textOf(t).replace(/^#+/, "").trim()).filter(Boolean);
  if (!tags.length) return row("Tags", "None");
  const budget = tagBudget(tags);
  return row("Tags", `${budget.count} tag${budget.count === 1 ? "" : "s"} · ${budget.chars} / ${budget.limit}`);
}

function youtubeFields(item) {
  const copy = copyOf(item);
  return [
    row("Title", `${[...textOf(copy.title)].length} / 100`),
    chapterRow(copy.description),
    tagRow(copy),
    row("Thumbnail", item.media?.cover_path ? base(item.media.cover_path) : "Automatic frame"),
    row("Privacy", PRIVACY[copy.privacy] || "Private"),
  ];
}

function coverValue(media = {}) {
  if (media.cover_path) return base(media.cover_path);
  if (media.cover_offset_ms != null) return `Frame at ${Number(media.cover_offset_ms) / 1000} s`;
  return "Automatic frame";
}

function instagramFields(item) {
  const copy = copyOf(item);
  const caption = textOf(copy.description || copy.text);
  return [
    row("Caption", `${[...caption].length} / 2200`),
    row("Format", FORMATS[item.platform] || "Post"),
    row("Cover", coverValue(item.media)),
    row("Share to feed", onOff(copy.share_to_feed !== false)),
  ];
}

function tiktokPrivacy(copy, mode) {
  const level = copy.privacy_level || copy.tiktok?.privacy_level;
  const label = TIKTOK_PRIVACY.find(([value]) => value === level)?.[1];
  if (label) return label;
  return mode === "direct" ? "Not chosen" : "Chosen in TikTok";
}

function tiktokFields(item) {
  const copy = copyOf(item);
  const tt = copy.tiktok || {};
  const caption = textOf(copy.description || copy.text);
  return [
    row("Caption", `${[...caption].length} / 2200`),
    row("Privacy", tiktokPrivacy(copy, item.publish_mode)),
    row("Comments", onOff(tt.allow_comments === true)),
    row("Duet", onOff(tt.allow_duet === true)),
    row("Stitch", onOff(tt.allow_stitch === true)),
    row("Mode", MODES[item.publish_mode] || "Dry run"),
  ];
}

const BUILDERS = { youtube: youtubeFields, instagram: instagramFields, tiktok: tiktokFields };

/** The per-platform field summary shown in the Post Inspector, or null for text platforms. */
export function platformFields(item) {
  const group = settingsGroup(item?.platform);
  if (!group) return null;
  return { group, title: group.toUpperCase(), rows: BUILDERS[group](item) };
}
