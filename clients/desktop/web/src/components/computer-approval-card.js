import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";

const styles = `
  :host { display: block; }
  .card {
    display: grid;
    gap: var(--space-12);
    padding: var(--space-14) var(--space-16);
    border: var(--border-width) solid var(--color-line-strong);
    border-radius: var(--surface-radius);
    background: var(--color-surface-panel);
    color: var(--color-text-primary);
  }
  .card.pays { border-color: var(--color-error-line, var(--color-warning-line)); }
  .head { display: flex; align-items: center; gap: var(--space-8); flex-wrap: wrap; }
  .dot { width: var(--status-dot); height: var(--status-dot); border-radius: 50%; background: var(--color-warning); flex: none; }
  .title { margin: 0; font: var(--font-label-strong); letter-spacing: var(--track-label-strong); }
  .tag {
    display: inline-flex; align-items: center; min-height: var(--space-20);
    padding: var(--space-2) var(--space-8);
    border: var(--border-width) solid var(--color-warning-line);
    border-radius: var(--radius-full);
    background: var(--color-warning-wash);
    color: var(--color-warning);
    font: var(--font-micro-strong);
  }
  .tag.bad { border-color: var(--color-error, var(--color-warning-line)); color: var(--color-error, var(--color-warning)); }
  .tag.quiet { border-color: var(--color-line); background: var(--color-surface-raised); color: var(--color-text-secondary); }
  .spacer { flex: 1 1 auto; }
  .since { font: var(--font-meta); color: var(--color-text-tertiary); }
  .body { display: grid; grid-template-columns: minmax(0, 0.95fr) minmax(0, 1.05fr); gap: var(--space-16); align-items: start; }
  .picture { border: var(--border-width) solid var(--color-line); border-radius: var(--radius-8); overflow: hidden; background: var(--color-surface-sunken); min-height: 112px; display: flex; align-items: center; justify-content: center; }
  .picture img { display: block; width: 100%; height: auto; }
  .picture .none { padding: var(--space-16); color: var(--color-text-tertiary); font: var(--font-meta); text-align: center; }
  .copy { display: grid; gap: var(--space-6); min-width: 0; }
  .sentence { margin: 0; font: var(--font-body); color: var(--color-text-primary); }
  .target { margin: 0; font: var(--font-meta); color: var(--color-text-secondary); overflow-wrap: anywhere; }
  .intent { margin: 0; font: var(--font-body-small); color: var(--color-text-secondary); overflow-wrap: anywhere; }
  .notice { margin: 0; padding: var(--space-8) var(--space-10); border: var(--border-width) solid var(--color-warning-line); border-radius: var(--radius-8); background: var(--color-warning-wash); font: var(--font-body-small); }
  .refuse { margin: 0; padding: var(--space-10) var(--space-12); border: var(--border-width) solid var(--color-warning-line); border-radius: var(--radius-8); background: var(--color-surface-raised); font: var(--font-body-small); color: var(--color-text-secondary); }
  .decisions { display: flex; gap: var(--space-8); flex-wrap: wrap; align-items: center; }
  .settled { font: var(--font-meta); color: var(--color-text-secondary); }
  @media (max-width: 680px) { .body { grid-template-columns: 1fr; } }
`;

class HutchComputerApprovalCard extends HutchElement {
  static sheet = makeSheet(styles);
  static observedAttributes = [
    "approval-id", "state", "actor", "verb", "tag-text", "tag-tone",
    "sentence", "target-line", "intent", "screenshot-src", "screenshot-alt",
    "no-picture", "options", "notice", "since", "expired-text", "class-name",
    "practice", "decision",
  ];

  connectedCallback() {
    super.connectedCallback();
    this.dataset.approvalCard = "true";
    this.addEventListener("click", (event) => {
      const action = event.composedPath().find((node) => node?.dataset?.decision);
      if (action) this.decide(action.dataset.decision);
    });
    this.addEventListener("keydown", (event) => {
      if (!this.pending()) return;
      const mod = event.metaKey || event.ctrlKey;
      if (mod && event.key === "Enter") {
        event.preventDefault();
        this.decide("approve_once");
      } else if (mod && event.key === "Backspace") {
        event.preventDefault();
        this.decide("deny");
      }
    });
  }

  pending() {
    const state = this.getAttribute("state");
    return !state || state === "pending";
  }

  options() {
    try {
      const parsed = JSON.parse(this.getAttribute("options") || "[]");
      return Array.isArray(parsed) ? parsed : [];
    } catch {
      return [];
    }
  }

