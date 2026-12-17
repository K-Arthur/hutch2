import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";

const styles = `
  :host { display: block; max-width: var(--chat-column); }
  .user { display: flex; justify-content: flex-end; }
  .user .bubble {
    max-width: var(--bubble-measure);
    padding: var(--space-12) var(--space-16);
    border-radius: var(--surface-radius);
    background: var(--color-bubble-user);
    color: var(--color-text-primary);
    font: var(--font-body-reading);
    letter-spacing: var(--track-body-reading);
  }
  .assistant { display: grid; gap: var(--space-8); }
  .who { display: flex; align-items: center; gap: var(--space-8); }
  .who .name { font: var(--font-label); letter-spacing: var(--track-label); }
  .who .time { font: var(--font-meta); letter-spacing: var(--track-meta); color: var(--color-text-tertiary); }
  .body { font: var(--font-body-reading); letter-spacing: var(--track-body-reading); }
  .extras { display: grid; gap: var(--space-6); }
  .card {
    display: grid;
    gap: var(--space-10);
    padding: var(--space-16);
    border: var(--border-width) solid var(--color-line-strong);
    border-radius: var(--radius-panel);
    background: var(--color-surface-panel);
  }
  .card-head { display: flex; align-items: center; gap: var(--space-8); }
  .time { margin-left: auto; font: var(--font-meta); letter-spacing: var(--track-meta); color: var(--color-text-tertiary); }
  .paper {
    padding: var(--space-12) var(--space-14);
    border: var(--border-width) solid var(--color-line);
    border-radius: var(--radius-10);
    background: var(--color-surface-sunken);
    color: var(--color-text-primary);
    font: var(--font-body-small);
    letter-spacing: var(--track-body-small);
  }
  .code pre { margin: 0; font: var(--font-mono-data); letter-spacing: var(--track-mono-data); color: var(--color-text-primary); white-space: pre-wrap; }
  ::slotted(.add) { background: var(--color-primary-wash); display: block; }
  ::slotted(.del) { background: var(--color-error-wash); display: block; }
  .suggestion { border-style: dashed; }
  .failed { border-color: var(--color-error); background: var(--color-error-wash); }
  .failed .title { display: flex; align-items: center; gap: var(--space-6); color: var(--color-error); font: var(--font-label-strong); letter-spacing: var(--track-label-strong); }
  .actions { display: flex; gap: var(--space-8); flex-wrap: wrap; }
  .disclosure {
    display: inline-flex;
    align-items: center;
    gap: var(--space-6);
    min-height: var(--space-24);
    padding: var(--space-2) 0;
    border: 0;
    background: none;
    color: var(--color-text-secondary);
    font: var(--font-meta);
    letter-spacing: var(--track-meta);
    cursor: pointer;
    text-align: left;
  }
  .disclosure[aria-expanded="true"] hutch-icon { transform: rotate(90deg); }
  .record { display: flex; align-items: center; gap: var(--space-6); color: var(--color-text-tertiary); font: var(--font-meta); }
  .record .time { margin-left: 0; }
  .between {
    display: flex;
    align-items: center;
    gap: var(--space-6);
    padding: var(--space-4) var(--space-8);
    border: var(--border-width) solid var(--color-line);
    border-radius: var(--radius-full);
    color: var(--color-text-tertiary);
    font: var(--font-meta);
  }
  .between .label { color: var(--color-text-secondary); }
`;

class HutchBubble extends HutchElement {
  static sheet = makeSheet(styles);
  static observedAttributes = ["kind", "author", "time", "resident", "state", "state-label", "label", "open"];

  connectedCallback() {
    super.connectedCallback();
    this.addEventListener("click", (event) => {
      const toggle = event.composedPath().find((node) => node?.classList?.contains("disclosure"));
      if (!toggle) return;
      this.toggleAttribute("open");
      this.dispatchEvent(new CustomEvent("hutch-steps-toggle", {
        bubbles: true, composed: true, detail: { open: this.hasAttribute("open") },
      }));
    });
  }

