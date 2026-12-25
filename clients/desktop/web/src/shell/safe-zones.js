// Platform safe-zone geometry for the Video & timeline stage. The margins and
// the caption collision rule mirror `media/src/qc/safe_zone.rs`, so what the
// preview marks as a collision is exactly what the QC pass reports after a
// render. Margins are pixels on a 1080x1920 reference frame (ADR section 4.2).

export const REFERENCE = { width: 1080, height: 1920 };

const MARGINS = {
  youtube_short: { top: 288, bottom: 672, left: 48, right: 192 },
  instagram_reel: { top: 269, bottom: 672, left: 65, right: 192 },
  tiktok: { top: 240, bottom: 660, left: 120, right: 205 },
  vertical_universal: { top: 288, bottom: 672, left: 120, right: 205 },
};

// Order and labels of the stage toggle: Off, Shorts, Reels, TikTok, All.
export const ZONES = [
  { id: "none", label: "Off" },
  { id: "youtube_short", label: "Shorts" },
  { id: "instagram_reel", label: "Reels" },
  { id: "tiktok", label: "TikTok" },
  { id: "vertical_universal", label: "All" },
];

const NAMES = {
  youtube_short: "YouTube Shorts",
  instagram_reel: "Instagram Reels",
  tiktok: "TikTok",
  vertical_universal: "all three platforms",
};

export function zoneName(zone) {
  return NAMES[zone] || "";
}

export function isZone(zone) {
  return zone === "none" || Object.hasOwn(MARGINS, zone);
}

/** Margins in pixels for a canvas, rounded like the engine. Null when Off. */
export function zoneMargins(zone, width = REFERENCE.width, height = REFERENCE.height) {
  const base = MARGINS[zone];
  if (!base) return null;
  const sx = width / REFERENCE.width;
  const sy = height / REFERENCE.height;
  return {
    top: Math.round(base.top * sy),
    bottom: Math.round(base.bottom * sy),
    left: Math.round(base.left * sx),
    right: Math.round(base.right * sx),
  };
}

/** The unsafe strips and the safe box as percentages of the 9:16 frame. */
export function overlayBoxes(zone, width = REFERENCE.width, height = REFERENCE.height) {
  const m = zoneMargins(zone, width, height);
  if (!m) return null;
  const pct = (value, of) => Math.round((value / of) * 10000) / 100;
  const top = pct(m.top, height);
  const bottom = pct(m.bottom, height);
  const left = pct(m.left, width);
  const right = pct(m.right, width);
  return {
    top,
    bottom,
    left,
    right,
    safe: { top, left, width: Math.round((100 - left - right) * 100) / 100, height: Math.round((100 - top - bottom) * 100) / 100 },
  };
}

/** Engine default: one fourteenth of the canvas height, clamped to 16-72. */
export function defaultFontSize(height) {
  return Math.min(72, Math.max(16, Math.floor(height / 14)));
}

export const DEFAULT_MARGIN_V = 24;

function textBox(width, height, caption) {
  const lines = caption.text.split("\n");
  const font = caption.fontSize;
  const widest = Math.max(0, ...lines.map((line) => [...line].length));
  const textW = Math.min(width, Math.round(widest * font * 0.56));
  const textH = Math.floor((Math.max(1, lines.length) * font * 5) / 4);
  const left = Math.floor(Math.max(0, width - textW) / 2);
  const right = Math.max(0, width - (left + textW));
  const bottom = caption.marginV;
  const top = Math.max(0, height - (bottom + textH));
  return { textW, textH, left, right, bottom, top };
}

function widestLine(text) {
  return Math.max(0, ...String(text).split("\n").map((line) => [...line].length));
}

/**
 * The style that clears a zone for one caption: a bottom margin above the
 * platform chrome and, when the text is wider than the side margins allow, the
 * largest font that fits. Null font_size means no font can fit the line.
 */
function clearingStyle(margins, caption, width, edges) {
  const fix = {};
  if (edges.some((item) => item.edge === "bottom")) fix.margin_v = margins.bottom;
  if (edges.some((item) => item.edge === "left" || item.edge === "right")) {
    const available = width - 2 * Math.max(margins.left, margins.right);
    const perGlyph = widestLine(caption.text) * 0.56;
    const size = perGlyph > 0 ? Math.floor(available / perGlyph) : 0;
    fix.font_size = size >= 16 && size < caption.fontSize ? size : null;
  }
  return Object.keys(fix).length ? fix : null;
}

