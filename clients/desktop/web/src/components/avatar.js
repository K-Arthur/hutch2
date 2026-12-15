import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";
import {
  assetUrl,
  avatarAssets,
  residentNames,
  stateLabels,
} from "../tokens/assets.generated.js";

const styles = `
  :host { display: inline-flex; }
  .wrap {
    display: inline-flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-6);
    padding: var(--space-2);
  }
  .avatar {
    width: var(--avatar-size);
    height: var(--avatar-size);
    background-position: center;
    background-repeat: no-repeat;
    background-size: contain;
    border-radius: 50%;
    box-shadow:
      0 0 0 var(--avatar-ring-offset) transparent,
      0 0 0 calc(var(--avatar-ring-offset) + var(--avatar-ring-width)) var(--avatar-ring);
  }
  .avatar[data-state="idle"] { --avatar-ring: transparent; }
  .avatar[data-state="working"] { --avatar-ring: var(--color-success); }
  .avatar[data-state="waiting"] { --avatar-ring: var(--color-warning); }
  .avatar[data-state="blocked"] { --avatar-ring: var(--color-error); }
  .avatar[data-state="asleep"] { --avatar-ring: var(--color-text-tertiary); }
  .size-xs { --avatar-size: var(--avatar-xs); }
  .size-sm { --avatar-size: var(--avatar-sm); }
  .size-md { --avatar-size: var(--avatar-md); }
  .size-lg { --avatar-size: var(--avatar-lg); }
  .size-xl { --avatar-size: var(--avatar-xl); }
  .size-hero { --avatar-size: var(--avatar-hero); }
  .label {
    font: var(--font-meta);
    letter-spacing: var(--track-meta);
    color: var(--color-text-secondary);
    text-align: center;
    max-width: 9em;
  }
  .state { display: block; color: var(--color-text-tertiary); }
  :host([compact]) .label { display: none; }
  .missing {
    display: grid;
    place-items: center;
    width: var(--avatar-size);
    height: var(--avatar-size);
    border: var(--border-width) solid var(--color-error);
    border-radius: 50%;
    color: var(--color-error);
    font: var(--font-meta-strong);
  }
`;

class HutchAvatar extends HutchElement {
  static sheet = makeSheet(styles);
  static observedAttributes = ["resident", "state", "size", "label", "compact", "state-label"];

  render() {
    const resident = this.getAttribute("resident") || "orb";
    const state = this.getAttribute("state") || "idle";
    const size = this.getAttribute("size") || "md";
    const displayName = this.getAttribute("label") || residentNames[resident];
    const stateLabel = this.getAttribute("state-label") || stateLabels[state];
    const asset = avatarAssets[`${resident}-${state}`];
    if (!asset || !displayName || !stateLabel) {
      this.shadowRoot.innerHTML = `<span class="missing" role="img" aria-label="${escapeHtml(
        `Missing avatar ${resident} ${state}`,
      )}">?</span>`;
      console.warn(`hutch-avatar: no generated asset for ${resident}/${state}`);
      return;
    }
    const accessibleName = `${displayName}, ${stateLabel}`;
    this.shadowRoot.innerHTML = `
      <span class="wrap size-${escapeHtml(size)}">
        <span class="avatar" data-state="${escapeHtml(state)}" role="img"
          aria-label="${escapeHtml(accessibleName)}"
          style="background-image:url('${assetUrl(asset)}')"></span>
        <span class="label" aria-hidden="true">${escapeHtml(displayName)}
          <span class="state">${escapeHtml(stateLabel)}</span>
        </span>
      </span>`;
  }
}

define("hutch-avatar", HutchAvatar);