  render() {
    const kind = this.getAttribute("kind") || "assistant";
    const author = this.getAttribute("author") || "Hutch";
    const time = this.getAttribute("time") || "";
    const resident = this.getAttribute("resident") || "capsule";
    const state = this.getAttribute("state") || "idle";
    const stateLabel = this.getAttribute("state-label") || "";
    const label = this.getAttribute("label") || "";
    const open = this.hasAttribute("open");
    const avatar = `<hutch-avatar resident="${escapeHtml(resident)}" state="${escapeHtml(state)}"${
      stateLabel ? ` state-label="${escapeHtml(stateLabel)}"` : ""
    } size="sm" compact label="${escapeHtml(author)}"></hutch-avatar>`;
    const who = `<div class="who">${avatar}<span class="name">${escapeHtml(author)}</span>${
      time ? `<span class="time">${escapeHtml(time)}</span>` : ""
    }</div>`;
    let html = "";
    if (kind === "user") {
      html = `<div class="user"><div class="bubble"><slot></slot></div></div>`;
    } else if (kind === "assistant") {
      html = `<div class="assistant">${who}<div class="body"><slot></slot></div>
        <div class="extras"><slot name="steps"></slot><slot name="status"></slot></div></div>`;
    } else if (kind === "draft") {
      html = `<div class="card draft"><div class="card-head"><hutch-badge tone="warning" label="Not sent"></hutch-badge>
        ${time ? `<span class="time">${escapeHtml(time)}</span>` : ""}</div>
        <div class="paper"><slot></slot></div><div class="actions"><slot name="actions"></slot></div></div>`;
    } else if (kind === "code") {
      html = `<div class="card code"><div class="card-head"><hutch-badge tone="neutral" label="${escapeHtml(label || "Code")}"></hutch-badge>
        ${time ? `<span class="time">${escapeHtml(time)}</span>` : ""}</div>
        <pre><slot name="code"></slot></pre><div class="actions"><slot name="actions"></slot></div></div>`;
    } else if (kind === "suggestion") {
      html = `<div class="card suggestion"><div class="card-head"><hutch-badge tone="primary" label="Suggestion"></hutch-badge></div>
        <div><slot></slot></div><div class="actions"><slot name="actions"></slot></div></div>`;
    } else if (kind === "steps") {
      html = `<div class="assistant">${who}<button class="disclosure" aria-expanded="${open}" aria-controls="steps">
        <hutch-icon name="chevR" size="xs"></hutch-icon><span>${escapeHtml(label || "Show steps")}</span></button>
        <div id="steps" ${open ? "" : "hidden"}><slot></slot></div></div>`;
    } else if (kind === "record") {
      html = `<div class="record"><hutch-icon name="check" size="xs"></hutch-icon><span><slot></slot></span>
        ${time ? `<span class="time">${escapeHtml(time)}</span>` : ""}</div>`;
    } else if (kind === "failed") {
      html = `<div class="card failed"><div class="title"><hutch-icon name="alert" size="sm"></hutch-icon>
        ${escapeHtml(label || "Run stopped")}</div><div><slot></slot></div>
        <div class="actions"><slot name="actions"></slot></div></div>`;
    } else if (kind === "between") {
      html = `<div class="between" role="group" aria-label="${escapeHtml(label || "Assistants talking")}">
        ${avatar}${avatar}<span class="label">${escapeHtml(label || "Assistants talking")}</span>
        <slot name="actions"></slot></div>${open ? '<div class="card"><slot></slot></div>' : ""}`;
    } else {
      this.shadowRoot.innerHTML = `<div class="card failed" role="note">
        <div class="title"><hutch-icon name="alert" size="sm"></hutch-icon> Unknown message kind</div>
        <slot></slot></div>`;
      console.warn(`hutch-bubble: unknown kind "${kind}"`);
      return;
    }
    this.shadowRoot.innerHTML = html;
  }
}

define("hutch-bubble", HutchBubble);
