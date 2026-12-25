import { escapeHtml } from "../util.js";
import {
  REFERENCE,
  ZONES,
  captionPlan,
  edgeLabel,
  overlayBoxes,
  zoneMargins,
  zoneName,
} from "../safe-zones.js";
import { extractCaptions } from "./creator-video-model.js";

const SAMPLE_CAPTION = "Sample caption";
const CHROME_RAIL = { youtube_short: 5, instagram_reel: 4, tiktok: 5, vertical_universal: 5 };

/** The size safe zones are measured on: the project's 9:16 canvas, else the 9:16 reframe. */
export function frameSize(project) {
  const w = Number(project?.canvas?.width || 0);
  const h = Number(project?.canvas?.height || 0);
  return h > w && w > 0 ? { width: w, height: h } : { ...REFERENCE };
}

const zoneLabel = (id) => {
  if (id === "none") return "Safe zone off";
  if (id === "vertical_universal") return "Safe zone for all three platforms";
  return `${zoneName(id)} safe zone`;
};

export function zoneToggleHtml(zone) {
  const buttons = ZONES.map(
    ({ id, label }) =>
      `<button type="button" role="radio" aria-checked="${id === zone}" class="studio-seg-option" data-creator-safezone="${id}" aria-label="${zoneLabel(id)}" title="${zoneLabel(id)}">${label}</button>`,
  ).join("");
  return `<div class="creator-zone-row">
    <span class="studio-overline">SAFE ZONE</span>
    <div class="studio-seg creator-zone-seg" role="radiogroup" aria-label="Platform safe zone overlay">${buttons}</div>
    <span class="creator-zone-note">Preview only · nothing is burned into the video</span>
  </div>`;
}

function chromeHtml(zone) {
  const rail = Array.from({ length: CHROME_RAIL[zone] || 5 }, () => "<i></i>").join("");
  return `<div class="sz-chrome sz-chrome-top"><i></i></div>
    <div class="sz-chrome sz-chrome-rail">${rail}</div>
    <div class="sz-chrome sz-chrome-info"><i></i><i></i></div>`;
}

function zoneLayersHtml(zone, size) {
  const b = overlayBoxes(zone, size.width, size.height);
  if (!b) return "";
  return `<i class="sz-strip sz-top" style="height:${b.top}%"></i>
    <i class="sz-strip sz-bottom" style="height:${b.bottom}%"></i>
    <i class="sz-strip sz-left" style="top:${b.top}%;bottom:${b.bottom}%;width:${b.left}%"></i>
    <i class="sz-strip sz-right" style="top:${b.top}%;bottom:${b.bottom}%;width:${b.right}%"></i>
    <i class="sz-safe" style="top:${b.top}%;bottom:${b.bottom}%;left:${b.left}%;right:${b.right}%"></i>
    ${chromeHtml(zone)}`;
}

function captionText(project) {
  const first = extractCaptions(project)[0]?.text;
  const text = String(first || SAMPLE_CAPTION);
  return text.length > 48 ? `${text.slice(0, 47)}…` : text;
}

/** Inner HTML of the 9:16 window: the zone layers and the caption preview. */
export function windowHtml(zone, plan, project) {
  const size = frameSize(project);
  return `${zoneLayersHtml(zone, size)}<p class="creator-caption-preview" data-collides="${plan.check.collides}">${escapeHtml(
    captionText(project),
  )}</p>`;
}

export function planFor(zone, project, keepSafe) {
  const size = frameSize(project);
  return captionPlan(zone, extractCaptions(project), Boolean(keepSafe), size.width, size.height);
}

/** CSS custom properties that place the caption inside the 300 px stage. */
export function captionVars(plan) {
  return `--cap-font:${plan.style.fontSize};--cap-margin:${plan.style.marginV}`;
}

