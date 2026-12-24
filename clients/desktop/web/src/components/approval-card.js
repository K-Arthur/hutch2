import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";

const styles = `
  :host { display: block; max-width: var(--approval-width); border-radius: var(--surface-radius); }
  :host(:focus-visible) { outline: var(--focus-ring-width) solid var(--color-focus); outline-offset: var(--focus-ring-offset); }
  .card {
    display: grid;
    gap: var(--space-12);
    padding: var(--space-14) var(--space-16);
    border: var(--border-width) solid var(--color-line-strong);
    border-radius: var(--surface-radius);
    background: var(--color-surface-panel);
    color: var(--color-text-primary);
    box-shadow: var(--shadow-card);
  }
  .card.is-flagged { border-color: var(--color-warning-line); }
  .head { display: flex; align-items: center; gap: var(--space-10); flex-wrap: wrap; }
  .dot {
    width: var(--status-dot);
    height: var(--status-dot);
    border-radius: 50%;
    background: var(--color-warning);
    flex: none;
  }
  .title { margin: 0; font: var(--font-label-strong); letter-spacing: var(--track-label-strong); }
  .practice-tag, .flagged-tag {
    display: inline-flex;
    align-items: center;
    min-height: var(--space-20);
    padding: var(--space-2) var(--space-8);
    border: var(--border-width) solid var(--color-warning-line);
    border-radius: var(--radius-full);
    background: var(--color-warning-wash);
    color: var(--color-warning);
    font: var(--font-micro-strong);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .since { font: var(--font-meta); letter-spacing: var(--track-meta); color: var(--color-text-tertiary); }
  .spacer { flex: 1 1 auto; }
  .toggle {
    display: inline-flex;
    align-items: center;
    gap: var(--space-4);
    min-height: var(--space-24);
    padding: var(--space-2) var(--space-6);
    border: 0;
    border-radius: var(--radius-4);
    background: none;
    color: var(--color-text-secondary);
    font: var(--font-meta);
    letter-spacing: var(--track-meta);
    cursor: pointer;
  }
  .summary { display: flex; align-items: flex-start; gap: var(--space-8); font: var(--font-body-small); letter-spacing: var(--track-body-small); color: var(--color-text-secondary); }
  .details { display: grid; gap: var(--space-12); }
  .fields { display: grid; gap: var(--space-8); }
  .field {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-8) var(--space-10);
    border: var(--border-width) solid var(--color-line);
    border-radius: var(--radius-8);
    background: var(--color-surface-raised);
  }
  .field-label {
    font: var(--font-micro-strong);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--color-text-tertiary);
  }
  .field-value {
    font: var(--font-body-small);
    letter-spacing: var(--track-body-small);
    color: var(--color-text-secondary);
    overflow-wrap: anywhere;
  }
  .missing, .cost-missing { color: var(--color-warning); }
  .preview {
    padding: var(--space-12) var(--space-14);
    border: var(--border-width) solid var(--color-line);
    border-radius: var(--radius-10);
    background: var(--color-surface-sunken);
    color: var(--color-text-primary);
    font: var(--font-body-small);
    letter-spacing: var(--track-body-small);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .facts { display: flex; gap: var(--space-14); flex-wrap: wrap; color: var(--color-text-tertiary); font: var(--font-meta); }
  .fact { display: inline-flex; align-items: center; gap: var(--space-4); }
  .fact.flagged { color: var(--color-warning); }
  .recommend {
    display: grid;
    grid-template-columns: auto auto minmax(0, 1fr);
    align-items: center;
    gap: var(--space-6);
    padding: var(--space-8) var(--space-10);
    border: var(--border-width) solid var(--color-line);
    border-radius: var(--radius-8);
    background: var(--color-surface-raised);
    font: var(--font-meta);
    color: var(--color-text-secondary);
  }
  .recommend .rec-label { font: var(--font-label-small); color: var(--color-text-primary); }
  .recommend .reason { grid-column: 2 / -1; color: var(--color-text-tertiary); }
  .cost-row { display: flex; align-items: center; gap: var(--space-8); flex-wrap: wrap; font: var(--font-meta); color: var(--color-text-tertiary); }
  .cost-value { font: var(--font-mono-data); letter-spacing: var(--track-mono-data); color: var(--color-text-secondary); }
  .cost-unknown { color: var(--color-warning); }
  .expiry { margin-left: auto; }
  .decisions { display: flex; align-items: center; gap: var(--space-16); flex-wrap: wrap; }
  .decision { display: inline-flex; align-items: center; gap: var(--space-6); }
  .notice {
    margin: 0;
    padding: var(--space-8) var(--space-10);
    border: var(--border-width) solid var(--color-warning-line);
    border-radius: var(--radius-8);
    background: var(--color-warning-wash);
    color: var(--color-text-primary);
    font: var(--font-body-small);
    letter-spacing: var(--track-body-small);
  }
  .settled { font: var(--font-meta); letter-spacing: var(--track-meta); color: var(--color-text-secondary); }
  @media (max-width: 760px) { .decisions { gap: var(--space-10); } .expiry { margin-left: 0; } }
`;

