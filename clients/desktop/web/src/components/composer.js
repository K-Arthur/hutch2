import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";
import { attachVoicePointer, detachVoicePointer, syncComposerVoiceButton } from "./composer-voice.js";

const styles = `
  :host { display: block; width: 100%; max-width: var(--chat-column); min-width: 0; }
  .composer {
    position: relative;
    display: grid;
    gap: var(--space-10);
    min-height: var(--composer-height);
    padding: var(--space-12) var(--space-14) var(--space-10);
    border: var(--border-width) solid var(--color-line-strong);
    border-radius: var(--surface-radius);
    background: var(--color-surface-panel);
    color: var(--color-text-primary);
  }
  .composer.is-private {
    border-style: dashed;
    border-color: var(--color-line-strong);
  }
  .composer:focus-within { border-color: var(--color-border-emphasis); }
  textarea {
    width: 100%;
    min-height: var(--space-24);
    max-height: min(var(--composer-max-height), 30vh);
    resize: none;
    overflow-y: hidden;
    border: 0;
    padding: 0;
    background: none;
    color: var(--color-text-primary);
    font: var(--font-body-reading);
    letter-spacing: var(--track-body-reading);
    outline: none;
  }
  textarea::placeholder { color: var(--color-text-tertiary); }
  .controls { display: flex; align-items: center; gap: var(--space-6); flex-wrap: wrap; }
  .sep { width: var(--border-width); height: var(--space-16); background: var(--color-line); margin: 0 var(--space-2); }
  .icon-btn, .menu-btn, .send, .cap-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-6);
    min-height: var(--control-height-sm);
    padding: 0 var(--space-8);
    border: 0;
    border-radius: var(--radius-6);
    background: none;
    color: var(--color-text-secondary);
    font: var(--font-meta);
    letter-spacing: var(--track-meta);
    cursor: pointer;
  }
  .icon-btn { width: var(--control-height-sm); padding: 0; justify-content: center; }
  .icon-btn:hover, .menu-btn:hover, .cap-btn:hover { background: var(--color-surface-raised); color: var(--color-text-primary); }
  .icon-btn.is-active { background: var(--color-primary); color: var(--color-primary-ink); }
  .icon-btn.is-active:hover { background: var(--color-primary-deep); color: var(--color-primary-ink); }
  .icon-btn.is-dictating { background: var(--color-surface-raised); color: var(--color-primary); box-shadow: inset 0 0 0 var(--border-width) var(--color-primary); }
  .icon-btn.is-muted { background: var(--color-warning-wash); color: var(--color-warning); box-shadow: inset 0 0 0 var(--border-width) var(--color-warning); }
  .icon-btn.is-holding { transform: scale(0.96); }
  .spacer { flex: 1 1 auto; }
  .cap-btn { font: var(--font-mono-meta); letter-spacing: var(--track-mono-meta); color: var(--color-text-tertiary); }
  .send {
    width: var(--space-32);
    height: var(--space-32);
    padding: 0;
    justify-content: center;
    border-radius: var(--radius-8);
    background: var(--color-primary);
    color: var(--color-primary-ink);
  }
  .send.is-stop {
    background: var(--color-surface-raised);
    color: var(--color-text-primary);
    border: var(--border-width) solid var(--color-line-strong);
  }
  .send:hover { filter: brightness(1.08); }
  .send-tip {
    position: absolute;
    right: var(--space-14);
    bottom: calc(100% + var(--space-8));
    z-index: 6;
    display: inline-flex;
    align-items: center;
    gap: var(--space-10);
    padding: var(--space-6) var(--space-10);
    border-radius: var(--radius-8);
    background: var(--color-text-primary);
    color: var(--color-surface-ground);
    font: var(--font-meta-strong);
    white-space: nowrap;
    pointer-events: none;
    opacity: 0;
  }
  .send-tip-key { font: var(--font-mono-meta); }
  .composer[data-stop="true"] .send-tip,
  .send:hover + .send-tip,
  .send:focus-visible + .send-tip { opacity: 1; }
  .send:disabled, .menu-btn:disabled, .icon-btn:disabled, .cap-btn:disabled { opacity: 0.45; cursor: default; }
  .send:disabled:hover { filter: none; }
  textarea:disabled { color: var(--color-text-tertiary); cursor: default; }
  .dot { width: var(--mode-dot-size); height: var(--mode-dot-size); border-radius: 50%; background: var(--color-success); flex: none; }
  .dot.is-local { background: var(--color-focus); }
  :host([private]) .private-hide { display: none; }
`;