function marginsHtml(zone, size) {
  const m = zoneMargins(zone, size.width, size.height);
  const cell = (label, value) =>
    `<div class="sz-margin"><span>${label}</span><strong>${value} px</strong></div>`;
  return `<div class="sz-margins">${cell("TOP", m.top)}${cell("BOTTOM", m.bottom)}${cell("LEFT", m.left)}${cell("RIGHT", m.right)}</div>`;
}

function verdictText(plan) {
  const { check } = plan;
  if (!check.collides) return "Captions stay clear of the platform interface.";
  const [first, ...rest] = check.edges;
  const also = rest.length ? ` Also too close on the ${rest.map((e) => e.edge).join(" and ")}.` : "";
  const lead = `Captions overlap the ${first.edge} UI by ${first.overlap} px.`;
  if (check.unfittable) return `${lead}${also} A line is too long to fit between the side margins; shorten it.`;
  return `${lead}${also} Raise them above the zone.`;
}

function hintText(plan, keepSafe) {
  const fix = plan.base.fix;
  if (!fix) return "Captions already clear this zone";
  const parts = [];
  if (fix.margin_v) parts.push(`Raises margin to ${fix.margin_v} px`);
  if (fix.font_size) parts.push(`font to ${fix.font_size} px`);
  return keepSafe ? `${parts.join(" · ")} on render` : parts.join(" · ");
}

export function reportHtml(zone, plan, project, keepSafe) {
  if (zone === "none") {
    return `<span class="studio-overline">SAFE-ZONE CHECK · OFF</span>
      <p class="creator-report-empty">Pick Shorts, Reels, TikTok or All to see where each app's buttons and captions cover the frame.</p>
      <p class="creator-report-note">Preview crops to the centred 9:16 frame that Reframe 9:16 produces.</p>`;
  }
  const size = frameSize(project);
  const collides = plan.check.collides;
  const glyph = collides ? "✕" : "✓";
  const tone = collides ? "error" : "success";
  const toggle = plan.base.fix
    ? `<div class="creator-keep-safe">
        <div><strong>Keep captions safe</strong><span data-creator-keep-hint>${escapeHtml(hintText(plan, keepSafe))}</span></div>
        <button type="button" class="toggle" role="switch" aria-checked="${keepSafe ? "true" : "false"}" aria-label="Keep captions safe" data-creator-action="toggle-keep-safe"></button>
      </div>`
    : "";
  return `<span class="studio-overline">SAFE-ZONE CHECK · ${escapeHtml(zoneName(zone).toUpperCase())}</span>
    ${marginsHtml(zone, size)}
    <div class="creator-verdict" data-tone="${tone}" role="status"><span aria-hidden="true">${glyph}</span><p>${escapeHtml(verdictText(plan))}</p></div>
    ${toggle}
    <p class="creator-report-note">Preview crops to the centred 9:16 frame that Reframe 9:16 produces.</p>`;
}

export function edgeSummary(plan) {
  return plan.check.edges.map((e) => `${edgeLabel(e.edge)} ${e.overlap} px`).join(", ");
}

export function stageHtml({ zone, plan, project, selectedFile, vertical, keepSafe }) {
  return `<div class="creator-stage-row">
    <div class="creator-stage${vertical ? " is-vertical" : ""}" data-creator-stage data-zone="${escapeHtml(zone)}" style="${captionVars(plan)}">
      <video class="creator-video" data-creator-video playsinline preload="metadata"></video>
      <div class="creator-window" data-creator-window>${windowHtml(zone, plan, project)}</div>
      <span class="creator-stage-tag">9:16 · ${frameSize(project).width}×${frameSize(project).height}</span>
      <p class="creator-stage-empty" data-creator-stage-empty${selectedFile ? " hidden" : ""}>Select a local video to preview with chunked Range streaming.</p>
    </div>
    <div class="creator-report" data-creator-safe-report>${reportHtml(zone, plan, project, keepSafe)}</div>
  </div>`;
}
