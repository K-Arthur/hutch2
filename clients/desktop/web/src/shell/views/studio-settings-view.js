import { escapeHtml } from "../util.js";
import {
  THUMBNAIL_MAX_BYTES,
  TIKTOK_PRIVACY,
  YOUTUBE_CATEGORIES,
  formatClock,
  preflightRows,
  settingsGroup,
  tagBudget,
} from "./studio-settings-model.js";

const PILL_LABELS = {
  youtube_short: "YT Short · 9:16",
  youtube_long: "YT · 16:9",
  instagram_reel: "IG · Reel · 9:16",
  instagram_carousel: "IG · Carousel",
  instagram_image: "IG · Image",
  tiktok_video: "TT · Video · 9:16",
};
const GROUP_TONES = { youtube: "error", instagram: "warning", tiktok: "primary" };
const STATUS_GLYPHS = { pass: "✓", warn: "!", fail: "✕" };
const e = escapeHtml;

function sectionHead(title, meta = "") {
  return `<div class="studio-set-head"><span class="studio-set-title">${e(title)}</span>${
    meta ? `<span class="studio-set-meta">${e(meta)}</span>` : ""
  }</div>`;
}

function segmented(setting, label, options, selected) {
  const buttons = options
    .map(
      ([value, text]) =>
        `<button type="button" role="radio" aria-checked="${value === selected}" class="studio-seg-option" data-setting="${setting}" data-value="${e(value)}">${e(text)}</button>`,
    )
    .join("");
  return `<div class="studio-seg" role="radiogroup" aria-label="${e(label)}">${buttons}</div>`;
}

function selectField(setting, label, options, selected, { disabled = false, placeholder = "" } = {}) {
  const items = [
    placeholder ? `<option value=""${selected ? "" : " selected"}>${e(placeholder)}</option>` : "",
    ...options.map(([value, text]) => `<option value="${e(value)}"${value === selected ? " selected" : ""}>${e(text)}</option>`),
  ].join("");
  return `<span class="studio-select"><select data-setting="${setting}" aria-label="${e(label)}"${disabled ? " disabled" : ""}>${items}</select></span>`;
}

function noteBox(tone, text) {
  const glyph = tone === "warning" ? "!" : "i";
  return `<div class="studio-set-note" data-tone="${tone}" role="note"><span class="studio-set-note-glyph" aria-hidden="true">${glyph}</span><p>${e(text)}</p></div>`;
}

function toggleRow(setting, label, hint, on) {
  return `<button type="button" role="switch" aria-checked="${on}" class="studio-toggle" data-setting="${setting}" data-toggle>
    <span class="studio-toggle-text"><span class="studio-toggle-label">${e(label)}</span><span class="studio-toggle-hint">${e(hint)}</span></span>
    <span class="studio-toggle-switch" aria-hidden="true"><span class="studio-toggle-knob"></span></span>
  </button>`;
}

function section(name, head, content) {
  return `<section class="studio-set-section" data-section="${name}">${head}${content}</section>`;
}

function tagsField(tags) {
  const chips = tags
    .map(
      (tag, index) =>
        `<span class="studio-tag"><span>#${e(tag)}</span><button type="button" class="studio-tag-remove" data-studio-settings-tag-remove="${index}" aria-label="Remove tag ${e(tag)}">×</button></span>`,
    )
    .join("");
  return `<div class="studio-tags">${chips}<input type="text" class="studio-tags-input" data-setting-input="tags:add" placeholder="Add tag…" aria-label="Add tag"></div>`;
}

function megabytes(bytes) {
  return `${(Number(bytes) / (1024 * 1024)).toFixed(1)} MB`;
}

function thumbState(value, size) {
  if (!value) return "empty";
  return size != null && Number(size) > THUMBNAIL_MAX_BYTES ? "too-large" : "valid";
}

function thumbMeta(state, value, size, urlMode) {
  if (state === "empty") return urlMode ? "Uses the frame above" : "YouTube picks a frame";
  if (urlMode) return "public HTTPS URL";
  if (size == null) return "size checked on Dry Run";
  return state === "too-large" ? `${megabytes(size)} of 2 MB — too large` : `${megabytes(size)} of 2 MB`;
}

