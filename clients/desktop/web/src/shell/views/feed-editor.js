import { escapeHtml } from "../util.js";
import { gutterText, lineDiffSummary, versionDate } from "../feed-editor-model.js";

function versionRows(versions) {
  if (!versions.length) return `<p class="rail-copy">No earlier versions saved yet.</p>`;
  return versions
    .map(
      (v) => `<div class="rail-row feed-version-row">
        <span class="feed-version-label">${escapeHtml(v.label || v.id)}</span>
        <span class="feed-version-date">${escapeHtml(versionDate(v.saved_at))}</span>
        <button class="text-link" type="button" data-restore-version="${escapeHtml(v.id)}">Restore</button>
      </div>`,
    )
    .join("");
}

function importNotice(data) {
  if (!data?.import_error) return "";
  const draft = data.draft ? " Your earlier text is below as an unsaved draft. Shorten it if needed, then Save." : "";
  return `<p class="form-error" role="alert" data-feed-import-error>${escapeHtml(data.import_error)}${draft}</p>`;
}

export function renderFeedEditor(data) {
  const content = data?.content || "";
  const shown = data?.draft ?? content;
  const versions = data?.versions || [];
  return `<div class="feed-layout" data-feed-editor>
    <h1 class="sr-only" tabindex="-1">Feed instructions</h1>
    <div class="feed-main">
      ${importNotice(data)}
      <div class="feed-editor-frame">
        <pre class="feed-editor-gutter" aria-hidden="true" data-feed-gutter>${gutterText(shown)}</pre>
        <textarea class="feed-editor-area" data-feed-editor-text wrap="off" spellcheck="false" aria-label="Feed instructions">${escapeHtml(shown)}</textarea>
      </div>
      <p class="feed-editor-foot" data-feed-diff aria-live="polite">${escapeHtml(lineDiffSummary(content, shown).text)}</p>
      <p class="feed-editor-note">Saved by Hutch's engine, with every version kept. Nothing reads it on a schedule yet, so the feed does not act on it.</p>
    </div>
    <aside class="feed-rail" aria-label="Earlier versions">
      <hutch-panel>
        <span slot="header" class="rail-title">EARLIER VERSIONS</span>
        ${versionRows(versions)}
        ${versions.length ? `<p class="rail-copy">Restoring a version keeps this one in the list.</p>` : ""}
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
