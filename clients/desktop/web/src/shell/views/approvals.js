import { escapeHtml } from "../util.js";
import {
  emptyWaitingPanel,
  errorState,
  inboxCard,
  rememberedPanel,
  settledRow,
  waitingNowPanel,
} from "../approval-inbox-view.js";
import { detailView } from "../approval-detail-view.js";

function grantsPanel(grants) {
  const list = Array.isArray(grants) ? grants : [];
  const rows = list.map((grant) => `<div class="approval-grant-row" data-computer-grant="${escapeHtml(grant.run_id)}">
      <div class="approval-grant-copy"><strong>${escapeHtml(grant.bot_id)} · ${escapeHtml(grant.domain)}</strong>
        <span>Click and type until this run finishes</span></div>
      <hutch-button kind="secondary" size="sm" data-grant-end="${escapeHtml(grant.run_id)}" aria-label="End ${escapeHtml(grant.domain)} for this run">End</hutch-button>
    </div>`).join("");
  return `<section class="approval-rail-card" data-computer-grants aria-label="Allowed for a run">
    <div class="approval-rail-head"><h2>Allowed for a run</h2><span>${list.length} active</span></div>
    ${rows || '<p>No site is allowed for a run.</p>'}
  </section>`;
}

function neverPanel() {
  return `<section class="approval-rail-card" data-computer-never aria-label="Never allowed">
    <div class="approval-rail-head"><h2>Never allowed</h2></div>
    <p><strong>Pay, sign, delete</strong><br>Taking over finishes them in the assistant’s browser; taking over is not in this version.</p>
    <p><strong>Password fields</strong><br>Agents never read or type them, and screenshots black them out.</p>
  </section>`;
}

function settingPanel(settings) {
  const on = settings?.batch_low_risk !== false;
  const buttons = [
    ["on", "On"],
    ["off", "Off"],
  ]
    .map(
      ([value, label]) => `<button class="segment" type="button" data-batch-setting="${value}" aria-pressed="${
        (value === "on") === on
      }">${label}</button>`,
    )
    .join("");
  return `<hutch-panel data-batch-panel data-batch-value="${on ? "on" : "off"}">
    <span slot="header" class="panel-title">Morning brief batching</span>
    <div class="setting-row">
      <div class="setting-copy">
        <span class="setting-name">Batch low-risk approvals into the morning brief</span>
        <span class="setting-note">${
          on
            ? "On — low-risk parked actions collect in the morning brief instead of interrupting."
            : "Off — every parked item interrupts and waits in the inbox."
        }</span>
      </div>
      <div class="segmented" role="group" aria-label="Batch low-risk approvals">${buttons}</div>
    </div>
    <p class="view-note">The setting is saved on this computer and affects the next parked item. Every item still appears in the inbox.</p>
  </hutch-panel>`;
}

function regretPanel(regret) {
  if (!regret || regret.available === false) {
    return `<hutch-panel data-regret-panel data-regret-available="false">
      <span slot="header" class="panel-title">Regret rate</span>
      <p class="view-note">${escapeHtml(regret?.reason || "The store could not provide the regret rate.")}</p>
      <p class="view-note">${escapeHtml(regret?.definition || "")}</p>
    </hutch-panel>`;
  }
  return `<hutch-panel data-regret-panel data-regret-available="true" data-regret-approved="${
    regret.approved_decisions
  }" data-regret-undone="${regret.undone}">
    <span slot="header" class="panel-title">Regret rate</span>
    <div class="regret-value" data-regret-label>${escapeHtml(regret.label)}</div>
    ${regret.note ? `<p class="view-note" data-regret-note>${escapeHtml(regret.note)}</p>` : ""}
    <p class="regret-definition" data-regret-definition>${escapeHtml(regret.definition)}</p>
    <p class="view-note">Window: last ${escapeHtml(regret.window_days)} days. Source: ${escapeHtml(
      regret.source,
    )}.</p>
  </hutch-panel>`;
}

function practicePanel(view) {
  const runId = view?.cards?.[0]?.run_id || "";
  return `<hutch-panel data-practice-panel data-practice-source="${escapeHtml(view?.source || "practice_store")}">
    <span slot="header" class="panel-title">Practice store</span>
    <p class="view-note">This inbox is reading the practice transcript. The policy gate, approval queue and decision route are real; the practice action writes only inside the practice folder.</p>
    ${runId ? `<p class="view-note">Practice run: <code>${escapeHtml(runId)}</code></p>` : ""}
    <a class="row-action" href="#/onboarding" data-practice-return>Back to setup</a>
  </hutch-panel>`;
}