function thumbSlot({ setting, value, size, urlMode }) {
  const state = thumbState(value, size);
  const name = value ? String(value).split("/").pop() : urlMode ? "No cover image" : "No thumbnail";
  const ext = value ? (String(value).split(".").pop() || "").toUpperCase() : "No image";
  const fill = size != null ? Math.min(100, Math.round((Number(size) / THUMBNAIL_MAX_BYTES) * 100)) : 0;
  const actions = value
    ? `<button type="button" class="studio-link" data-studio-settings-action="edit-${setting}">Replace</button><button type="button" class="studio-link is-muted" data-studio-settings-action="clear-${setting}">Remove</button>`
    : `<button type="button" class="studio-link" data-studio-settings-action="edit-${setting}">Choose image…</button><span class="studio-set-meta">${urlMode ? "HTTPS URL" : "JPG · PNG"}</span>`;
  return `<div class="studio-thumb" data-state="${state}">
    <div class="studio-thumb-preview"><span>${e(ext)}</span></div>
    <div class="studio-thumb-details">
      <div class="studio-thumb-text"><strong>${e(name)}</strong><span>${e(thumbMeta(state, value, size, urlMode))}</span></div>
      <div class="studio-thumb-meter"><span style="width:${fill}%"></span></div>
      <div class="studio-thumb-actions">${actions}</div>
    </div>
  </div>`;
}

function pathInput(setting, value, placeholder, editing) {
  if (editing !== setting) return "";
  return `<input type="text" class="studio-set-input" data-setting-input="${setting}" value="${e(value || "")}" placeholder="${e(placeholder)}" aria-label="${e(placeholder)}">`;
}

function offsetSlider(media) {
  const durationMs = Math.floor(Number(media.duration_us || 0) / 1000);
  const offset = Math.min(Number(media.cover_offset_ms || 0), durationMs);
  const pos = durationMs ? Math.round((offset / durationMs) * 100) : 0;
  return `<div class="studio-slider" style="--pos:${pos}%">
    <input type="range" min="0" max="${durationMs}" step="100" value="${offset}" data-setting="cover_offset_ms" aria-label="Cover frame offset in milliseconds"${durationMs ? "" : " disabled"}>
    <div class="studio-slider-scale"><span>0:00</span><span>${formatClock((durationMs * 500) || 0)}</span><span>${formatClock(durationMs * 1000)}</span></div>
  </div>`;
}

function offsetMeta(media) {
  if (!media.duration_us) return "duration not recorded";
  const secs = Number(media.cover_offset_ms || 0) / 1000;
  return `${Math.floor(secs / 60)}:${(secs % 60).toFixed(1).padStart(4, "0")}`;
}

function youtubeSections(item, draft, ui) {
  const visibility = draft.copy.privacy || "private";
  const slot = item.scheduled_for ? String(item.scheduled_for).slice(11, 16) : "";
  const visMeta = slot ? `${visibility} at ${slot} UTC · publishAt` : "default private";
  const category = String(draft.copy.category_id || "22");
  const budget = tagBudget(draft.tags);
  const visOptions = [["public", "Public"], ["unlisted", "Unlisted"], ["private", "Private"]];
  return [
    section("visibility", sectionHead("VISIBILITY", visMeta), segmented("visibility", "Visibility", visOptions, visibility)),
    section("category", sectionHead("CATEGORY", `categoryId ${category}`), selectField("category_id", "Category", YOUTUBE_CATEGORIES, category)),
    section("tags", sectionHead("TAGS", `${budget.count} tags · ${budget.chars} / ${budget.limit} chars`), tagsField(draft.tags)),
    section(
      "thumbnail",
      sectionHead("THUMBNAIL", "JPG · PNG · ≤ 2 MB"),
      thumbSlot({ setting: "cover_path", value: draft.media.cover_path, size: draft.media.cover_size_bytes, urlMode: false }) +
        pathInput("cover_path", draft.media.cover_path, "renders/thumbnail.jpg", ui.editing),
    ),
  ];
}

const IG_FORMATS = [["instagram_reel", "Reel"], ["instagram_carousel", "Carousel"], ["instagram_image", "Image"]];

function instagramSections(item, draft, ui) {
  const reel = draft.platform === "instagram_reel";
  const out = [section("format", sectionHead("FORMAT", draft.platform), segmented("format", "Format", IG_FORMATS, draft.platform))];
  if (reel) {
    const share = draft.copy.share_to_feed !== false;
    out.push(`<section class="studio-set-section" data-section="share">${toggleRow("share_to_feed", "Share to feed", "Reel also appears on the profile grid", share)}</section>`);
    out.push(section("cover-frame", sectionHead("COVER FRAME", offsetMeta(draft.media)), offsetSlider(draft.media)));
    out.push(
      section(
        "cover-image",
        sectionHead("COVER IMAGE · OPTIONAL", "JPG · PNG"),
        thumbSlot({ setting: "cover_public_url", value: draft.media.cover_public_url, size: null, urlMode: true }) +
          pathInput("cover_public_url", draft.media.cover_public_url, "https://cdn.example.com/cover.jpg", ui.editing),
      ),
    );
  }
  if (!draft.media.public_url) {
    out.push(
      `<section class="studio-set-section" data-section="staging">${noteBox("warning", "Public HTTPS media URL not set — publish stops with staging_required. Use Export Bundle or configure staging.")}</section>`,
    );
  }
  return out;
}