class HutchComposer extends HutchElement {
  static sheet = makeSheet(styles);
  static observedAttributes = [
    "assistant", "model", "mode", "cap", "resident", "state", "state-label",
    "placeholder", "disabled", "running", "private",
  ];

  connectedCallback() {
    super.connectedCallback();
    this.draftValue ??= "";
    this.onWindowResize = () => this.syncInputHeight();
    window.addEventListener("resize", this.onWindowResize);
    this.addEventListener("click", (event) => this.handleClick(event));
    this.addEventListener("keydown", (event) => this.handleKeydown(event));
    this.addEventListener("input", (event) => {
      const area = event.composedPath().find((node) => node?.tagName === "TEXTAREA");
      if (!area) return;
      this.draftValue = area.value;
      this.syncInputHeight();
      this.syncSendButton();
      this.emit("hutch-composer-input", {
        value: area.value,
        cursor: area.selectionStart || 0,
      });
    });
    this.addEventListener("paste", (event) => {
      const area = event.composedPath().find((node) => node?.tagName === "TEXTAREA");
      if (!area || this.hasAttribute("disabled")) return;
      const text = event.clipboardData?.getData("text/plain") || "";
      const lines = text.split("\n").length;
      if (lines > 15 || text.length > 1500) {
        event.preventDefault();
        this.emit("hutch-composer-long-paste", {
          text,
          lines,
          bytes: new Blob([text]).size,
        });
      }
    });
    attachVoicePointer(this);
    syncComposerVoiceButton(this);
  }

  disconnectedCallback() {
    if (this.onWindowResize) {
      window.removeEventListener("resize", this.onWindowResize);
      this.onWindowResize = null;
    }
    detachVoicePointer(this);
  }

  setVoiceState(display, active, kind = "hands_free") {
    this.voiceDisplay = display;
    this.voiceActive = Boolean(active);
    this.voiceKind = kind;
    syncComposerVoiceButton(this);
  }

  syncVoiceButton() {
    syncComposerVoiceButton(this);
  }

  handleClick(event) {
    const path = event.composedPath();
    const control = path.find((node) => node?.dataset?.composerAction);
    if (control) {
      const action = control.dataset.composerAction;
      if (action === "attach") this.emit("hutch-composer-attach");
      else if (action === "assistant") this.emit("hutch-composer-open-assistant");
      else if (action === "model") this.emit("hutch-composer-open-model");
      else if (action === "mode") this.emit("hutch-composer-open-mode");
      else if (action === "cap") this.emit("hutch-composer-open-cap");
      else if (action === "talk") {
        if (this.talkLongPress) {
          this.talkLongPress = false;
          return;
        }
        this.emit("hutch-composer-talk", {
          mode: event.shiftKey ? "hands_free" : "dictation",
        });
      }
      return;
    }
    const attach = path.find((node) => node?.dataset?.attach !== undefined);
    if (attach) {
      this.emit("hutch-composer-attach");
      return;
    }
    const sendBtn = path.find((node) => node?.classList?.contains("send"));
    if (sendBtn) this.submitOrStop(false);
  }