function practiceBanner(practice) {
  if (!practice) return "";
  return `<section class="practice-banner" data-practice-banner role="note">
    <div class="practice-banner-main">
      <hutch-badge state="idle" label="Practice"></hutch-badge>
      <div>
        <strong>Practice approval — not real work.</strong>
        <p>The card below is a scripted practice action decided through the real approval lifecycle. Nothing here touches your real workspace or history.</p>
      </div>
    </div>
    <a class="row-action" href="#/onboarding" data-practice-return>Back to setup</a>
  </section>`;
}

function pendingSection(pending, notices, focusId, practice) {
  const cards = pending
    .map((card) => inboxCard(card, notices?.[card.id], card.id === focusId, practice))
    .join("");
  return `<section class="approval-section" aria-label="Waiting on you">
    <div class="approval-section-head">
      <h2 class="panel-title">Waiting on you</h2>
      <span class="approval-count">${pending.length} request${pending.length === 1 ? "" : "s"}</span>
    </div>
    <div class="approval-cards">${cards}</div>
  </section>`;
}

function settledSection(settled, notices) {
  if (!settled.length) return "";
  const noticesHtml = settled
    .filter((card) => notices?.[card.id])
    .map(
      (card) =>
        `<p class="approval-notice" role="alert" data-notice>Refused (${escapeHtml(
          notices[card.id].code || "refused",
        )}): ${escapeHtml(notices[card.id].message || "The decision was refused.")}</p>`,
    )
    .join("");
  const rows = settled.map(settledRow).join("");
  return `<section class="approval-section approval-settled" aria-label="Settled">
    <div class="approval-section-head">
      <h2 class="panel-title">Earlier today</h2>
      <span class="approval-count">${settled.length} settled</span>
    </div>
    ${noticesHtml}
    <div class="approval-settled-list">${rows}</div>
  </section>`;
}

function heading(pending, practice) {
  const title = practice ? "Practice approvals" : "Approvals";
  const subtitle = practice
    ? "One practice action, decided through the real approval queue and transcript store."
    : "Each parked action shows what Hutch wants to do, why it stopped, and what approving allows. Every decision is explicit and recorded.";
  const status = pending.length
    ? `<span class="approval-head-status" data-state-kind="waiting"><span class="approval-shape" aria-hidden="true"></span>${pending.length} waiting on you</span>`
    : `<span class="approval-head-status" data-state-kind="ok"><span class="approval-shape" aria-hidden="true"></span>All caught up</span>`;
  return `<header class="approvals-head">
      <h1 class="view-title">${escapeHtml(title)} ${status}</h1>
      <p class="view-subtitle">${escapeHtml(
        practice
          ? subtitle
          : pending.length
            ? subtitle
            : "Nothing is waiting. These are the last outcomes; each row names who decided or why it ended.",
      )}</p>
    </header>`;
}

export function renderApprovals(view, route, notices, error = "", practice = false) {
  if (error || !view?.available) return errorState(error || "The approvals inbox could not read the store.", practice);
  const cards = view.cards || [];
  const pending = cards.filter((card) => card.state === "pending");
  const settled = cards.filter((card) => card.state !== "pending");
  const focusId = route?.query?.get?.("approval") || "";
  if (focusId) {
    const card = cards.find((item) => item.id === focusId);
    if (card) {
      return `<div class="approvals-view approvals-detail-view" data-approvals-view data-available="true" data-pending="${
        pending.length
      }" data-settled="${settled.length}"${practice ? ' data-practice="true"' : ""}>
        ${practiceBanner(practice)}
        ${detailView(card, notices?.[card.id], practice)}
      </div>`;
    }
  }
  const pendingHtml = pending.length
    ? pendingSection(pending, notices, "", practice)
    : `<section class="approval-section" aria-label="Waiting on you">
        <div class="approval-section-head"><h2 class="panel-title">Waiting on you</h2><span class="approval-count">0 requests</span></div>
        ${emptyWaitingPanel()}
      </section>`;
  const main = `${pendingHtml}${settledSection(settled, notices)}`;
  const hasComputer =
    cards.some((card) => card.kind === "computer") ||
    (Array.isArray(view.grants) && view.grants.length > 0);
  const computerRail = hasComputer && !practice ? `${grantsPanel(view.grants)}${neverPanel()}` : "";
  const rail = practice
    ? `${practicePanel(view)}`
    : `${computerRail}${rememberedPanel()}${waitingNowPanel(pending)}
      <details class="approval-more-settings">
        <summary>Approval settings</summary>
        ${settingPanel(view.settings)}
        ${regretPanel(view.regret)}
      </details>`;
  return `<div class="approvals-view" data-approvals-view data-available="true" data-pending="${
    pending.length
  }" data-settled="${settled.length}"${practice ? ' data-practice="true"' : ""}>
    ${heading(pending, practice)}
    ${practiceBanner(practice)}
    <div class="approvals-layout">
      <div class="approvals-main">${main}</div>
      <aside class="approvals-rail" aria-label="${practice ? "Practice approval" : "Approval settings"}">${rail}</aside>
    </div>
  </div>`;
}
