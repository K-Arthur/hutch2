import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";

const styles = `
  :host { display: block; width: var(--chat-column); max-width: 100%; }
  .composer {
    display: grid;
    gap: var(--space-6);
    padding: var(--space-14) var(--space-10) var(--space-10) var(--space-16);
    border: var(--border-width) solid var(--color-line-strong);
    border-radius: var(--surface-radius);
    background: var(--color-surface-panel);
  }
  textarea {
    width: 100%;
    min-height: var(--space-24);
    max-height: var(--composer-max-height);
    padding: 0;
    border: 0;
    background: none;
    color: var(--color-text-primary);
    font: var(--font-body-large);
    letter-spacing: var(--track-body-large);
    resize: none;
  }
  textarea::placeholder { color: var(--color-text-tertiary); }
  textarea:focus { outline: none; }
  textarea:focus-visible {
    outline: var(--focus-ring-width) solid var(--color-focus);
    outline-offset: var(--focus-ring-offset);
    border-radius: var(--radius-4);
  }
  .controls { display: flex; align-items: center; gap: var(--space-4); flex-wrap: wrap; padding-top: var(--space-8); }
  .icon-btn, .menu-btn, .send {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: 0;
    background: none;
    color: var(--color-text-secondary);
    border-radius: var(--radius-8);
    cursor: pointer;
  }
  .icon-btn { width: var(--control-height-sm); height: var(--control-height-sm); }
  .menu-btn {
    height: var(--control-height-sm);
    gap: var(--space-6);
    padding: 0 var(--space-8) 0 var(--space-6);
    font: var(--font-meta-strong);
    letter-spacing: var(--track-meta-strong);
  }
  .icon-btn:hover, .menu-btn:hover { background: var(--color-surface-raised); }
  .sep { width: var(--border-width); height: var(--space-16); background: var(--color-line-strong); }
  .spacer { flex: 1 1 auto; }
  .cap { font: var(--font-mono-meta); letter-spacing: var(--track-mono-meta); color: var(--color-text-tertiary); }
  .send {
    width: var(--space-32);
    height: var(--space-32);
    background: var(--color-surface-raised);
    color: var(--color-text-primary);
  }
  .send:hover { filter: brightness(1.08); }
  .send:disabled, .menu-btn:disabled, .icon-btn:disabled { opacity: 0.45; cursor: default; }
  .send:disabled:hover { filter: none; }
  textarea:disabled { color: var(--color-text-tertiary); cursor: default; }
  .dot { width: var(--mode-dot-size); height: var(--mode-dot-size); border-radius: 50%; background: var(--color-success); flex: none; }
  :host([private]) .private-hide { display: none; }
  :host([private]) .sep.private-hide { display: none; }
`;

class HutchComposer extends HutchElement {
  static sheet = makeSheet(styles);
  static observedAttributes = ["assistant", "model", "mode", "cap", "resident", "state", "state-label", "placeholder", "disabled", "private"];

  connectedCallback() {
    super.connectedCallback();
    this.draftValue ??= "";
    this.addEventListener("input", (event) => {
      const area = event.composedPath().find((node) => node?.tagName === "TEXTAREA");
      if (area) this.draftValue = area.value;
    });
    this.addEventListener("click", (event) => {
      const path = event.composedPath();
      const attach = path.find((node) => node?.dataset?.attach !== undefined);
      if (attach) {
        this.dispatchEvent(new CustomEvent("hutch-composer-attach", {
          bubbles: true, composed: true,
        }));
        return;
      }
      const send = path.find((node) => node?.classList?.contains("send"));
      if (send) this.send();
    });
    this.addEventListener("keydown", (event) => {
      const area = event.composedPath().find((node) => node?.tagName === "TEXTAREA");
      if (!area || event.key !== "Enter" || event.shiftKey) return;
      event.preventDefault();
      this.send();
    });
  }

