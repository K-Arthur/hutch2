import { escapeHtml } from "./util.js";
import {
  expiryLabel,
  metaLine,
  permissionLine,
  riskLevel,
  settledLine,
  stateMark,
  stateWord,
  timeText,
} from "./approval-format.js";
import { canRemember } from "./approval-format.js";
import { computerInboxCard, isComputer } from "./approval-computer-view.js";

function noticeText(notice) {
  if (!notice) return "";
  return `Refused (${notice.code || "refused"}): ${notice.message || "The decision was refused."} The approval stays pending.`;
}

function decisionButtons(card, { compact = false } = {}) {
  if (card.state !== "pending") return "";
  const title = card.what?.title || "approval";
  const danger = ["delete", "pay", "sign"].includes(card.action_class);
  const remember = canRemember(card)
    ? `<hutch-button kind="secondary" size="sm" data-decision="approve_class" aria-label="Always allow for ${escapeHtml(title)}">Always allow…</hutch-button>`
    : "";
  const once = `<hutch-button kind="${danger ? "danger" : "primary"}" size="sm" data-decision="approve_once" aria-label="Approve once: ${escapeHtml(title)}">Approve once</hutch-button>`;
  const deny = `<hutch-button kind="secondary" size="sm" data-decision="deny" aria-label="Deny: ${escapeHtml(title)}">Deny</hutch-button>`;
  const review = compact
    ? ""
    : `<a class="approval-review" href="#/approvals?approval=${encodeURIComponent(card.id)}">Review</a>`;
  return `<div class="approval-actions">${once}${remember}${deny}<span class="approval-actions-spacer"></span>${review}</div>`;
}

export function inboxCard(card, notice = "", focused = false, practice = false) {
  if (isComputer(card)) return computerInboxCard(card, notice, focused, practice);
  const title = card.what?.title || "Approval requested";
  const sentence = card.what?.text || "Not recorded in the store";
  const risk = riskLevel(card);
  const batching = card.batching || {};
  const flagged = card.why?.reason_code === "park_intent_mismatch" || card.flagged === true;
  return `<article class="approval-item${focused ? " approval-focused" : ""}" data-approval-card="${escapeHtml(
    card.id,
  )}" data-approval-id="${escapeHtml(card.id)}" data-approval-state="${escapeHtml(card.state || "pending")}" data-batching="${
    batching.batched ? "batched" : "interrupts"
  }" data-low-risk="${batching.low_risk === true}" data-risk="${escapeHtml(risk)}" tabindex="-1"${
    focused ? ' data-focused="true"' : ""
  }>
    <div class="approval-item-head">
      ${stateMark(card.state || "pending")}
      <span class="approval-expiry">${escapeHtml(expiryLabel(card))}</span>
    </div>
    <h3 class="approval-item-title">${escapeHtml(title)}</h3>
    <p class="approval-item-sentence">${escapeHtml(sentence)}</p>
    <p class="approval-item-meta">${escapeHtml(metaLine(card))}</p>
    <p class="approval-item-perm">${escapeHtml(permissionLine(card))}</p>
    ${flagged ? `<p class="approval-notice" role="note">The checker flagged this action. Nothing sends until you decide.</p>` : ""}
    ${notice ? `<p class="approval-notice" role="alert" data-notice>${escapeHtml(noticeText(notice))}</p>` : ""}
    ${decisionButtons(card)}
    ${practice ? '<span class="approval-practice-tag" data-practice-tag>Practice — not real work</span>' : ""}
  </article>`;
}

export function settledRow(card) {
  const title = card.what?.title || "Approval requested";
  const line = settledLine(card);
  return `<a class="approval-settled-row" href="#/approvals?approval=${encodeURIComponent(
    card.id,
  )}" data-approval-card="${escapeHtml(card.id)}" data-approval-id="${escapeHtml(card.id)}" data-approval-state="${escapeHtml(
    card.state,
  )}" data-settled-row>
    <span class="approval-settled-main">
      <span class="approval-settled-title">${escapeHtml(title)}</span>
      <span class="approval-settled-line">${escapeHtml(line)}</span>
    </span>
    ${stateMark(card.state, stateWord(card.state))}
  </a>`;
}

