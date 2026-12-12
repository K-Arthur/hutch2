import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";

const STATES = {
  "needs-you": { tone: "warning", shape: "dot" },
  running: { tone: "success", shape: "ring" },
  failed: { tone: "error", shape: "diamond" },
  ready: { tone: "success", shape: "dot" },
  finished: { tone: "neutral", shape: "dot" },
  idle: { tone: "neutral", shape: "dot" },
  working: { tone: "success", shape: "ring" },
  waiting: { tone: "warning", shape: "dot" },
  blocked: { tone: "error", shape: "diamond" },
  asleep: { tone: "neutral", shape: "dot" },
};

const styles = `
  :host { display: inline-flex; }
  .badge {
    display: inline-flex;
    align-items: center;
    gap: var(--space-4);
    min-height: var(--tag-height);
    padding: var(--tag-padding-y) var(--tag-padding-x);
    border: var(--border-width) solid var(--color-line-strong);
    border-radius: var(--tag-radius);
    background: var(--color-surface-raised);
    color: var(--color-text-secondary);
    font: var(--font-meta-strong);
    letter-spacing: var(--track-meta-strong);
    white-space: nowrap;
  }
  :host([pill]) .badge { border-radius: var(--radius-full); }
  .primary { background: var(--color-primary-wash); border-color: var(--color-primary-wash); color: var(--color-primary); }
  .success { background: var(--color-primary-wash); border-color: var(--color-primary-wash); color: var(--color-success); }
  .warning { background: var(--color-warning-wash); border-color: var(--color-warning-line); color: var(--color-warning); }
  .error { background: var(--color-error-wash); border-color: var(--color-error-wash); color: var(--color-error); }
  .focus { background: var(--color-focus-wash); border-color: var(--color-focus-wash); color: var(--color-focus); }
  .signal {
    width: var(--status-dot);
    height: var(--status-dot);
    flex: none;
    color: currentColor;
  }
  .signal.dot { border-radius: 50%; background: currentColor; }
  .signal.ring {
    border: var(--signal-ring-border) solid currentColor;
    border-right-color: transparent;
    border-radius: 50%;
    animation: turn var(--duration-wait) linear infinite;
  }
  .signal.diamond {
    width: var(--signal-diamond-size);
    height: var(--signal-diamond-size);
    background: currentColor;
    border-radius: var(--signal-diamond-radius);
    transform: rotate(45deg);
  }
  @keyframes turn { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .signal.ring { animation: none; } }
  :host-context([data-reduce-motion="true"]) .signal.ring { animation: none; }
`;

class HutchBadge extends HutchElement {
  static sheet = makeSheet(styles);
  static observedAttributes = ["tone", "state", "pill", "label"];

  render() {
    const state = this.getAttribute("state");
    const config = state ? STATES[state] : null;
    const tone = this.getAttribute("tone") || config?.tone || "neutral";
    const label = this.getAttribute("label");
    const signal = config
      ? `<span class="signal ${config.shape}" aria-hidden="true"></span>`
      : "";
    this.shadowRoot.innerHTML = `<span class="badge ${escapeHtml(tone)}">${signal}<span class="text">${
      label ? escapeHtml(label) : "<slot></slot>"
    }</span></span>`;
  }
}

define("hutch-badge", HutchBadge);
