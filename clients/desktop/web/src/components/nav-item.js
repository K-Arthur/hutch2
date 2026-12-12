import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";

const styles = `
  :host { display: block; }
  .nav {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    width: 100%;
    min-height: var(--nav-row-height);
    padding: 0 var(--space-8);
    border: 0;
    border-radius: var(--radius-8);
    background: none;
    color: var(--color-text-secondary);
    font: var(--font-label);
    letter-spacing: var(--track-label);
    text-align: left;
    text-decoration: none;
    cursor: pointer;
  }
  .nav:hover { background: var(--color-surface-raised); }
  .nav[aria-current="page"] { background: var(--color-primary-wash); color: var(--color-primary); }
  .label { flex: 1 1 auto; }
  .count {
    padding: var(--space-2) var(--space-4);
    border-radius: var(--radius-full);
    background: var(--color-surface-raised);
    color: var(--color-text-tertiary);
    font: var(--font-mono-meta);
    letter-spacing: var(--track-mono-meta);
  }
  :host([compact]) .nav { justify-content: center; padding: 0; width: var(--nav-row-height); }
  :host([compact]) .label, :host([compact]) .count { display: none; }
`;

class HutchNavItem extends HutchElement {
  static sheet = makeSheet(styles);
  static observedAttributes = ["icon", "href", "current", "count", "compact", "label"];

  render() {
    const icon = this.getAttribute("icon") || "message";
    const href = this.getAttribute("href");
    const current = this.hasAttribute("current");
    const count = this.getAttribute("count");
    const compact = this.hasAttribute("compact");
    const label = this.getAttribute("label");
    const tag = href ? "a" : "button";
    const hrefAttr = href ? ` href="${escapeHtml(href)}"` : ' type="button"';
    const currentAttr = current ? ' aria-current="page"' : "";
    const labelAttr = compact && label ? ` aria-label="${escapeHtml(label)}"` : "";
    const countHtml = count ? `<span class="count" aria-label="${escapeHtml(count)} items">${escapeHtml(count)}</span>` : "";
    this.shadowRoot.innerHTML = `<${tag} class="nav"${hrefAttr}${currentAttr}${labelAttr}>
      <hutch-icon name="${escapeHtml(icon)}" size="sm"></hutch-icon>
      <span class="label"><slot></slot></span>${countHtml}
    </${tag}>`;
  }
}

define("hutch-nav-item", HutchNavItem);