function tiktokSections(item, draft) {
  const direct = draft.publishMode === "direct";
  const level = draft.copy.privacy_level || draft.copy.tiktok?.privacy_level || "";
  const modes = [["inbox", "Inbox draft"], ["direct", "Direct post"]];
  const note = direct
    ? "Direct post publishes to your profile at the scheduled time. Choose who can see it below."
    : "Inbox draft sends the video to your TikTok drafts. You finish posting in the TikTok app.";
  const toggles = [["allow_comments", "Allow comments"], ["allow_duet", "Allow duet"], ["allow_stitch", "Allow stitch"]]
    .map(([key, label]) => toggleRow(key, label, "Direct post only", draft.copy.tiktok?.[key] === true))
    .join("");
  return [
    section("publish-mode", sectionHead("PUBLISH MODE", direct ? "direct_post" : "default · inbox_draft"), segmented("publish_mode", "Publish mode", modes, direct ? "direct" : "inbox") + noteBox("info", note)),
    section(
      "privacy",
      sectionHead("PRIVACY LEVEL", "from Creator Info"),
      selectField("privacy_level", "Privacy level", TIKTOK_PRIVACY, level, {
        disabled: !direct,
        placeholder: direct ? "Choose privacy level…" : "Choose when posting directly",
      }),
    ),
    section("interaction", sectionHead("INTERACTION", "all off by default"), `<div class="studio-toggle-list">${toggles}</div>`),
  ];
}

const SECTION_BUILDERS = { youtube: youtubeSections, instagram: instagramSections, tiktok: tiktokSections };

function preflightSection(group, draft, violations) {
  const { rows, summary } = preflightRows(group, draft, violations);
  const list = rows
    .map(
      (entry) =>
        `<li class="studio-preflight" data-status="${entry.status}"><span class="studio-preflight-icon" aria-hidden="true">${STATUS_GLYPHS[entry.status]}</span><span class="studio-preflight-label">${e(entry.label)}</span><span class="studio-preflight-detail">${e(entry.detail)}<span class="sr-only"> ${entry.status}</span></span></li>`,
    )
    .join("");
  return section("preflight", sectionHead("PRE-FLIGHT", summary), `<ul class="studio-preflight-list">${list}</ul>`);
}

function titleOf(item) {
  const copy = item.copy || {};
  return copy.title || copy.text || copy.description || "Untitled post";
}

function head(item, draft, group) {
  const state = String(item.state || "draft").replace(/_/g, " ");
  return `<header class="studio-settings-head">
    <div class="studio-settings-titles">
      <span class="studio-settings-overline">PLATFORM SETTINGS</span>
      <h2 class="studio-settings-title" id="studio-settings-title">${e(titleOf(item))}</h2>
      <div class="studio-settings-pills">
        <span class="studio-pill" data-tone="${GROUP_TONES[group]}">${e(PILL_LABELS[draft.platform] || draft.platform)}</span>
        <span class="studio-pill" data-tone="state">${e(state)}</span>
      </div>
    </div>
    <button type="button" class="studio-settings-close" data-studio-settings-action="close" aria-label="Close platform settings">✕</button>
  </header>`;
}

function foot() {
  return `<footer class="studio-settings-foot">
    ${noteBox("warning", "Saving clears approval and returns this post to draft until you approve it again.")}
    <p class="studio-settings-error" data-studio-settings-error role="alert" hidden></p>
    <div class="studio-settings-actions">
      <hutch-button kind="primary" size="sm" data-studio-settings-action="save">Save settings</hutch-button>
      <hutch-button kind="secondary" size="sm" data-studio-settings-action="reset">Reset</hutch-button>
      <hutch-button kind="ghost" size="sm" data-studio-settings-action="close">Cancel</hutch-button>
    </div>
  </footer>`;
}

/**
 * Platform settings drawer (Figma Desktop / 26c). `ui.violations` are server
 * validation results; `ui.editing` names the path field currently open.
 */
export function renderSettingsDrawer(plan, item, draft, ui = {}) {
  const group = settingsGroup(item.platform);
  if (!group) return "";
  const sections = SECTION_BUILDERS[group](item, draft, ui);
  sections.push(preflightSection(group, draft, ui.violations || []));
  return `<div class="studio-settings-layer" data-studio-settings-layer data-plan-id="${e(plan.plan_id)}" data-item-id="${e(item.item_id)}">
    <div class="studio-settings-scrim" data-studio-settings-action="close"></div>
    <aside class="studio-settings" role="dialog" aria-modal="true" aria-labelledby="studio-settings-title" data-group="${group}">
      ${head(item, draft, group)}
      <div class="studio-settings-body">${sections.join("")}</div>
      ${foot()}
    </aside>
  </div>`;
}
