import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";

const STATUS = {
  proposed: { tone: "neutral", label: "Proposed" },
  running: { tone: "success", label: "Running" },
  waiting: { tone: "warning", label: "Waiting on you" },
  executed: { tone: "neutral", label: "Ran" },
  denied: { tone: "error", label: "Denied" },
  failed: { tone: "error", label: "Failed" },
};

const styles = `
  :host { display: block; width: 100%; max-width: var(--chat-column); }
  .card {
    display: grid;
    gap: var(--space-8);
    padding: var(--space-12) var(--space-14);
    border: var(--border-width) solid var(--color-line-strong);
    border-radius: var(--radius-panel);
    background: var(--color-surface-panel);
    color: var(--color-text-primary);
  }
  .head { display: flex; align-items: center; gap: var(--space-8); flex-wrap: wrap; }
  .tool { font: var(--font-label-strong); letter-spacing: var(--track-label-strong); }
  .kind { font: var(--font-meta); letter-spacing: var(--track-meta); color: var(--color-text-tertiary); text-transform: uppercase; }
  .spacer { flex: 1 1 auto; }
  .line { font: var(--font-mono-data); letter-spacing: var(--track-mono-data); color: var(--color-text-secondary); word-break: break-word; }
  .approval { font: var(--font-meta); letter-spacing: var(--track-meta); color: var(--color-warning); }
  .output { margin: 0; padding: var(--space-10) var(--space-12); border-radius: var(--radius-8); background: var(--color-surface-raised);
    font: var(--font-mono-data); letter-spacing: var(--track-mono-data); color: var(--color-text-secondary);
    white-space: pre-wrap; overflow: auto; max-height: var(--tool-output-max-height); }
  details { display: grid; gap: var(--space-6); }
  summary { cursor: pointer; color: var(--color-text-tertiary); font: var(--font-meta); letter-spacing: var(--track-meta); }
  .truncated { color: var(--color-text-tertiary); font: var(--font-meta); }
`;

class HutchToolCard extends HutchElement {
  static sheet = makeSheet(styles);
  static observedAttributes = ["tool", "status", "command", "args", "output", "approval", "output-truncated"];

  render() {
    const tool = this.getAttribute("tool") || "tool";
    const status = STATUS[this.getAttribute("status")] || STATUS.proposed;
    const command = this.getAttribute("command") || "";
    const args = this.getAttribute("args") || "";
    const output = this.getAttribute("output") || "";
    const approval = this.getAttribute("approval") || "";
    const truncated = this.hasAttribute("output-truncated");
    this.shadowRoot.innerHTML = `<section class="card" role="group" aria-label="${escapeHtml(tool)} tool call">
      <div class="head">
        <span class="kind">Tool</span>
        <span class="tool">${escapeHtml(tool)}</span>
        <span class="spacer"></span>
        <hutch-badge tone="${status.tone}" label="${status.label}"></hutch-badge>
      </div>
      ${command ? `<div class="line">${escapeHtml(command)}</div>` : ""}
      ${approval ? `<div class="approval">${escapeHtml(approval)}</div>` : ""}
      ${args || output ? `<details><summary>Details</summary>
        ${args ? `<pre class="output">${escapeHtml(args)}</pre>` : ""}
        ${output ? `<pre class="output">${escapeHtml(output)}</pre>` : ""}
        ${truncated ? `<span class="truncated">Output shortened for display; the full receipt is in the transcript.</span>` : ""}
      </details>` : ""}
    </section>`;
  }
}

define("hutch-tool-card", HutchToolCard);
