import { escapeHtml as e } from "../util.js";

function draftRow(draft) {
  return `<li class="queue-row"><span class="queue-name"><strong>${e(draft.label)}</strong><small>${e(draft.detail)}</small></span>
    <span class="queue-when">${e(draft.when)}</span></li>`;
}

/** Queue drafts dialog from Figma `Desktop / 27h`. It only adds drafts to the Studio calendar. */
export function renderQueueDialog({ drafts = [], busy = false, file = "" } = {}) {
  const n = drafts.length;
  const test = /-draft-480p-/.test(file);
  const fileLine = file
    ? `<p class="queue-file">File: <span class="studio-mono">${e(file)}</span>${test ? `<strong> This is a 480p test render. Render the final before anything is posted.</strong>` : ""}</p>`
    : "";
  return `<div class="queue-scrim" data-queue-scrim>
    <div class="queue-dialog" data-queue-dialog role="dialog" aria-modal="true" aria-labelledby="queue-title" tabindex="-1">
      <h2 id="queue-title" class="qc-title">Queue ${n} draft${n === 1 ? "" : "s"}?</h2>
      ${fileLine}
      <ul class="queue-list">${drafts.map(draftRow).join("")}</ul>
      <ul class="queue-notes"><li>Nothing posts automatically.</li><li>Each draft needs your approval in the calendar.</li></ul>
      <footer class="queue-foot">
        <hutch-button kind="ghost" size="sm" data-queue-action="cancel">Cancel</hutch-button>
        <hutch-button kind="primary" size="sm" data-queue-action="confirm"${busy ? " loading disabled" : ""}>Queue drafts</hutch-button>
      </footer>
    </div>
  </div>`;
}
