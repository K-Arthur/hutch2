import { accessibilitySpec } from "../tokens/accessibility.generated.js";
import { renderAvatarGrid } from "./avatars.js";
import { contrastReport } from "./contrast.js";
import { escapeHtml, section } from "./util.js";

function contrastTable(tokens) {
  const report = contrastReport(tokens, accessibilitySpec);
  const rows = report
    .map((pair) => `<tr>
      <td>${escapeHtml(pair.label)}<div class="muted mono">${escapeHtml(pair.foreground)} on ${escapeHtml(pair.background)}</div></td>
      <td>${escapeHtml(pair.usedFor)}</td>
      <td class="mono">${pair.threshold}:1</td>
      <td class="mono">${pair.dark.toFixed(2)} <span class="muted">/ ${pair.figmaRatios.dark.toFixed(1)}</span></td>
      <td class="mono">${pair.light.toFixed(2)} <span class="muted">/ ${pair.figmaRatios.light.toFixed(1)}</span></td>
      <td>${pair.pass ? '<span class="pass">Pass</span>' : '<span class="fail">Fail</span>'}</td>
    </tr>`)
    .join("");
  const decorative = accessibilitySpec.decorative
    .map((item) => `<tr><td>${escapeHtml(item.label)}</td><td>${escapeHtml(item.usedFor)}</td><td colspan="4" class="muted">${escapeHtml(item.result)}</td></tr>`)
    .join("");
  const failures = report.filter((pair) => !pair.pass);
  return `<div class="demo">
    <span class="demo-label">Contrast table · computed from the generated tokens, both modes</span>
    <table class="table">
      <thead><tr><th>Pair</th><th>Used for</th><th>Needs</th><th>Dark (computed / Figma)</th><th>Light (computed / Figma)</th><th>Result</th></tr></thead>
      <tbody>${rows}${decorative}</tbody>
    </table>
    <p class="section-note">${failures.length === 0
      ? "All pairs pass in both modes. Figma-table numbers are shown beside the computed values; a difference over 0.1 is called out in the design-gate report."
      : `${failures.length} pair(s) fail in at least one mode; the exact numbers are shown above and in the design-gate report.`
    }</p>
  </div>`;
}

function targetsAndFocus() {
  return `<div class="split">
    <div class="demo">
      <span class="demo-label">Targets · ${accessibilitySpec.targets.desktop} desktop, ${accessibilitySpec.targets.phone} phone</span>
      <div class="row">
        <div class="target-box" style="width:var(--tap-target-desktop);height:var(--tap-target-desktop)">${accessibilitySpec.targets.desktop}</div>
        <div class="target-box phone" style="width:var(--tap-target-phone);height:var(--tap-target-phone)">${accessibilitySpec.targets.phone}</div>
        <hutch-button kind="primary" touch data-touch-target>Phone target</hutch-button>
      </div>
      <p class="section-note">${escapeHtml(accessibilitySpec.targets.note)}</p>
    </div>
    <div class="demo">
      <span class="demo-label">Focus · ${accessibilitySpec.focus.ringWidth} px ring at ${accessibilitySpec.focus.ringOffset} px offset</span>
      <div class="row">
        <button class="demo-control focus-demo" type="button">Focus demo</button>
        <hutch-button kind="secondary">Reachable with Tab</hutch-button>
      </div>
      <p class="section-note">${escapeHtml(accessibilitySpec.focus.note)}</p>
    </div>
  </div>`;
}

function legend() {
  const badges = accessibilitySpec.statusLegend
    .map((item) => `<hutch-badge state="${escapeHtml(item.id)}">${escapeHtml(item.label)}</hutch-badge>`)
    .join("");
  return `<div class="demo">
    <span class="demo-label">Every state has a shape and a word</span>
    <hutch-status-legend></hutch-status-legend>
    <div class="row">${badges}</div>
    <p class="section-note">${escapeHtml(accessibilitySpec.neverColourAlone)}</p>
  </div>`;
}

function screenReader() {
  const rows = accessibilitySpec.screenReader
    .map((row) => `<tr><td>${escapeHtml(row.part)}</td><td>${escapeHtml(row.role)}</td><td>${escapeHtml(row.announced)}</td><td>${escapeHtml(row.keyboard)}</td></tr>`)
    .join("");
  return `<div class="demo">
    <span class="demo-label">Screen reader spec</span>
    <table class="table">
      <thead><tr><th>Part</th><th>Role and name</th><th>What is announced</th><th>Keyboard</th></tr></thead>
      <tbody>${rows}</tbody>
    </table>
  </div>`;
}

