import { HutchElement, define, makeSheet } from "./base.js";

const styles = `
  :host { display: inline-flex; }
  .key {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: var(--kbd-height);
    min-height: var(--kbd-height);
    padding: var(--space-2) var(--space-4);
    border: var(--border-width) solid var(--color-line-strong);
    border-radius: var(--kbd-radius);
    background: var(--color-surface-sunken);
    color: var(--color-text-tertiary);
    font: var(--font-mono-meta);
    letter-spacing: var(--track-mono-meta);
  }
`;

class HutchKbd extends HutchElement {
  static sheet = makeSheet(styles);

  render() {
    this.shadowRoot.innerHTML = '<kbd class="key"><slot></slot></kbd>';
  }
}

define("hutch-kbd", HutchKbd);
