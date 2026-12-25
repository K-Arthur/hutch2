import { EXPORT_PRESETS, canvasProblem, defaultPreset, outputPath, presetById, presetInfo, renderOptions } from "./creator-presets.js";
import { isZone } from "./safe-zones.js";
import { captionVars, planFor, reportHtml, windowHtml } from "./views/creator-stage.js";
import { thumbnailCardHtml } from "./views/creator-actions.js";
import { isVertical } from "./views/creator-video-model.js";

/**
 * Safe-zone overlay, export preset and thumbnail behaviour for the Video
 * studio. Everything here updates the existing DOM in place so the `<video>`
 * element (and its decoder) is never rebuilt by a toggle.
 */
export function createStageController(root, ctx, hooks) {
  const ui = (ctx.state.creatorUi ||= {});
  const api = ctx.api;

  function zone() {
    if (isZone(ui.safeZone)) return ui.safeZone;
    return isVertical(hooks.getProject()) ? "vertical_universal" : "none";
  }

  function presetId() {
    return presetById(ui.exportPreset) ? ui.exportPreset : defaultPreset(hooks.getProject());
  }

  function paint() {
    const project = hooks.getProject();
    const current = zone();
    const plan = planFor(current, project, ui.keepCaptionsSafe);
    const stage = root.querySelector("[data-creator-stage]");
    if (stage) {
      stage.dataset.zone = current;
      stage.setAttribute("style", captionVars(plan));
    }
    const win = root.querySelector("[data-creator-window]");
    if (win) win.innerHTML = windowHtml(current, plan, project);
    const report = root.querySelector("[data-creator-safe-report]");
    if (report) report.innerHTML = reportHtml(current, plan, project, ui.keepCaptionsSafe);
    root.querySelectorAll("[data-creator-safezone]").forEach((btn) => {
      btn.setAttribute("aria-checked", String(btn.dataset.creatorSafezone === current));
    });
  }

  function paintPreset() {
    const id = presetId();
    root.querySelectorAll("[data-creator-preset]").forEach((btn) => {
      btn.setAttribute("aria-checked", String(btn.dataset.creatorPreset === id));
    });
    const info = root.querySelector("[data-creator-preset-info]");
    if (info) info.textContent = presetInfo(presetById(id));
  }

  function setZone(next) {
    if (!isZone(next)) return;
    ui.safeZone = next;
    paint();
  }

  function toggleKeepSafe() {
    ui.keepCaptionsSafe = !ui.keepCaptionsSafe;
    paint();
  }

  function setPreset(id) {
    const preset = presetById(id);
    if (!preset) return;
    ui.exportPreset = id;
    if (preset.zone) ui.safeZone = preset.zone;
    paintPreset();
    paint();
  }

  /** The preset render request, or an Error saying why it cannot run. */
  function exportRequest() {
    const preset = presetById(presetId());
    const project = hooks.getProject();
    const problem = canvasProblem(preset, project);
    if (problem) throw new Error(problem);
    const plan = planFor(preset.zone || zone(), project, ui.keepCaptionsSafe);
    const hw = ctx.state.preferences?.creator?.hw_encoding || "auto";
    return {
      preset,
      output: outputPath(hooks.getSelectedFile(), preset),
      options: renderOptions(preset, hw, plan),
    };
  }

  function paintThumbnail() {
    const slot = root.querySelector("[data-creator-thumb-slot]");
    if (slot) slot.outerHTML = thumbnailCardHtml(ui.thumbnail);
  }

  async function extractThumbnail(video) {
    const path = hooks.getSelectedFile();
    if (!path) throw new Error("Select a workspace video first.");
    const atUs = Math.round(Math.max(0, Number(video?.currentTime || 0)) * 1_000_000);
    hooks.setNotice("Extracting thumbnail…");
    ui.thumbnail = await api.mediaThumbnail({ path, at_us: atUs });
    paintThumbnail();
    hooks.setNotice(`Thumbnail saved to ${ui.thumbnail.path}.`);
  }

  function dismissThumbnail() {
    ui.thumbnail = null;
    paintThumbnail();
  }

  async function copyThumbnailPath(path) {
    if (!navigator.clipboard?.writeText) throw new Error("Clipboard access is not available in this window.");
    await navigator.clipboard.writeText(path);
    hooks.setNotice(`Copied ${path}.`);
  }

  return {
    presets: EXPORT_PRESETS,
    zone,
    setZone,
    toggleKeepSafe,
    setPreset,
    exportRequest,
    extractThumbnail,
    dismissThumbnail,
    copyThumbnailPath,
  };
}