const MESSAGES = {
  approve_once: "Allowed once.",
  approve_class: "Standing rule saved.",
  deny: "Denied.",
  edit: "Opened for editing.",
};

const SETTLED_WORDS = {
  approved: "Approved — settled; it cannot be decided from the inbox.",
  denied: "Denied — settled; it cannot be decided from the inbox.",
  expired: "Expired — settled; it cannot be decided from the inbox.",
  withdrawn: "Withdrawn — settled; it cannot be decided from the inbox.",
};

function isMac() {
  return typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform || "");
}

class HutchApprovalCard extends HutchElement {
  static sheet = makeSheet(styles);
  static observedAttributes = [
    "title", "since", "what", "target", "preview", "cost", "cost-known",
    "expires", "recommendation", "reason", "details", "approval-id",
    "variant", "why", "why-missing", "consequence", "consequence-missing",
    "cost-missing", "cost-unknown-label", "what-missing", "options",
    "state", "notice", "practice", "flagged", "flagged-reason", "private-chat", "class-offered",
  ];

  connectedCallback() {
    super.connectedCallback();
    if (!this.hasAttribute("tabindex")) this.setAttribute("tabindex", "0");
    this.dataset.approvalCard = "true";
    this.addEventListener("click", (event) => {
      const path = event.composedPath();
      const toggle = path.find((node) => node?.classList?.contains("toggle"));
      if (toggle) {
        this.toggleDetails();
        return;
      }
      const action = path.find((node) => node?.dataset?.decision);
      if (action) this.decide(action.dataset.decision);
    });
    this.addEventListener("keydown", (event) => {
      if (event.target.closest?.("input, textarea, select")) return;
      if (event.key === "Escape") {
        event.preventDefault();
        this.blur();
        return;
      }
      if (!this.pending()) return;
      const mod = event.metaKey || event.ctrlKey;
      if (mod && event.key === "Enter") {
        event.preventDefault();
        event.stopPropagation();
        this.decide("approve_once");
      } else if (mod && event.key === "Backspace") {
        event.preventDefault();
        event.stopPropagation();
        this.decide("deny");
      } else if (mod && event.key.toLowerCase() === "i") {
        event.preventDefault();
        event.stopPropagation();
        this.toggleDetails();
      }
    });
  }

  toggleDetails() {
    const expanded = this.getAttribute("details") !== "collapsed";
    this.setAttribute("details", expanded ? "collapsed" : "expanded");
  }

  inbox() { return this.getAttribute("variant") === "inbox"; }
  privateCard() { return this.hasAttribute("private-chat"); }
  classOffered() { return this.hasAttribute("class-offered") && !this.privateCard(); }
  pending() {
    const state = this.getAttribute("state");
    return !state || state === "pending";
  }

  decide(decision) {
    if (!this.pending()) return;
    if (this.inbox() && decision === "approve_class" && !this.classOffered()) return;
    if (this.privateCard() && decision === "approve_class") return;
    if (this.inbox() && !["approve_once", "approve_class", "deny"].includes(decision)) return;
    const message = MESSAGES[decision];
    if (!message) return;
    const live = this.shadowRoot.querySelector('[role="status"]');
    if (live) live.textContent = message;
    this.dispatchEvent(new CustomEvent("hutch-approval", {
      bubbles: true,
      composed: true,
      detail: { decision, approvalId: this.getAttribute("approval-id") },
    }));
  }

