import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";

const styles = `
  :host { display: block; }
  .panel {
    display: grid;
    gap: var(--space-12);
    padding: var(--panel-padding);
    border: var(--border-width) solid var(--color-line);
    border-radius: var(--radius-panel);
    background: var(--color-surface-panel);
    color: var(--color-text-primary);
  }
  .panel.raised { background: var(--color-surface-raised); }
  .panel.sunken { background: var(--color-surface-sunken); }
  .panel.sidebar { background: var(--color-surface-sidebar); }
  .panel.ground { background: var(--color-surface-ground); }
  .panel.strong { border-color: var(--color-line-strong); }
  .panel.large { border-radius: var(--surface-radius); }
  .panel.flush { padding: 0; }
  .panel-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-8);
    font: var(--font-label-strong);
    letter-spacing: var(--track-label-strong);
  }
  .panel-foot { display: flex; gap: var(--space-8); justify-content: flex-end; flex-wrap: wrap; }
`;

class HutchPanel extends HutchElement {
  static sheet = makeSheet(styles);
  static observedAttributes = ["tone", "strong", "large", "flush"];

  render() {
    const tone = this.getAttribute("tone") || "panel";
    const classes = ["panel", tone];
    if (this.hasAttribute("strong")) classes.push("strong");
    if (this.hasAttribute("large")) classes.push("large");
    if (this.hasAttribute("flush")) classes.push("flush");
    const hasHeader = Boolean(this.querySelector('[slot="header"]'));
    const hasFooter = Boolean(this.querySelector('[slot="footer"]'));
    this.shadowRoot.innerHTML = `<div class="${classes.join(" ")}">
      <div class="panel-head" ${hasHeader ? "" : "hidden"}><slot name="header"></slot></div>
      <div class="panel-body"><slot></slot></div>
      <div class="panel-foot" ${hasFooter ? "" : "hidden"}><slot name="footer"></slot></div>
    </div>`;
  }
}

define("hutch-panel", HutchPanel);