  handleKeydown(event) {
    if (this.hasAttribute("popover-open")) return;
    const area = event.composedPath().find((node) => node?.tagName === "TEXTAREA");
    if (!area) return;
    if (event.key === "ArrowUp" && !area.value.trim() && !event.metaKey && !event.ctrlKey && !event.altKey) {
      event.preventDefault();
      this.emit("hutch-composer-edit-last");
      return;
    }
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      this.submitOrStop(Boolean(event.altKey));
    }
  }

  emit(name, detail = {}) {
    this.dispatchEvent(new CustomEvent(name, { bubbles: true, composed: true, detail }));
  }

  getValue() {
    return this.shadowRoot?.querySelector("textarea")?.value ?? this.draftValue ?? "";
  }

  setValue(text) {
    this.setText(text);
  }

  setText(text) {
    this.draftValue = String(text ?? "");
    const area = this.shadowRoot?.querySelector("textarea");
    if (area) {
      area.value = this.draftValue;
      this.syncInputHeight();
      this.syncSendButton();
    }
  }

  syncInputHeight() {
    const area = this.shadowRoot?.querySelector("textarea");
    if (!area) return;
    const styles = getComputedStyle(area);
    const min = Number.parseFloat(styles.minHeight) || 0;
    const max = Number.parseFloat(styles.maxHeight);
    area.style.height = "auto";
    const natural = area.scrollHeight;
    const height = Number.isFinite(max)
      ? Math.min(Math.max(natural, min), max)
      : Math.max(natural, min);
    area.style.height = `${height}px`;
    area.style.overflowY = natural > height + 1 ? "auto" : "hidden";
  }

  focusInput() {
    this.shadowRoot?.querySelector("textarea")?.focus();
  }

  syncSendButton() {
    const sendBtn = this.shadowRoot?.querySelector(".send");
    const area = this.shadowRoot?.querySelector("textarea");
    if (!sendBtn || !area) return;
    const stopMode = this.hasAttribute("running") && !area.value.trim();
    sendBtn.classList.toggle("is-stop", stopMode);
    sendBtn.setAttribute("aria-label", stopMode ? "Stop writing" : "Send message");
    const icon = sendBtn.querySelector("hutch-icon");
    if (icon) icon.setAttribute("name", stopMode ? "pause" : "arrowUp");
  }

  send() {
    this.submitOrStop(false);
  }

  submitOrStop(steer) {
    if (this.hasAttribute("disabled")) return;
    const area = this.shadowRoot.querySelector("textarea");
    const text = area.value.trim();
    if (this.hasAttribute("running")) {
      if (!text) {
        this.emit("hutch-composer-stop");
        return;
      }
      this.emit(steer ? "hutch-composer-steer" : "hutch-composer-queue", { text });
      area.value = "";
      this.draftValue = "";
      this.syncSendButton();
      return;
    }
    if (!text) return;
    this.emit("hutch-composer-send", { text });
    const live = this.shadowRoot.querySelector('[role="status"]');
    if (live) live.textContent = "Message sent.";
    area.value = "";
    this.draftValue = "";
    this.syncSendButton();
  }

  render() {
    const assistant = this.getAttribute("assistant") || "Hutch";
    const model = this.getAttribute("model") || "Default model";
    const mode = this.getAttribute("mode") || "Hybrid";
    const cap = this.getAttribute("cap") || "No cap set";
    const resident = this.getAttribute("resident") || "capsule";
    const state = this.getAttribute("state") || "idle";
    const stateLabel = this.getAttribute("state-label") || "";
    const isPrivate = this.hasAttribute("private");
    const isRunning = this.hasAttribute("running");
    const stopMode = isRunning && !(this.shadowRoot.querySelector("textarea")?.value || this.draftValue || "").trim();
    const stopKey = /Mac|iPhone|iPad/.test(navigator.platform || "") ? "⌘." : "Ctrl+.";
    const placeholder =
      this.getAttribute("placeholder") ||
      (isPrivate
        ? "Message privately. Nothing here is kept."
        : `Ask ${assistant} for something, or reply…`);
    const disabled = this.hasAttribute("disabled");
    const off = disabled ? "disabled" : "";
    const label = escapeHtml(`Message ${assistant}`);
    const popoverKind = this.getAttribute("data-popover-kind") || "";
    const draft = this.shadowRoot.querySelector("textarea")?.value ?? this.draftValue ?? "";
    const hide = isPrivate ? " private-hide" : "";
    const localMode = mode.toLowerCase().includes("local") || mode.toLowerCase().includes("offline");
    this.shadowRoot.innerHTML = `
      <form class="composer${isPrivate ? " is-private" : ""}" aria-label="Composer"${stopMode ? ' data-stop="true"' : ""}>
        <slot></slot>
        <label class="sr-only" for="composer-input">${label}</label>
        <textarea id="composer-input" rows="1" placeholder="${escapeHtml(placeholder)}"
          aria-label="${label}" ${off}></textarea>
        <div class="controls">
          <button class="icon-btn${hide}" type="button" data-composer-action="attach" data-attach aria-label="Attach a file" ${off}><hutch-icon name="paperclip" size="sm"></hutch-icon></button>
          <span class="sep${hide}" aria-hidden="true"></span>
          <button class="menu-btn${hide}" type="button" data-composer-action="assistant" aria-haspopup="menu" aria-expanded="${popoverKind === "assistant"}" aria-label="Assistant: ${escapeHtml(assistant)}" ${off}>
            <hutch-avatar resident="${escapeHtml(resident)}" state="${escapeHtml(state)}"${
              stateLabel ? ` state-label="${escapeHtml(stateLabel)}"` : ""
            } size="xs" compact label="${escapeHtml(assistant)}"></hutch-avatar>
            ${escapeHtml(assistant)}<hutch-icon name="chev" size="xs"></hutch-icon>
          </button>
          <button class="menu-btn" type="button" data-composer-action="model" aria-haspopup="menu" aria-expanded="${popoverKind === "model"}" aria-label="${isPrivate ? "Private model" : "Model"}: ${escapeHtml(model)}" ${off}>
            <hutch-icon name="${isPrivate ? "lock" : "cloud"}" size="xs"></hutch-icon>${escapeHtml(model)}${isPrivate ? "" : `<hutch-icon name="chev" size="xs"></hutch-icon>`}
          </button>
          <button class="menu-btn${hide}" type="button" data-composer-action="mode" aria-haspopup="menu" aria-expanded="${popoverKind === "mode"}" aria-label="Mode: ${escapeHtml(mode)}" ${off}>
            <span class="dot${localMode ? " is-local" : ""}" aria-hidden="true"></span>${escapeHtml(mode)}<hutch-icon name="chev" size="xs"></hutch-icon>
          </button>
          <span class="spacer"></span>
          <button class="cap-btn" type="button" data-composer-action="cap" id="composer-cap" aria-haspopup="menu" aria-expanded="${popoverKind === "cap"}" ${off}>${escapeHtml(cap)}</button>
          <button class="icon-btn${hide}" type="button" data-composer-action="talk" aria-label="Talk with Hutch" ${off}><hutch-icon name="mic" size="sm"></hutch-icon></button>
          <button class="send${isRunning ? " is-stop" : ""}" type="button" aria-label="${isRunning ? "Stop writing" : isPrivate ? "Send private message" : "Send message"}" aria-describedby="composer-cap composer-send-tip" ${off}>
            <hutch-icon name="${isRunning ? "pause" : "arrowUp"}" size="sm"></hutch-icon>
          </button>
          <span class="send-tip" id="composer-send-tip" role="tooltip">Stop writing <span class="send-tip-key">${escapeHtml(stopKey)}</span></span>
        </div>
        <p role="status" aria-live="polite" class="sr-only"></p>
      </form>`;
    const area = this.shadowRoot.querySelector("textarea");
    if (area) area.value = draft;
    this.draftValue = draft;
    this.syncInputHeight();
    this.syncVoiceButton();
  }
}

define("hutch-composer", HutchComposer);