  fieldHtml(id, label, value, missing) {
    const text = value || "Not recorded in the store";
    return `<div class="field" id="${id}">
      <span class="field-label">${escapeHtml(label)}</span>
      <span class="field-value${missing ? " missing" : ""}"${missing ? ' data-missing="true"' : ""}>${escapeHtml(text)}</span>
    </div>`;
  }

  inboxFields() {
    const why = this.getAttribute("why") || "";
    const consequence = this.getAttribute("consequence") || "";
    return `<div class="fields">
      ${this.fieldHtml("approval-why", "Why it parked", why, this.hasAttribute("why-missing"))}
      ${this.fieldHtml("approval-consequence", "If approved", consequence, this.hasAttribute("consequence-missing"))}
    </div>`;
  }

  recommendationHtml() {
    const rec = this.getAttribute("recommendation");
    const reason = this.getAttribute("reason") || "";
    if (rec === "none") {
      return `<div class="recommend no-rec" data-recommendation="none">
        <hutch-icon name="sparkle" size="sm"></hutch-icon>
        <span class="rec-label">No recommendation</span>
        <span class="reason">${escapeHtml(reason || "The store's record supports no recommendation.")}</span>
      </div>`;
    }
    if (!rec) return "";
    return `<div class="recommend" data-recommendation="${escapeHtml(rec)}"><hutch-icon name="sparkle" size="sm"></hutch-icon>
      <span class="rec-label">Hutch recommends</span>
      <span>${escapeHtml(rec)}</span>
      ${reason ? `<span class="reason">${escapeHtml(reason)}</span>` : ""}</div>`;
  }

  actionsHtml(title, target, flagged) {
    const mac = isMac();
    const approveKey = mac ? "⌘↵" : "Ctrl+↵";
    const denyKey = mac ? "⌘⌫" : "Ctrl+⌫";
    if (flagged) {
      return `<span class="decision"><hutch-button kind="primary" size="md"
        aria-label="Send anyway: ${escapeHtml(title)}"
        data-decision="approve_once">Send anyway</hutch-button><hutch-kbd>${approveKey}</hutch-kbd></span>
      <span class="decision"><hutch-button kind="ghost" size="md"
        aria-label="Keep parked: ${escapeHtml(title)}"
        data-decision="deny">Keep parked</hutch-button><hutch-kbd>${denyKey}</hutch-kbd></span>`;
    }
    if (this.inbox()) {
      const classButton = !this.classOffered()
        ? ""
        : `<span class="decision"><hutch-button kind="secondary" size="md"
        aria-label="Approve class: ${escapeHtml(title)}"
        data-decision="approve_class">Approve class</hutch-button></span>`;
      return `<span class="decision"><hutch-button kind="primary" size="md"
        aria-label="Approve once: ${escapeHtml(title)}"
        data-decision="approve_once">Approve once</hutch-button><hutch-kbd>${approveKey}</hutch-kbd></span>
      ${classButton}
      <span class="decision"><hutch-button kind="ghost" size="md"
        aria-label="Deny: ${escapeHtml(title)}"
        data-decision="deny">Deny</hutch-button><hutch-kbd>${denyKey}</hutch-kbd></span>`;
    }
    return `<span class="decision"><hutch-button kind="primary" size="md"
      aria-label="Allow once for ${escapeHtml(target)}"
      data-decision="approve_once">Allow once</hutch-button><hutch-kbd>${approveKey}</hutch-kbd></span>
    <span class="decision"><hutch-button kind="secondary" size="md"
      aria-label="Always allow for ${escapeHtml(target)}"
      data-decision="approve_class">Always allow…</hutch-button></span>
    <span class="decision"><hutch-button kind="ghost" size="md"
      aria-label="Deny for ${escapeHtml(target)}"
      data-decision="deny">Deny</hutch-button><hutch-kbd>${denyKey}</hutch-kbd></span>`;
  }

