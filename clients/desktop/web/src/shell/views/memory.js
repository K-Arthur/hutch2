import { escapeHtml, icon } from "../util.js";

export function renderMemory(item) {
  return `<div class="view-narrow">
    <div class="memory-header">${icon("book", "lg")}<div><h1 class="view-title" tabindex="-1">${escapeHtml(
      item.title,
    )}</h1><p class="view-subtitle">${escapeHtml(item.subtitle)}</p></div></div>
    <hutch-panel><span slot="header" class="panel-title">${escapeHtml(item.path)} · edited ${escapeHtml(
      item.edited,
    )}</span><pre class="memory-lines">${escapeHtml(item.lines.join("\n"))}</pre></hutch-panel>
    <p class="view-note">Memory is a local file you can open and edit. The full memory controls arrive with S2.8.</p>
  </div>`;
}
