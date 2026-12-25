// Export presets for the Video & timeline studio. A preset names the canvas a
// platform wants, the safe zone its caption check uses, and the loudness target.
// Rendering with one never changes the project: a wrong canvas is reported so
// the user decides to Reframe, instead of reframing behind their back.

export const EXPORT_PRESETS = [
  { id: "youtube", label: "YouTube", zone: null, width: 1920, height: 1080, lufs: -14 },
  { id: "shorts", label: "Shorts", zone: "youtube_short", width: 1080, height: 1920, lufs: -14 },
  { id: "reels", label: "Reels", zone: "instagram_reel", width: 1080, height: 1920, lufs: -14 },
  { id: "tiktok", label: "TikTok", zone: "tiktok", width: 1080, height: 1920, lufs: -14 },
];

export function presetById(id) {
  return EXPORT_PRESETS.find((preset) => preset.id === id) || null;
}

export function presetInfo(preset) {
  return `${preset.width}×${preset.height} · 30/60 fps · −${Math.abs(preset.lufs)} LUFS`;
}

function orientation(project) {
  const w = Number(project?.canvas?.width || 0);
  const h = Number(project?.canvas?.height || 0);
  if (!w || !h) return null;
  return h > w ? "vertical" : "horizontal";
}

export function defaultPreset(project) {
  return orientation(project) === "vertical" ? "shorts" : "youtube";
}

export function canvasProblem(preset, project) {
  const have = orientation(project);
  if (!have) return null;
  const wantVertical = preset.height > preset.width;
  if (wantVertical && have === "horizontal") {
    return `${preset.label} needs a 9:16 canvas. Run Reframe 9:16 first.`;
  }
  if (!wantVertical && have === "vertical") {
    return `${preset.label} needs a 16:9 canvas, but this project is 9:16.`;
  }
  return null;
}

/** Options for a final render. `plan` is the caption plan; its style is sent only when it raises the margin. */
export function renderOptions(preset, hw, plan) {
  const options = { hw: hw || "auto", captions: "both", loudnorm_lufs: preset.lufs };
  if (preset.zone && plan?.renderStyle) options.caption_style = plan.renderStyle;
  return options;
}

export function outputPath(selectedFile, preset, now = Date.now()) {
  const stem = String(selectedFile || "output").replace(/\.[^.]+$/, "").split("/").pop() || "output";
  const tag = now.toString(36).slice(-4).padStart(4, "0");
  return `renders/${stem}-${preset.id}-${tag}.mp4`;
}
