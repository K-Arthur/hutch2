import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";

const KINDS = {
  brief: "Brief",
  finished: "Finished",
  failed: "Stopped",
  watcher: "Watched",
  spend: "Spend",
  housekeeping: "Housekeeping",
};

const styles = `
  :host { display: block; width: var(--update-card-width); max-width: 100%; }
  .card {
    display: grid;
    gap: var(--space-8);
    padding: var(--space-16);
    border: var(--border-width) solid var(--color-line);
    border-radius: var(--radius-panel);
    background: var(--color-surface-panel);
    color: var(--color-text-primary);
  }
  .head { display: flex; align-items: center; gap: var(--space-8); }
  .kind {
    font: var(--font-micro-strong);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--color-text-tertiary);
  }
  .finished .kind { color: var(--color-success); }
  .failed .kind { color: var(--color-error); }
  .watcher .kind { color: var(--color-focus); }
  .spend .kind { color: var(--color-primary); }
  .time { margin-left: auto; font: var(--font-meta); letter-spacing: var(--track-meta); color: var(--color-text-tertiary); }
  h3 { margin: 0; font: var(--font-title-item); letter-spacing: var(--track-title-item); }
  p { margin: 0; font: var(--font-body-small); letter-spacing: var(--track-body-small); color: var(--color-text-secondary); }
  .source { font: var(--font-meta); letter-spacing: var(--track-meta); color: var(--color-focus); }
  .cost { font: var(--font-mono-data); letter-spacing: var(--track-mono-data); color: var(--color-text-secondary); }
  .actions { display: flex; gap: var(--space-8); flex-wrap: wrap; padding-top: var(--space-4); }
`;

class HutchUpdateCard extends HutchElement {
  static sheet = makeSheet(styles);
  static observedAttributes = ["kind", "time", "title", "body", "source", "cost", "label"];

  render() {
    const kind = this.getAttribute("kind") || "brief";
    const label = this.getAttribute("label") || KINDS[kind] || kind;
    const time = this.getAttribute("time") || "";
    const title = this.getAttribute("title") || "Update";
    const body = this.getAttribute("body") || "";
    const source = this.getAttribute("source");
    const cost = this.getAttribute("cost");
    this.shadowRoot.innerHTML = `<article class="card ${escapeHtml(kind)}">
      <div class="head"><span class="kind">${escapeHtml(label)}</span>${
        time ? `<span class="time">${escapeHtml(time)}</span>` : ""
      }</div>
      <h3>${escapeHtml(title)}</h3>
      ${body ? `<p>${escapeHtml(body)}</p>` : ""}
      ${source ? `<span class="source">${escapeHtml(source)}</span>` : ""}
      ${cost ? `<span class="cost">${escapeHtml(cost)}</span>` : ""}
      <div class="actions"><slot name="actions"></slot></div>
    </article>`;
  }
}

define("hutch-update-card", HutchUpdateCard);
