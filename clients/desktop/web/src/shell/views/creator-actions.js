import { escapeHtml } from "../util.js";
import { EXPORT_PRESETS, presetInfo } from "../creator-presets.js";
import { formatTimeUs } from "./creator-video-model.js";

const THUMB_LIMIT_BYTES = 2 * 1024 * 1024;

function kb(bytes) {
  const n = Number(bytes || 0);
  return n >= 1024 * 1024 ? `${(n / 1024 / 1024).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`;
}

export function presetToggleHtml(selected) {
  return EXPORT_PRESETS.map(
    (preset) =>
      `<button type="button" role="radio" aria-checked="${preset.id === selected}" class="studio-seg-option" data-creator-preset="${preset.id}">${preset.label}</button>`,
  ).join("");
}

export function quickActionsHtml(presetId) {
  const preset = EXPORT_PRESETS.find((item) => item.id === presetId) || EXPORT_PRESETS[0];
  return `<section class="creator-actions-bar" role="toolbar" aria-label="Video quick actions">
    <div class="creator-actions-row">
      <hutch-button kind="secondary" size="sm" data-creator-action="trim-silence">Remove silences</hutch-button>
      <hutch-button kind="secondary" size="sm" data-creator-action="generate-captions">Generate captions</hutch-button>
      <hutch-button kind="secondary" size="sm" data-creator-action="reframe-916">Reframe 9:16</hutch-button>
      <hutch-button kind="secondary" size="sm" data-creator-action="extract-thumbnail">Extract thumbnail</hutch-button>
      <hutch-button kind="secondary" size="sm" data-creator-action="open-videogen">Generate B-roll</hutch-button>
      <hutch-button kind="secondary" size="sm" data-creator-action="undo">Undo</hutch-button>
    </div>
    <div class="creator-actions-row creator-export-row">
      <span class="studio-overline">EXPORT PRESET</span>
      <div class="studio-seg creator-preset-seg" role="radiogroup" aria-label="Export preset" data-creator-preset-group>${presetToggleHtml(preset.id)}</div>
      <span class="creator-preset-info" data-creator-preset-info>${escapeHtml(presetInfo(preset))}</span>
      <hutch-button kind="primary" size="sm" data-creator-action="render-export">Render export</hutch-button>
    </div>
  </section>`;
}

/** The result card for Extract thumbnail; empty until a frame has been taken. */
export function thumbnailCardHtml(thumb) {
  if (!thumb?.path) return `<div data-creator-thumb-slot hidden></div>`;
  const name = String(thumb.path).split("/").pop();
  const dims = thumb.width && thumb.height ? `${thumb.width}×${thumb.height} · ` : "";
  const under = Number(thumb.size_bytes) <= THUMB_LIMIT_BYTES ? "under 2 MB" : "over the 2 MB YouTube limit";
  return `<section class="studio-panel creator-thumb" data-creator-thumb-slot>
    <span class="studio-overline">EXTRACTED THUMBNAIL</span>
    <div class="creator-thumb-body">
      <div class="creator-thumb-tile" aria-hidden="true"><span>▣</span></div>
      <div class="creator-thumb-meta">
        <span class="studio-mono">${escapeHtml(name)}</span>
        <span>${escapeHtml(dims)}${kb(thumb.size_bytes)}</span>
        <span>frame at ${escapeHtml(formatTimeUs(thumb.at_us))} · ${escapeHtml(under)}</span>
      </div>
    </div>
    <div class="creator-thumb-actions">
      <button type="button" class="row-action" data-creator-action="copy-thumbnail-path" data-path="${escapeHtml(thumb.path)}">Copy path</button>
      <button type="button" class="row-action" data-creator-action="dismiss-thumbnail">Dismiss</button>
    </div>
  </section>`;
}