  send() {
    if (this.hasAttribute("disabled")) return;
    const area = this.shadowRoot.querySelector("textarea");
    const text = area.value.trim();
    if (!text) return;
    this.dispatchEvent(new CustomEvent("hutch-composer-send", {
      bubbles: true, composed: true, detail: { text },
    }));
    const live = this.shadowRoot.querySelector('[role="status"]');
    if (live) live.textContent = "Message sent.";
    area.value = "";
    this.draftValue = "";
  }

  setText(text) {
    this.draftValue = String(text ?? "");
    const area = this.shadowRoot.querySelector("textarea");
    if (area) area.value = this.draftValue;
  }

  render() {
    const assistant = this.getAttribute("assistant") || "Mail";
    const model = this.getAttribute("model") || "GPT-5";
    const mode = this.getAttribute("mode") || "Hybrid";
    const cap = this.getAttribute("cap") || "$0.50 cap";
    const resident = this.getAttribute("resident") || "capsule";
    const state = this.getAttribute("state") || "idle";
    const stateLabel = this.getAttribute("state-label") || "";
    const privateMode = this.hasAttribute("private");
    const placeholder =
      this.getAttribute("placeholder") ||
      (privateMode ? "Private message (not saved)" : `Ask ${assistant} for something, or reply…`);
    const disabled = this.hasAttribute("disabled");
    const off = disabled ? "disabled" : "";
    const label = escapeHtml(`Message ${assistant}`);
    const draft = this.shadowRoot.querySelector("textarea")?.value ?? this.draftValue ?? "";
    const hide = privateMode ? " private-hide" : "";
    this.shadowRoot.innerHTML = `
      <form class="composer" aria-label="Composer">
        <slot></slot>
        <label class="sr-only" for="composer-input">${label}</label>
        <textarea id="composer-input" rows="1" placeholder="${escapeHtml(placeholder)}"
          aria-label="${label}" ${off}></textarea>
        <div class="controls">
          <button class="icon-btn${hide}" type="button" data-attach aria-label="Attach a file" ${off}><hutch-icon name="paperclip" size="sm"></hutch-icon></button>
          <span class="sep${hide}" aria-hidden="true"></span>
          <button class="menu-btn${hide}" type="button" aria-haspopup="menu" aria-expanded="false" aria-label="Assistant: ${escapeHtml(assistant)}" ${off}>
            <hutch-avatar resident="${escapeHtml(resident)}" state="${escapeHtml(state)}"${
              stateLabel ? ` state-label="${escapeHtml(stateLabel)}"` : ""
            } size="xs" compact label="${escapeHtml(assistant)}"></hutch-avatar>
            ${escapeHtml(assistant)}<hutch-icon name="chev" size="xs"></hutch-icon>
          </button>
          <button class="menu-btn" type="button" aria-haspopup="menu" aria-expanded="false" aria-label="${privateMode ? "Private model" : "Model"}: ${escapeHtml(model)}" ${off}>
            <hutch-icon name="${privateMode ? "lock" : "cloud"}" size="xs"></hutch-icon>${escapeHtml(model)}${privateMode ? "" : `<hutch-icon name="chev" size="xs"></hutch-icon>`}
          </button>
          <button class="menu-btn${hide}" type="button" aria-haspopup="menu" aria-expanded="false" aria-label="Mode: ${escapeHtml(mode)}" ${off}>
            <span class="dot" aria-hidden="true"></span>${escapeHtml(mode)}<hutch-icon name="chev" size="xs"></hutch-icon>
          </button>
          <span class="spacer"></span>
          <span class="cap" id="composer-cap">${escapeHtml(cap)}</span>
          <button class="icon-btn${hide}" type="button" aria-label="Voice input" ${off}><hutch-icon name="mic" size="sm"></hutch-icon></button>
          <button class="send" type="button" aria-label="${privateMode ? "Send private message" : "Send message"}" aria-describedby="composer-cap" ${off}>
            <hutch-icon name="arrowUp" size="sm"></hutch-icon>
          </button>
        </div>
        <p role="status" aria-live="polite" class="sr-only"></p>
      </form>`;
    const area = this.shadowRoot.querySelector("textarea");
    if (area) area.value = draft;
    this.draftValue = draft;
  }
}

define("hutch-composer", HutchComposer);
