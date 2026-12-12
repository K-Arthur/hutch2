import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";

const styles = `
  :host { display: block; max-width: var(--approval-width); }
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
  .head { display: flex; align-items: center; gap: var(--space-10); flex-wrap: wrap; }
  .dot {
    width: var(--status-dot);
    height: var(--status-dot);
    border-radius: 50%;
    background: var(--color-warning);
    flex: none;
  }
  .title { margin: 0; font: var(--font-label-strong); letter-spacing: var(--track-label-strong); }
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
  .preview {
    padding: var(--space-12) var(--space-14);
    border-radius: var(--radius-10);
    background: var(--color-web-card);
    color: var(--color-web-ink);
    font: var(--font-body-small);
    letter-spacing: var(--track-body-small);
  }
  .facts { display: flex; gap: var(--space-14); flex-wrap: wrap; color: var(--color-text-tertiary); font: var(--font-meta); }
  .fact { display: inline-flex; align-items: center; gap: var(--space-4); }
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
  @media (max-width: 760px) { .decisions { gap: var(--space-10); } .expiry { margin-left: 0; } }
`;

const DEFAULTS = {
  title: "Mail wants to send an email",
  since: "waiting 4 min",
  what: "Reply to Dana Okafor · dana@harbourlane.co · “Re: Workshop room on 14 March”",
  target: "Dana Okafor",
  preview:
    "Hi Dana, we would like the Tagus Room on Friday 14 March for 18 people, " +
    "9:00 to 17:00. Could you confirm whether the projector is included? Best, Sam",
  cost: "No cost",
  expires: "Expires in 56 min",
};

const MESSAGES = {
  approve_once: "You allowed Mail to send the email once.",
  approve_class: "You allowed Mail to always send replies like this.",
  deny: "You denied sending the email.",
  edit: "Draft opened for editing.",
};

class HutchApprovalCard extends HutchElement {
  static sheet = makeSheet(styles);
  static observedAttributes = [
    "title", "since", "what", "target", "preview", "cost", "cost-known",
    "expires", "recommendation", "reason", "details", "approval-id",
  ];

  connectedCallback() {
    super.connectedCallback();
    this.addEventListener("click", (event) => {
      const path = event.composedPath();
      const toggle = path.find((node) => node?.classList?.contains("toggle"));
      if (toggle) {
        const expanded = this.getAttribute("details") !== "collapsed";
        this.setAttribute("details", expanded ? "collapsed" : "expanded");
        return;
      }
      const action = path.find((node) => node?.dataset?.decision);
      if (action) this.decide(action.dataset.decision);
    });
    this.addEventListener("keydown", (event) => {
      if (event.target.closest?.("button, a, input, textarea, select")) return;
      if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
        event.preventDefault();
        this.decide("approve_class");
      } else if (event.key === "Enter") {
        event.preventDefault();
        this.decide("approve_once");
      } else if (event.key === "Escape") {
        event.preventDefault();
        this.decide("deny");
      }
    });
  }

  decide(decision) {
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

  render() {
    const title = this.getAttribute("title") || DEFAULTS.title;
    const since = this.getAttribute("since") || DEFAULTS.since;
    const what = this.getAttribute("what") || DEFAULTS.what;
    const target = this.getAttribute("target") || DEFAULTS.target;
    const preview = this.getAttribute("preview") || DEFAULTS.preview;
    const cost = this.getAttribute("cost") || DEFAULTS.cost;
    const costKnown = this.getAttribute("cost-known") !== "false";
    const expires = this.getAttribute("expires") || DEFAULTS.expires;
    const recommendation = this.getAttribute("recommendation");
    const reason = this.getAttribute("reason") || "";
    const expanded = this.getAttribute("details") !== "collapsed";
    const costHtml = costKnown
      ? `<span class="cost-value">${escapeHtml(cost)}</span>`
      : '<span class="cost-unknown">Cost unknown: this model has no usable price</span>';
    const recommend = recommendation
      ? `<div class="recommend"><hutch-icon name="sparkle" size="sm"></hutch-icon>
          <span class="rec-label">Hutch recommends</span>
          <span>${escapeHtml(recommendation)}</span>
          ${reason ? `<span class="reason">${escapeHtml(reason)}</span>` : ""}</div>`
      : "";
    const factCost = costKnown ? cost : "Cost unknown";
    const facts = `<span class="fact"><hutch-icon name="globe" size="xs"></hutch-icon> Leaves this computer via Gmail</span>
      <span class="fact"><hutch-icon name="undo" size="xs"></hutch-icon> Can’t be undone once sent</span>
      <span class="fact"><hutch-icon name="coins" size="xs"></hutch-icon> ${escapeHtml(factCost)}</span>`;
    this.shadowRoot.innerHTML = `
      <section class="card" role="group" aria-labelledby="approval-title"
        aria-describedby="approval-summary approval-preview approval-facts approval-cost">
        <div class="head">
          <span class="dot" aria-hidden="true"></span>
          <h2 class="title" id="approval-title">${escapeHtml(title)}</h2>
          <span class="sr-only">Needs you</span>
          <span class="spacer"></span>
          <span class="since">${escapeHtml(since)}</span>
          <button class="toggle" type="button" aria-expanded="${expanded}" aria-controls="approval-details">
            ${expanded ? "Hide details" : "Show details"}
            <hutch-icon name="chev" size="xs"></hutch-icon>
          </button>
        </div>
        <div class="summary" id="approval-summary">
          <hutch-icon name="mail" size="sm"></hutch-icon>
          <span>${escapeHtml(what)}</span>
        </div>
        <div class="details" id="approval-details" ${expanded ? "" : "hidden"}>
          <div class="preview" id="approval-preview"><slot name="preview">${escapeHtml(preview)}</slot></div>
          <div class="facts" id="approval-facts"><slot name="facts">${facts}</slot></div>
          ${recommend}
        </div>
        <div class="cost-row" id="approval-cost">${costHtml}<span class="expiry">${escapeHtml(expires)}</span></div>
        <div class="decisions">
          <span class="decision"><hutch-button kind="primary" size="md"
            aria-label="Allow once: send the email to ${escapeHtml(target)}"
            data-decision="approve_once">Allow once</hutch-button><hutch-kbd>↵</hutch-kbd></span>
          <span class="decision"><hutch-button kind="secondary" size="md"
            aria-label="Always allow Mail to send replies to ${escapeHtml(target)}"
            data-decision="approve_class">Always allow…</hutch-button><hutch-kbd>⌘↵</hutch-kbd></span>
          <span class="decision"><hutch-button kind="ghost" size="md"
            aria-label="Deny sending the email to ${escapeHtml(target)}"
            data-decision="deny">Deny</hutch-button><hutch-kbd>esc</hutch-kbd></span>
          <span class="spacer"></span>
          <hutch-button kind="ghost" size="md"
            aria-label="Edit the draft email to ${escapeHtml(target)}"
            data-decision="edit">Edit draft</hutch-button>
        </div>
        <p class="sr-only" role="status" aria-live="polite"></p>
      </section>`;
  }
}

define("hutch-approval-card", HutchApprovalCard);
