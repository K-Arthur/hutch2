import { escapeHtml } from "../util.js";

function previewLines(content) {
  return String(content || "")
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line) => {
      if (line.startsWith("#")) return `<h4 class="feed-preview-heading">${escapeHtml(line.replace(/^#+\s*/, ""))}</h4>`;
      if (/^[-*]\s+/.test(line)) return `<p class="feed-preview-item">• ${escapeHtml(line.replace(/^[-*]\s+/, ""))}</p>`;
      return `<p class="feed-preview-item">${escapeHtml(line)}</p>`;
    })
    .join("");
}

export function renderFeedEditor(data) {
  const content = data?.content || "";
  const versions = data?.versions || [];
  const versionRows = versions.length
    ? versions
        .map(
          (v) => `<div class="rail-row">
            <span>${escapeHtml(v.label || v.id)}</span>
            <button class="text-link" type="button" data-restore-version="${escapeHtml(v.id)}">Restore</button>
          </div>`,
        )
        .join("")
    : `<p class="rail-copy">No earlier versions saved yet.</p>`;
  return `<div class="feed-layout" data-feed-editor>
    <div class="feed-main">
      <hutch-panel>
        <span slot="header" class="panel-title">Feed instructions (Markdown)</span>
        <textarea class="feed-editor-area" rows="16" data-feed-editor-text aria-label="Feed instructions">${escapeHtml(content)}</textarea>
        <div class="feed-editor-foot">
          <span class="muted">Saved on this computer. The daemon's watchers and morning brief do not read this file yet.</span>
          <div class="actions">
            <a class="row-action" href="#/feed">Cancel</a>
            <hutch-button kind="primary" size="md" data-action="save-feed-instructions">Save</hutch-button>
          </div>
        </div>
      </hutch-panel>
      <hutch-panel>
        <span slot="header" class="panel-title">Preview</span>
        <div class="feed-preview" data-feed-preview>${previewLines(content)}</div>
      </hutch-panel>
    </div>
    <aside class="feed-rail" aria-label="Earlier versions">
      <hutch-panel>
        <span slot="header" class="rail-title">EARLIER VERSIONS</span>
        ${versionRows}
      </hutch-panel>
    </aside>
  </div>`;
}

export function openPlanEstimateDialog(card, { onStart }) {
  const existing = document.querySelector("[data-plan-dialog]");
  if (existing) existing.remove();
  const dialog = document.createElement("dialog");
  dialog.className = "confirm-dialog";
  dialog.dataset.planDialog = "true";
  const steps = (card.plan_steps || ["Investigate the item", "Prepare a draft for your review"])
    .map((s) => `<li>${escapeHtml(s)}</li>`)
    .join("");
  dialog.innerHTML = `<div class="confirm-shell">
    <h2>${escapeHtml(card.title)}</h2>
    <p class="muted">${escapeHtml(card.source || "")}</p>
    <div class="plan-box">
      <div class="plan-label">HUTCH WILL</div>
      <ul>${steps}</ul>
    </div>
    <p class="plan-safety">Won't send or write outside your workspace without approval.</p>
    <p class="muted">Estimate: ${escapeHtml(card.estimate || "$0.01 – $0.05")}</p>
    <footer class="confirm-actions">
      <button class="row-action" type="button" data-plan-cancel>Not now</button>
      <hutch-button kind="primary" size="md" data-plan-start>Start</hutch-button>
    </footer>
  </div>`;
  dialog.addEventListener("click", (event) => {
    if (event.target?.closest?.("[data-plan-cancel]") || event.target === dialog) {
      dialog.close();
      dialog.remove();
      return;
    }
    if (event.target?.closest?.("[data-plan-start]")) {
      dialog.close();
      dialog.remove();
      onStart();
    }
  });
  document.body.appendChild(dialog);
  dialog.showModal();
}
