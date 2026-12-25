import { escapeHtml as e } from "../util.js";
import { nleFormats } from "./creator-plan-model.js";

/** NLE export menu from Figma `Desktop / 27e`: three exporters, one folder. */
export function renderNleMenu({ outputDir = "" } = {}) {
  const items = nleFormats()
    .map(
      (format) => `<button type="button" role="menuitem" class="nle-item" data-nle-format="${format.id}">
        <span class="nle-item-text"><strong>${e(format.label)}</strong><small>${e(format.detail)}</small></span><kbd>${format.key}</kbd></button>`,
    )
    .join("");
  const folder = outputDir ? `<p class="nle-folder">Saves to <code>${e(outputDir)}</code></p>` : "";
  return `<div class="nle-menu" data-nle-menu role="menu" aria-label="Export NLE timeline">${items}${folder}</div>`;
}

/** Render preset, NLE timeline and publish bundle together (Figma `Desktop / 27`). */
export function renderExportToolbar({ project, presetLabel = "" } = {}, ui = {}) {
  const hasProject = Boolean(project?.project_id);
  const off = hasProject ? "" : " disabled";
  const open = Boolean(ui.nleMenuOpen);
  const menu = open ? renderNleMenu({ outputDir: ui.nleOutputDir || "" }) : "";
  return `<div class="creator-export-bar" role="toolbar" aria-label="Export">
    <hutch-button kind="secondary" size="sm" data-creator-action="render-export"${off}>Render preset${presetLabel ? ` · ${e(presetLabel)}` : ""}</hutch-button>
    <span class="nle-anchor">
      <hutch-button kind="secondary" size="sm" data-creator-action="open-nle-menu" aria-haspopup="menu" aria-expanded="${open}"${off}>Export NLE timeline ▾</hutch-button>
      ${menu}
    </span>
    <hutch-button kind="secondary" size="sm" data-creator-action="export-bundle"${off}>Export publish bundle</hutch-button>
  </div>`;
}
