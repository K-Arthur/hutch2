import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";
import { forwardFormAction } from "./button-submit.js";

const styles = `
  :host { display: inline-block; }
  :host([block]) { display: block; }
  :host([block]) .btn { width: 100%; }
  .btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--control-gap);
    height: var(--control-height-md);
    padding: 0 var(--control-padding-md);
    border: var(--border-width) solid transparent;
    border-radius: var(--control-radius);
    font: var(--font-label-small);
    letter-spacing: var(--track-label-small);
    cursor: pointer;
    text-decoration: none;
    white-space: nowrap;
  }
  .btn.sm {
    height: var(--control-height-sm);
    padding: 0 var(--control-padding-sm);
    font: var(--font-meta-strong);
    letter-spacing: var(--track-meta-strong);
  }
  .primary { background: var(--color-primary); color: var(--color-primary-ink); }
  .secondary {
    background: var(--color-surface-raised);
    border-color: var(--color-line-strong);
    color: var(--color-text-primary);
  }
  .ghost { background: transparent; color: var(--color-text-secondary); }
  .warn { background: var(--color-warning); color: var(--button-warn-ink); }
  .danger {
    background: transparent;
    border-color: var(--color-error);
    color: var(--color-error);
  }
  .btn:hover:not(:disabled) { filter: brightness(1.06); }
  .btn:disabled { opacity: 0.5; cursor: not-allowed; }
  :host([touch]) .btn {
    height: auto;
    min-height: var(--tap-target-phone);
    padding: var(--space-10) var(--space-16);
  }
  .spinner {
    width: var(--spinner-size);
    height: var(--spinner-size);
    border: var(--spinner-border) solid currentColor;
    border-right-color: transparent;
    border-radius: 50%;
    animation: spin var(--spinner-duration) linear infinite;
  }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spinner { animation: none; } }
  :host-context([data-reduce-motion="true"]) .spinner { animation: none; }
`;

class HutchButton extends HutchElement {
  static sheet = makeSheet(styles);
  static observedAttributes = [
    "kind", "size", "disabled", "loading", "type", "icon", "aria-label", "touch",
  ];

  constructor() {
    super();
    this.addEventListener("click", (event) => forwardFormAction(this, event));
  }

  render() {
    const kind = this.getAttribute("kind") || "primary";
    const size = this.getAttribute("size") || "md";
    const type = this.getAttribute("type") || "button";
    const icon = this.getAttribute("icon");
    const label = this.getAttribute("aria-label");
    const disabled = this.hasAttribute("disabled");
    const loading = this.hasAttribute("loading");
    const iconHtml = icon
      ? `<hutch-icon name="${escapeHtml(icon)}" size="sm"></hutch-icon>`
      : "";
    const spinner = loading
      ? '<span class="spinner" aria-hidden="true"></span>'
      : iconHtml;
    this.shadowRoot.innerHTML = `<button part="button" type="${escapeHtml(
      type,
    )}" class="btn ${escapeHtml(kind)} ${escapeHtml(size)}" ${
      disabled ? "disabled" : ""
    } ${loading ? 'aria-busy="true"' : ""} ${
      label ? `aria-label="${escapeHtml(label)}"` : ""
    }>${spinner}<span class="label"><slot></slot></span></button>`;
  }
}

define("hutch-button", HutchButton);
