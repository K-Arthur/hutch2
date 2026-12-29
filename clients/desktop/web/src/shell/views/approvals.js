import { escapeHtml, icon } from "../util.js";
import { emptyState, pageHeader } from "../rows.js";
import { approvalCardHtml } from "../approval-view.js";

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
    <div class="approval-rule">
      <p><strong>Batches into the brief:</strong> read, write and network actions that policy parked for review, when cost, policy availability and intent could all be checked.</p>
      <p><strong>Always interrupts:</strong> sends, shell commands, deletes, payments, signatures, installs, configuration changes, and anything parked because cost, policy or intent could not be checked.</p>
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

function cardList(cards, notices, focusId, practice) {
  return cards
    .map((card) => {
      const notice = notices?.[card.id];
      const text = notice
        ? `Refused (${notice.code || "refused"}): ${notice.message || "The decision was refused."} The approval stays pending.`
        : "";
      return approvalCardHtml(card, text, card.id === focusId, practice);
    })
    .join("");
}

function section(title, cards, notices, focusId, practice) {
  if (!cards.length) return "";
  return `<section class="approval-section" aria-label="${escapeHtml(title)}">
    <div class="approval-section-head">
      <h2 class="panel-title">${escapeHtml(title)}</h2>
      <span class="needs-count">${cards.length}</span>
    </div>
    <div class="approval-cards">${cardList(cards, notices, focusId, practice)}</div>
  </section>`;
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

function grantsPanel(grants) {
  const list = Array.isArray(grants) ? grants : [];
  const rows = list.map((grant) => `<div class="setting-row" data-computer-grant="${escapeHtml(grant.run_id)}">
      <div class="setting-copy"><span class="setting-name">${escapeHtml(grant.bot_id)} · ${escapeHtml(grant.domain)}</span>
        <span class="setting-note">Click and type until this run finishes</span></div>
      <hutch-button kind="secondary" size="sm" data-grant-end="${escapeHtml(grant.run_id)}">End</hutch-button>
    </div>`).join("");
  return `<hutch-panel data-computer-grants>
    <span slot="header" class="panel-title">Allowed for a run</span>
    <span class="setting-note">${list.length} active</span>
    ${rows || '<p class="empty">No site is allowed for a run.</p>'}
  </hutch-panel>`;
}

function neverPanel() {
  return `<hutch-panel data-computer-never>
    <span slot="header" class="panel-title">Never allowed</span>
    <div class="setting-row"><div class="setting-copy"><span class="setting-name">Pay, sign, delete</span>
      <span class="setting-note">Take over finishes them in the agent’s browser. Taking over is not in this version.</span></div></div>
    <div class="setting-row"><div class="setting-copy"><span class="setting-name">Password fields</span>
      <span class="setting-note">Agents never read or type them, and screenshots black them out.</span></div></div>
  </hutch-panel>`;
}

export function renderApprovals(view, route, notices, error = "", practice = false) {
  if (error || !view?.available) {
    const message = error || "The approvals inbox could not read the store.";
    return `<div class="approvals-view" data-approvals-view data-available="false"${
      practice ? ' data-practice="true"' : ""
    }>
      ${pageHeader("Approvals", "Parked actions that need a person.")}
      ${practiceBanner(practice)}
      ${emptyState("The approvals inbox could not load", message)}
    </div>`;
  }
  const cards = view.cards || [];
  const pending = cards.filter((card) => card.state === "pending");
  const settled = cards.filter((card) => card.state !== "pending");
  const focusId = route?.query?.get?.("approval") || "";
  const header = pageHeader(
    practice ? "Practice approvals" : "Approvals",
    practice
      ? "One practice action, decided through the real approval queue and transcript store."
      : "Every parked action with what it is, why it parked, what it costs so far, what happens if approved, and Hutch's recommendation from the policy record.",
    icon("shield", "sm"),
  );
  const hasComputer = pending.some((card) => card.kind === "computer")
    || settled.some((card) => card.kind === "computer")
    || (Array.isArray(view.grants) && view.grants.length > 0);
  const computerRail = hasComputer && !practice
    ? `${grantsPanel(view.grants)}${neverPanel()}`
    : "";
  const pendingHtml = pending.length
    ? section("Waiting on you", pending, notices, focusId, practice)
    : `<section class="approval-section" aria-label="Waiting on you">
        <div class="approval-section-head"><h2 class="panel-title">Waiting on you</h2><span class="needs-count">0</span></div>
        ${emptyState(
          practice ? "The practice approval is not waiting" : "Nothing is waiting for your decision",
          practice
            ? "Start the practice approval from Setup, or return to Setup if it was already decided."
            : "Parked actions appear here with their full card. Low-risk items may collect in the morning brief instead.",
        )}
      </section>`;
  const settledHtml = section("Settled", settled, notices, focusId, practice);
  return `<div class="approvals-view" data-approvals-view data-available="true" data-pending="${
    pending.length
  }" data-settled="${settled.length}"${practice ? ' data-practice="true"' : ""}>
    ${header}
    ${practiceBanner(practice)}
    <div class="approvals-layout">
      <div class="approvals-main">${pendingHtml}${settledHtml}</div>
      <aside class="approvals-rail" aria-label="${practice ? "Practice approval" : "Approval settings and regret"}">
        ${computerRail}
        ${practice ? practicePanel(view) : settingPanel(view.settings)}
        ${practice ? "" : regretPanel(view.regret)}
      </aside>
    </div>
  </div>`;
}
