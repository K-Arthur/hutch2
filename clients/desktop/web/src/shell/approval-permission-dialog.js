import { escapeHtml } from "./util.js";
import { permissionScope, permissionSummary, standingRuleFor } from "./approval-format.js";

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

function scopeTitle(card, scope) {
  if (scope.kind === "action_class") {
    return card.action_class
      ? `Allow future ${card.action_class} actions?`
      : "Allow future actions?";
  }
  return `Allow future ${scopeVerb(card)} on ${scope.label}?`;
}

function scopePhrase(card, scope) {
  if (scope.kind === "action_class") {
    return card.action_class
      ? `any ${card.action_class} action on this computer`
      : "any action on this computer";
  }
  const noun = card.action_class === "write" ? "write actions" : `${card.action_class || "action"} actions`;
  return `${noun} on ${scope.label} only`;
}

export function permissionDialogHtml(card) {
  const scope = permissionScope(card);
  const canRemember = Boolean(standingRuleFor(card));
  const title = scopeTitle(card, scope);
  const phrase = scopePhrase(card, scope);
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
        <p class="modal-note">Choose below. A remembered permission covers only the scope shown and can be changed or revoked later in Settings · Rules. Deny stays available on the card.</p>
        <div class="permission-option">
          <span><strong>Only this request</strong><br><small>Approve once. Nothing is remembered and no rule is saved.</small></span>
        </div>
        <div class="permission-option">
          <span><strong>${canRemember ? `Allow future ${escapeHtml(scope.kind === "action_class" ? `${card.action_class} actions` : `${scopeVerb(card)} on ${scope.label}`)}` : "Future permission not available for this request"}</strong><br><small>${canRemember ? `${escapeHtml(
            phrase,
          )} · 100 uses · 7 days.` : "The action class or scope is missing."}</small></span>
        </div>
        <div class="approval-panel permission-panel">
          <h2>What this permission allows</h2>
          ${rows}
          <p class="modal-note">Expires ${escapeHtml(expires)} (7 days, local time)</p>
          <p class="modal-note">Applies to ${escapeHtml(phrase)} from this assistant on this computer only</p>
        </div>
        <div class="approval-panel permission-barred">
          <h2>Stays one-time</h2>
          <p>Pay, sign, delete and new sends can never be remembered. A send rule may only cover replies to the same recipients in a thread you already used, with no attachment. New files, other paths and different tools still ask first.</p>
        </div>
      </div>
      <div class="modal-foot">
        <hutch-button kind="secondary" size="sm" data-dialog-decision="approve_once">Approve once only</hutch-button>
        <hutch-button kind="primary" size="sm" data-dialog-decision="approve_class"${canRemember ? "" : " disabled"}>Allow for 7 days</hutch-button>
      </div>
    </div>
  </div>`;
}
