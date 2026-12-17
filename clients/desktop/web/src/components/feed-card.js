import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";

const TYPES = {
  waiting: "Needs you",
  facts: "Found for you",
  media: "Found for you",
  carousel: "Found for you",
  working: "Working",
  done: "Done",
};

const styles = `
  :host { display: block; width: var(--feed-card-width); max-width: 100%; }
  .card {
    display: grid;
    gap: var(--space-8);
    padding: var(--space-16);
    border: var(--border-width) solid var(--color-line);
    border-radius: var(--radius-panel);
    background: var(--color-surface-panel);
    color: var(--color-text-primary);
  }
  .waiting { border-color: var(--color-warning-line); }
  .working { border-color: var(--color-primary-wash); }
  .head { display: flex; align-items: center; gap: var(--space-8); }
  .kind {
    font: var(--font-micro-strong);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--color-text-tertiary);
  }
  .waiting .kind { color: var(--color-warning); }
  .working .kind { color: var(--color-success); }
  .time { margin-left: auto; font: var(--font-meta); letter-spacing: var(--track-meta); color: var(--color-text-tertiary); }
  h3 { margin: 0; font: var(--font-title-item); letter-spacing: var(--track-title-item); }
  p { margin: 0; font: var(--font-body-small); letter-spacing: var(--track-body-small); color: var(--color-text-secondary); }
  .media { display: grid; place-items: center; min-height: var(--media-min-height); border-radius: var(--radius-8); background: var(--color-surface-sunken); color: var(--color-text-tertiary); }
  .foot { display: flex; align-items: center; gap: var(--space-8); flex-wrap: wrap; }
  .source { font: var(--font-meta); letter-spacing: var(--track-meta); color: var(--color-focus); }
  .why {
    margin-left: auto;
    padding: var(--space-2) var(--space-4);
    min-height: var(--space-24);
    border: 0;
    background: none;
    color: var(--color-text-tertiary);
    font: var(--font-meta);
    cursor: pointer;
  }
  .actions { display: flex; gap: var(--space-8); flex-wrap: wrap; }
`;

class HutchFeedCard extends HutchElement {
  static sheet = makeSheet(styles);
  static observedAttributes = ["type", "kind", "time", "title", "body", "source", "why"];

  render() {
    const type = this.getAttribute("type") || "facts";
    const kind = this.getAttribute("kind") || TYPES[type] || type;
    const time = this.getAttribute("time") || "";
    const title = this.getAttribute("title") || "Update";
    const body = this.getAttribute("body") || "";
    const source = this.getAttribute("source");
    const why = this.getAttribute("why");
    const media = type === "media" || type === "carousel";
    this.shadowRoot.innerHTML = `<article class="card ${escapeHtml(type)}">
      <div class="head"><span class="kind">${escapeHtml(kind)}</span>${
        time ? `<span class="time">${escapeHtml(time)}</span>` : ""
      }</div>
      <h3>${escapeHtml(title)}</h3>
      ${body ? `<p>${escapeHtml(body)}</p>` : ""}
      ${media ? '<slot name="media"><div class="media" role="img" aria-label="Media preview"><hutch-icon name="file" size="lg"></hutch-icon></div></slot>' : ""}
      <slot name="details"></slot>
      <div class="foot">
        ${source ? `<span class="source">${escapeHtml(source)}</span>` : ""}
        ${why ? `<button class="why" type="button" data-feed-action="why" data-feed-card-id="${escapeHtml(this.getAttribute("data-feed-id") || "")}" aria-expanded="false">Why this</button>` : ""}
      </div>
      <div class="actions"><slot name="actions"></slot></div>
    </article>`;
  }
}

define("hutch-feed-card", HutchFeedCard);