  render() {
    const inbox = this.inbox();
    const title = this.getAttribute("title") || "Approval waiting";
    const since = this.getAttribute("since") || "";
    const what = this.getAttribute("what") || "";
    const target = this.getAttribute("target") || "action";
    const preview = this.getAttribute("preview") || "";
    const cost = this.getAttribute("cost") || "No cost";
    const costKnown = this.getAttribute("cost-known") !== "false";
    const costMissing = this.hasAttribute("cost-missing");
    const unknownLabel = this.getAttribute("cost-unknown-label") || "Cost unknown: this model has no usable price";
    const expires = this.getAttribute("expires") || "";
    const expanded = this.getAttribute("details") !== "collapsed";
    const state = this.getAttribute("state") || "pending";
    const notice = this.getAttribute("notice") || "";
    const practice = this.hasAttribute("practice");
    const flagged = this.hasAttribute("flagged");
    const flaggedReason = this.getAttribute("flagged-reason") || "The checker flagged this action. Nothing sends until you decide.";
    const privateCard = this.privateCard();
    const privateNote = privateCard && this.pending()
      ? `<p class="notice private-refusal" data-private-class-refusal role="note">Approve class is refused in a private chat: <strong>private_approval_class_not_supported</strong>. A standing rule would outlive the run; approve once or deny. Approval content is dropped when the run ends.</p>`
      : "";
    const costHtml = costKnown
      ? `<span class="cost-value">${escapeHtml(cost)}</span>`
      : `<span class="${costMissing ? "cost-missing" : "cost-unknown"}"${costMissing ? ' data-missing="true"' : ""}>${escapeHtml(unknownLabel)}</span>`;
    const facts = inbox
      ? ""
      : `<div class="facts" id="approval-facts"><slot name="facts">
          ${flagged ? `<span class="fact flagged"><hutch-icon name="alert" size="xs"></hutch-icon> ${escapeHtml(flaggedReason)}</span>` : ""}
          <span class="fact"><hutch-icon name="coins" size="xs"></hutch-icon> ${escapeHtml(costKnown ? cost : "Cost unknown")}</span>
        </slot></div>`;
    const decisions = !this.pending()
      ? `<div class="settled" data-state="${escapeHtml(state)}">${escapeHtml(SETTLED_WORDS[state] || `${state} — settled.`)}</div>`
      : `<div class="decisions">${this.actionsHtml(title, target, flagged)}</div>`;
    this.shadowRoot.innerHTML = `
      <section class="card${flagged ? " is-flagged" : ""}" role="region" aria-labelledby="approval-title">
        <div class="head">
          <span class="dot" aria-hidden="true"></span>
          <h2 class="title" id="approval-title">${escapeHtml(title)}</h2>
          <span class="sr-only">${this.pending() ? "Needs you" : "Settled"}</span>
          <span class="spacer"></span>
          ${practice ? '<span class="practice-tag" data-practice-tag>Practice — not real work</span>' : ""}
          ${flagged ? '<span class="flagged-tag">Checker flagged</span>' : ""}
          ${since ? `<span class="since">${escapeHtml(since)}</span>` : ""}
          <button class="toggle" type="button" aria-expanded="${expanded}" aria-controls="approval-details">
            ${expanded ? "Hide details" : "Show details"}
            <hutch-icon name="chev" size="xs"></hutch-icon>
          </button>
        </div>
        ${flagged ? `<p class="notice" role="note">${escapeHtml(flaggedReason)}</p>` : ""}
        <div class="summary${this.hasAttribute("what-missing") ? " missing" : ""}" id="approval-summary">
          <hutch-icon name="${inbox ? "shield" : "mail"}" size="sm"></hutch-icon>
          <span>${escapeHtml(what)}</span>
        </div>
        <div class="details" id="approval-details" ${expanded ? "" : "hidden"}>
          ${inbox ? this.inboxFields() : ""}
          <div class="preview" id="approval-preview"><slot name="preview">${escapeHtml(preview)}</slot></div>
          ${facts}
          ${this.recommendationHtml()}
        </div>
        <div class="cost-row" id="approval-cost">${costHtml}<span class="expiry">${escapeHtml(expires)}</span></div>
        ${privateNote}
        ${notice ? `<p class="notice" role="alert" data-notice>${escapeHtml(notice)}</p>` : ""}
        ${decisions}
        <p class="sr-only" role="status" aria-live="polite"></p>
      </section>`;
  }
}

define("hutch-approval-card", HutchApprovalCard);