export function rememberedPanel() {
  return `<section class="approval-rail-card" aria-label="Remembered permissions">
    <div class="approval-rail-head">
      <h2>Remembered permissions</h2>
      <a class="approval-rail-link" href="#/settings/rules">Settings · Rules</a>
    </div>
    <p>Approve once applies to this request only. Nothing is remembered and no rule is saved.</p>
    <p>Always allow… opens a scope dialog: the exact scope, up to 100 uses and 7 days by default. You can edit or revoke it in Settings · Rules.</p>
    <p>Pay, sign, delete and new sends can never be remembered. A send rule can only cover replies to the same recipients in a thread you already used, with no attachment.</p>
  </section>`;
}

function nextExpiry(pending) {
  const times = pending
    .map((card) => new Date(card.expires_at || "").getTime())
    .filter((value) => !Number.isNaN(value) && value > Date.now());
  if (!times.length) return null;
  return Math.ceil((Math.min(...times) - Date.now()) / 60000);
}

export function waitingNowPanel(pending) {
  if (!pending.length) {
    return `<section class="approval-rail-card" aria-label="Waiting now">
      <div class="approval-rail-head"><h2>Waiting now</h2><span>0 open</span></div>
      <p>Nothing is waiting. Requests appear here as soon as policy parks an action.</p>
    </section>`;
  }
  const oldest = [...pending].sort((a, b) =>
    String(a.requested_at || "").localeCompare(String(b.requested_at || "")),
  )[0];
  const next = nextExpiry(pending);
  return `<section class="approval-rail-card" aria-label="Waiting now">
    <div class="approval-rail-head"><h2>Waiting now</h2><span>${pending.length} open</span></div>
    <p>Oldest request arrived at ${escapeHtml(timeText(oldest.requested_at))}. ${
      next == null ? "No upcoming expiry recorded." : `The next expiry is in ${next} min.`
    }</p>
    <p>Requests expire on their own. An expired request fails closed: nothing runs.</p>
  </section>`;
}

export function statePanel(title, status, body, action = "") {
  return `<section class="approval-state-card">
    <div class="approval-rail-head"><h2>${escapeHtml(title)}</h2><span>${escapeHtml(status)}</span></div>
    <p>${escapeHtml(body)}</p>
    ${action}
  </section>`;
}

export function emptyWaitingPanel() {
  return `<section class="approval-empty" data-approval-empty>
    <h2>Nothing is waiting</h2>
    <p>When Hutch parks an action before changing a file or sending something, it appears here with what it wants to do and why. Low-risk writes may wait in the morning brief.</p>
    <a class="row-action" href="#/feed" data-review-brief>Review morning brief</a>
  </section>`;
}

export function errorState(error, practice = false) {
  const message = String(error || "");
  const disconnected = /channel|daemon|connect|refused|timeout|unreachable/i.test(message);
  const title = disconnected ? "Cannot reach the engine" : "Approvals are not available";
  const status = disconnected ? "Disconnected" : "Unavailable";
  const body = disconnected
    ? "Hutch cannot reach this computer's local engine. Waiting requests are kept, and nothing can be approved until the connection returns."
    : "This computer has no policy layer to check actions, so nothing can be approved or denied here. No waiting request was changed.";
  const action = disconnected
    ? '<button class="row-action approval-retry" type="button" data-approvals-retry>Retry</button>'
    : '<a class="row-action" href="#/settings/rules">Open Settings</a>';
  return `<div class="approvals-view" data-approvals-view data-available="false"${
    practice ? ' data-practice="true"' : ""
  }>
    <header class="view-header"><h1 class="view-title">Approvals</h1><p class="view-subtitle">Parked actions that need a person.</p></header>
    <div class="approval-state-grid">${statePanel(title, status, body, action)}</div>
  </div>`;
}

export function loadingState() {
  return `<div class="approvals-view" data-approvals-view data-available="loading" data-approvals-loading>
    <header class="view-header"><h1 class="view-title">Approvals</h1><p class="view-subtitle">Loading approvals…</p></header>
    ${statePanel(
      "Loading approvals",
      "Loading",
      "Reading waiting requests from the transcript store on this computer.",
      '<div class="approval-skeleton" aria-hidden="true"></div>',
    )}
  </div>`;
}
