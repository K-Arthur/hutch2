import { escapeHtml } from "./util.js";
import { permissionSummary, scopeText } from "./approval-format.js";

function scopeVerb(card) {
  return (
    {
      write: "writes",
      execute: "commands",
      network: "requests",
      read: "reads",
      send: "sends",
      other: "actions",
    }[card.action_class] || "actions"
  );
}

export function permissionDialogHtml(card) {
  const title = `Allow future ${scopeVerb(card)} on ${scopeText(card)}?`;
  const expires = new Date(Date.now() + 7 * 24 * 3600 * 1000).toLocaleString([], {
    day: "numeric",
    month: "short",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
  const rows = permissionSummary(card)
    .map(
      ([label, value]) =>
        `<div class="permission-row"><span>${escapeHtml(label)}</span><strong>${escapeHtml(
          value,
        )}</strong></div>`,
    )
    .join("");
  return `<div class="modal-backdrop approval-dialog-backdrop" data-permission-dialog>
    <div class="modal-card approval-dialog" role="dialog" aria-modal="true" aria-labelledby="permission-dialog-title">
      <div class="modal-head">
        <h2 class="modal-title" id="permission-dialog-title">${escapeHtml(title)}</h2>
        <button type="button" class="modal-close" data-dialog-close aria-label="Close">×</button>
      </div>
      <div class="modal-body">
        <p class="modal-note">Choose what this decision allows. A remembered permission covers only the scope shown and can be changed or revoked later in Settings · Rules.</p>
        <label class="permission-option">
          <input type="radio" name="permission-scope" value="once">
          <span><strong>Only this request</strong><br><small>Approve once. Nothing is remembered and no rule is saved.</small></span>
        </label>
        <label class="permission-option permission-option--selected">
          <input type="radio" name="permission-scope" value="future" checked>
          <span><strong>Allow future ${escapeHtml(scopeVerb(card))} on ${escapeHtml(scopeText(card))}</strong><br><small>${escapeHtml(
            card.action_class,
          )} actions on ${escapeHtml(scopeText(card))} only · 100 uses · 7 days.</small></span>
        </label>
        <div class="approval-panel permission-panel">
          <h2>What this permission allows</h2>
          ${rows}
          <p class="modal-note">Expires ${escapeHtml(expires)} (7 days, local time)</p>
          <p class="modal-note">Applies to ${escapeHtml(card.action_class)} actions on ${escapeHtml(scopeText(card))} from this assistant on this computer only</p>
        </div>
        <div class="approval-panel permission-barred">
          <h2>Stays one-time</h2>
          <p>Pay, sign, delete and new sends can never be remembered. A send rule may only cover replies to the same recipients in a thread you already used, with no attachment. New files, other paths and different tools still ask first.</p>
        </div>
      </div>
      <div class="modal-foot">
        <hutch-button kind="secondary" size="sm" data-dialog-decision="approve_once">Approve once only</hutch-button>
        <hutch-button kind="primary" size="sm" data-dialog-decision="approve_class">Allow for 7 days</hutch-button>
      </div>
    </div>
  </div>`;
}