  decide(decision) {
    if (!this.pending() || !decision) return;
    if (!this.options().some((option) => option.decision === decision)) return;
    const live = this.shadowRoot.querySelector('[role="status"]');
    if (live) live.textContent = "Decision sent.";
    this.dispatchEvent(new CustomEvent("hutch-approval", {
      bubbles: true,
      composed: true,
      detail: { decision, approvalId: this.getAttribute("approval-id") },
    }));
  }

  pictureHtml() {
    const src = this.getAttribute("screenshot-src") || "";
    const alt = this.getAttribute("screenshot-alt") || "";
    if (src) {
      return `<div class="picture"><img src="${escapeHtml(src)}" alt="${escapeHtml(alt)}"></div>`;
    }
    const none = this.getAttribute("no-picture") || "No picture was kept for this step.";
    return `<div class="picture"><span class="none">${escapeHtml(none)}</span></div>`;
  }

  actionsHtml() {
    if (!this.pending()) {
      const state = this.getAttribute("state") || "";
      const decision = this.getAttribute("decision") || "";
      const words = state === "expired"
        ? (this.getAttribute("expired-text") || "Expired · nothing was clicked")
        : decision === "allow_run" ? "Allowed on this site for this run"
          : decision === "approve_once" ? "Allowed once"
            : state === "denied" ? "Denied" : `Settled (${state})`;
      return `<div class="settled" data-settled>${escapeHtml(words)}</div>`;
    }
    const cls = this.getAttribute("class-name") || "";
    if (cls === "pay" || cls === "sign" || cls === "delete") {
      const actor = this.getAttribute("actor") || "the assistant";
      return `<p class="refuse" data-computer-refused>Paying is a step you finish yourself, even with a rule. Taking over ${escapeHtml(actor)}’s browser is not in this version; stop here instead.</p>
        <div class="decisions"><span class="decision"><hutch-button kind="secondary" size="sm" disabled>Take over</hutch-button></span>
        <span class="decision"><hutch-button kind="ghost" size="sm" data-decision="deny">Stop here</hutch-button></span></div>`;
    }
    const buttons = this.options().map((option) => {
      const primary = option.decision === "approve_once";
      const kind = primary ? "primary" : option.decision === "deny" ? "ghost" : "secondary";
      return `<span class="decision"><hutch-button kind="${kind}" size="sm" data-decision="${escapeHtml(option.decision)}">${escapeHtml(option.label)}</hutch-button></span>`;
    }).join("");
    return `<div class="decisions">${buttons}</div>`;
  }

  render() {
    const state = this.getAttribute("state") || "pending";
    const actor = this.getAttribute("actor") || "Hutch";
    const verb = this.getAttribute("verb") || "use the browser";
    const tag = this.getAttribute("tag-text") || "Changes something";
    const tone = this.getAttribute("tag-tone") || "warn";
    const sentence = this.getAttribute("sentence") || "A browser step is waiting";
    const target = this.getAttribute("target-line") || "";
    const intent = this.getAttribute("intent") || "";
    const since = this.getAttribute("since") || "";
    const notice = this.getAttribute("notice") || "";
    const cls = this.getAttribute("class-name") || "";
    this.shadowRoot.innerHTML = `
      <section class="card${cls === "pay" ? " pays" : ""}" role="region" aria-labelledby="computer-approval-title">
        <div class="head">
          <span class="dot" aria-hidden="true"></span>
          <h2 class="title" id="computer-approval-title">${escapeHtml(actor)} wants to ${escapeHtml(verb)}</h2>
          <span class="tag ${escapeHtml(tone)}">${escapeHtml(tag)}</span>
          <span class="spacer"></span>
          ${since ? `<span class="since">${escapeHtml(since)}</span>` : ""}
        </div>
        <div class="body">
          ${this.pictureHtml()}
          <div class="copy">
            <p class="sentence" data-computer-sentence>${escapeHtml(sentence)}</p>
            ${target ? `<p class="target" data-computer-target>${escapeHtml(target)}</p>` : ""}
            ${intent ? `<p class="intent" data-computer-intent>From your message: “${escapeHtml(intent)}”</p>` : ""}
            ${notice ? `<p class="notice" role="alert" data-notice>${escapeHtml(notice)}</p>` : ""}
            ${this.actionsHtml()}
          </div>
        </div>
        <p class="sr-only" role="status" aria-live="polite"></p>
      </section>`;
  }
}

define("hutch-computer-approval-card", HutchComputerApprovalCard);
