import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";

const styles = `
  :host { display: inline-flex; }
  .mode {
    display: inline-flex;
    align-items: center;
    gap: var(--space-6);
    min-height: var(--space-32);
    padding: var(--space-6) var(--space-10);
    border: var(--border-width) solid var(--color-line-strong);
    border-radius: var(--radius-8);
    background: var(--color-surface-raised);
    color: var(--color-text-secondary);
    font: var(--font-meta-strong);
    letter-spacing: var(--track-meta-strong);
  }
  .dot { width: var(--mode-dot-size); height: var(--mode-dot-size); border-radius: 50%; background: var(--color-success); flex: none; }
  :host([status="waiting"]) .dot { background: var(--color-warning); }
  :host([status="blocked"]) .dot { background: var(--color-error); }
  .route { color: var(--color-text-tertiary); }
`;

class HutchModeRoute extends HutchElement {
  static sheet = makeSheet(styles);
  static observedAttributes = ["mode", "route", "status"];

  render() {
    const mode = this.getAttribute("mode") || "Hybrid";
    const route = this.getAttribute("route") || "Auto";
    this.shadowRoot.innerHTML = `<span class="mode">
      <span class="dot" aria-hidden="true"></span>
      <span>${escapeHtml(mode)}</span>
      <span class="route">· ${escapeHtml(route)}</span>
    </span>`;
  }
}

define("hutch-mode-route", HutchModeRoute);
