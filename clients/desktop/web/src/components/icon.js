import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";
import { assetUrl, iconAssets } from "../tokens/assets.generated.js";

const styles = `
  :host { display: inline-flex; width: var(--icon-size); height: var(--icon-size); }
  .glyph {
    display: block;
    width: var(--icon-size);
    height: var(--icon-size);
    background: currentColor;
    -webkit-mask-image: var(--icon-mask);
    mask-image: var(--icon-mask);
    -webkit-mask-position: center;
    mask-position: center;
    -webkit-mask-size: contain;
    mask-size: contain;
    -webkit-mask-repeat: no-repeat;
    mask-repeat: no-repeat;
  }
  .size-xs { --icon-size: var(--icon-size-xs); }
  .size-sm { --icon-size: var(--icon-size-sm); }
  .size-md { --icon-size: var(--icon-size-md); }
  .size-lg { --icon-size: var(--icon-size-lg); }
  .size-xl { --icon-size: var(--icon-size-xl); }
  .missing {
    display: inline-grid;
    place-items: center;
    width: var(--icon-size);
    height: var(--icon-size);
    color: var(--color-error);
    font: var(--font-meta-strong);
  }
`;

class HutchIcon extends HutchElement {
  static sheet = makeSheet(styles);
  static observedAttributes = ["name", "size", "label"];

  render() {
    const name = this.getAttribute("name") || "info";
    const size = this.getAttribute("size") || "lg";
    const label = this.getAttribute("label");
    const asset = iconAssets[name];
    if (!asset) {
      this.shadowRoot.innerHTML = `<span class="missing" role="img" aria-label="${escapeHtml(
        `Missing icon ${name}`,
      )}">?</span>`;
      console.warn(`hutch-icon: no generated asset for "${name}"`);
      return;
    }
    const mask = assetUrl(asset);
    this.shadowRoot.innerHTML = `<span class="glyph size-${escapeHtml(size)}" style="--icon-mask:url('${mask}')" ${
      label ? `role="img" aria-label="${escapeHtml(label)}"` : 'aria-hidden="true"'
    }></span>`;
  }
}

define("hutch-icon", HutchIcon);