/**
 * Where a caption sits relative to the zone. `collides` is true when any edge
 * is closer to the frame than the platform chrome allows; `fix` is the render
 * style (`margin_v`, `font_size`) that clears it.
 */
export function captionCheck(zone, caption, width = REFERENCE.width, height = REFERENCE.height) {
  const margins = zoneMargins(zone, width, height);
  const resolved = {
    text: String(caption.text ?? ""),
    fontSize: caption.fontSize || defaultFontSize(height),
    marginV: Number.isFinite(caption.marginV) ? caption.marginV : DEFAULT_MARGIN_V,
  };
  const box = textBox(width, height, resolved);
  if (!margins) return { zone, collides: false, edges: [], box, fix: null, marginV: resolved.marginV };
  const edges = [
    ["bottom", box.bottom, margins.bottom],
    ["top", box.top, margins.top],
    ["right", box.right, margins.right],
    ["left", box.left, margins.left],
  ]
    .filter(([, actual, required]) => actual < required)
    .map(([edge, actual, required]) => ({ edge, actual, required, overlap: required - actual }));
  return {
    zone,
    collides: edges.length > 0,
    edges,
    box,
    marginV: resolved.marginV,
    fix: clearingStyle(margins, resolved, width, edges),
  };
}

/**
 * Check every cue like the QC pass and keep the worst overlap per edge. The
 * returned `fix` clears the whole track: the highest margin and the smallest
 * font any cue needs.
 */
export function cuesCheck(zone, cues, style = {}, width = REFERENCE.width, height = REFERENCE.height) {
  const list = Array.isArray(cues) && cues.length ? cues : [{ text: "Sample caption" }];
  const worst = new Map();
  let marginV = null;
  let fontSize = null;
  let unfittable = false;
  for (const cue of list) {
    const one = captionCheck(zone, { text: cue.text, fontSize: style.fontSize, marginV: style.marginV }, width, height);
    for (const item of one.edges) {
      const seen = worst.get(item.edge);
      if (!seen || item.overlap > seen.overlap) worst.set(item.edge, item);
    }
    if (one.fix?.margin_v) marginV = Math.max(marginV ?? 0, one.fix.margin_v);
    if (one.fix && "font_size" in one.fix) {
      if (one.fix.font_size === null) unfittable = true;
      else fontSize = Math.min(fontSize ?? Infinity, one.fix.font_size);
    }
  }
  const order = ["bottom", "top", "right", "left"];
  const edges = order.filter((edge) => worst.has(edge)).map((edge) => worst.get(edge));
  const fix = marginV !== null || fontSize !== null ? { ...(marginV !== null && { margin_v: marginV }), ...(fontSize !== null && { font_size: fontSize }) } : null;
  return { zone, collides: edges.length > 0, edges, fix, unfittable, cueCount: list.length };
}

/**
 * The caption style the preview shows and a render uses. With "Keep captions
 * safe" on, the style is the one that clears the zone; otherwise it is the
 * engine default. `renderStyle` is the `caption_style` to send with a render,
 * or null when the defaults already clear the zone (or no zone is chosen).
 */
export function captionPlan(zone, cues, keepSafe, width = REFERENCE.width, height = REFERENCE.height) {
  const base = cuesCheck(zone, cues, {}, width, height);
  const fontDefault = defaultFontSize(height);
  if (!keepSafe || !base.fix) {
    return { style: { marginV: DEFAULT_MARGIN_V, fontSize: fontDefault }, check: base, base, renderStyle: null };
  }
  const style = {
    marginV: base.fix.margin_v ?? DEFAULT_MARGIN_V,
    fontSize: base.fix.font_size ?? fontDefault,
  };
  const renderStyle = {};
  if (base.fix.margin_v) renderStyle.margin_v = base.fix.margin_v;
  if (base.fix.font_size) renderStyle.font_size = base.fix.font_size;
  const check = cuesCheck(zone, cues, style, width, height);
  return { style, check, base, renderStyle: Object.keys(renderStyle).length ? renderStyle : null };
}

export function edgeLabel(edge) {
  return { bottom: "Bottom", top: "Top", left: "Left", right: "Right" }[edge] || edge;
}
