import { HutchElement, define, escapeHtml, makeSheet } from "./base.js";
import { accessibilitySpec } from "../tokens/accessibility.generated.js";

const SHAPES = {
  "needs-you": "dot",
  running: "ring",
  failed: "diamond",
  ready: "dot",
  finished: "dot",
};

const styles = `
  :host { display: block; }
  .legend {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: var(--space-16);
  }
  .item {
    display: grid;
    gap: var(--space-6);
    padding: var(--space-12);
    border: var(--border-width) solid var(--color-line);
    border-radius: var(--radius-panel);
    background: var(--color-surface-panel);
  }
  .shape {
    width: var(--status-shape-size);
    height: var(--status-shape-size);
    color: var(--color-text-tertiary);
  }
  .item[data-status="needs-you"] .shape { color: var(--color-warning); }
  .item[data-status="running"] .shape { color: var(--color-success); }
  .item[data-status="failed"] .shape { color: var(--color-error); }
  .item[data-status="ready"] .shape { color: var(--color-success); }
  .item[data-status="finished"] .shape { color: var(--color-text-tertiary); }
  .shape.dot { border-radius: 50%; background: currentColor; }
  .shape.ring {
    border: var(--status-shape-border) solid currentColor;
    border-right-color: transparent;
    border-radius: 50%;
    animation: turn var(--duration-wait) linear infinite;
  }
  .shape.diamond {
    width: var(--diamond-size);
    height: var(--diamond-size);
    margin: var(--diamond-margin);
    background: currentColor;
    border-radius: var(--diamond-radius);
    transform: rotate(45deg);
  }
  .label { font: var(--font-label-strong); letter-spacing: var(--track-label-strong); }
  .note { font: var(--font-body-small); letter-spacing: var(--track-body-small); color: var(--color-text-secondary); }
  @keyframes turn { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .shape.ring { animation: none; } }
  :host-context([data-reduce-motion="true"]) .shape.ring { animation: none; }
  @media (max-width: 1100px) { .legend { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
`;

class HutchStatusLegend extends HutchElement {
  static sheet = makeSheet(styles);

  render() {
    const items = accessibilitySpec.statusLegend
      .map((item) => {
        const shape = SHAPES[item.id] || "dot";
        return `<li class="item" data-status="${escapeHtml(item.id)}">
          <span class="shape ${shape}" aria-hidden="true"></span>
          <span class="label">${escapeHtml(item.label)}</span>
          <span class="note">${escapeHtml(item.note)}</span>
        </li>`;
      })
      .join("");
    this.shadowRoot.innerHTML = `<ul class="legend" aria-label="Status legend">${items}</ul>`;
  }
}

define("hutch-status-legend", HutchStatusLegend);