function chatDemo() {
  return `<div class="chat-demo" data-chat-demo>
    <div class="row">
      <a class="demo-control" href="#chat-transcript">Skip to chat</a>
      <button class="demo-control" type="button">New chat</button>
      <button class="demo-control" type="button">Chat list</button>
      <button class="demo-control" type="button">Run details</button>
    </div>
    <div class="chat-column" id="chat-transcript">
      <hutch-bubble kind="assistant" author="Mail" time="09:41" resident="capsule" state="waiting">
        The Tagus Room fits 18 and you’re free all day on the 14th. The page doesn’t say whether the projector is included, so the draft asks.
        <hutch-badge slot="status" state="needs-you">Waiting for your approval to send the reply</hutch-badge>
      </hutch-bubble>
      <hutch-bubble kind="steps" author="Mail" resident="capsule" state="waiting" label="4 steps · 9.7s · $0.03 · Show steps">
        <ol><li>Read three emails from Dana.</li><li>Checked the calendar.</li><li>Read the venue page.</li><li>Drafted the reply.</li></ol>
      </hutch-bubble>
      <hutch-approval-card approval-id="keyboard-demo"></hutch-approval-card>
      <p class="live" data-decision-live>Decision will appear here.</p>
      <hutch-composer assistant="Mail" model="GPT-5" mode="Hybrid" cap="$0.50 cap"></hutch-composer>
      <p class="live" data-send-live>Sent messages will appear here.</p>
    </div>
  </div>`;
}

function keyboardOrder() {
  const steps = accessibilitySpec.keyboardOrder
    .map((step) => `<li>${escapeHtml(step.label)}</li>`)
    .join("");
  return `<div class="demo">
    <span class="demo-label">Keyboard order on a job chat</span>
    <div class="split">
      <div>
        <ol>${steps}</ol>
        <p class="section-note">Shortcuts: ${accessibilitySpec.shortcuts.map(escapeHtml).join("; ")}.</p>
      </div>
      ${chatDemo()}
    </div>
  </div>`;
}

const GATE_PLACEHOLDER = '<div data-gate-report><p class="section-note">Running the design-gate checks…</p></div>';

export function renderAccessibility(tokens, mode) {
  return [
    section("accessibility-contrast", "07 Accessibility · A", "Contrast you can measure",
      "The Figma contrast table, recomputed from the generated tokens in both modes. Alpha values are composited over the stated background.",
      contrastTable(tokens)),
    section("accessibility-never-colour", "07 Accessibility · B", "Never colour alone",
      "Every state has a shape and a word as well as a colour.",
      legend()),
    section("accessibility-targets", "07 Accessibility · C", "Room to tap, a ring to follow",
      "Targets, focus and reduced motion from the Accessibility page.",
      targetsAndFocus()),
    section("accessibility-screen-reader", "07 Accessibility · D", "What a screen reader hears",
      "The roles, names, live regions and keyboard behaviour the approval surface and chat use.",
      screenReader()),
    section("accessibility-keyboard", "07 Accessibility · E", "Keyboard order on a job chat",
      "Tab follows reading order; the gate is announced but does not steal focus; its shortcuts work from anywhere in the chat.",
      keyboardOrder()),
    section("accessibility-gate", "07 Accessibility · design gate", "Design gate check",
      "The live checks against the rendered gallery. A failing requirement is shown with its numbers.",
      GATE_PLACEHOLDER),
  ].join("");
}

export function renderGateView(tokens, mode) {
  return section(
    "gate",
    "07 Accessibility · design gate",
    "Design gate check",
    "The rendered gallery is checked for contrast, target sizes, focus, keyboard order, screen-reader labels and never-colour-alone status. " +
      "The chat surface is included so the keyboard order is measured, not asserted.",
    `<div data-gate-report><p class="section-note">Running the design-gate checks…</p></div>
      <div class="demo"><span class="demo-label">Gate controls</span><div class="row">
        <button class="demo-control focus-demo" type="button">Focus demo</button>
        <hutch-button kind="primary" touch data-touch-target>Phone target</hutch-button>
      </div></div>
      <div class="demo"><hutch-status-legend></hutch-status-legend></div>
      <div class="demo"><span class="demo-label">Avatar set · all resident/state combinations</span>${renderAvatarGrid(tokens)}</div>
      <div class="demo">${chatDemo()}</div>`,
  );
}
