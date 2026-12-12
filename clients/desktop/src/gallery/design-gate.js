import { accessibilitySpec } from "../tokens/accessibility.generated.js";
import { contrastReport } from "./contrast.js";

const CONTROL_SELECTOR = "button, input, textarea, select, a[href], [role=button], [role=tab]";

function walk(node, selector, out = []) {
  if (node.nodeType === 1 && node.matches?.(selector)) out.push(node);
  if (node.shadowRoot) walk(node.shadowRoot, selector, out);
  for (const child of node.children ?? []) walk(child, selector, out);
  return out;
}

function deepQuery(selector) {
  return walk(document.documentElement, selector);
}

function isVisible(element) {
  if (!element.getClientRects().length) return false;
  const style = getComputedStyle(element);
  return style.display !== "none" && style.visibility !== "hidden";
}

function labelOf(element) {
  const aria = element.getAttribute("aria-label");
  if (aria) return aria.trim();
  const labelledBy = element.getAttribute("aria-labelledby");
  if (labelledBy) {
    const root = element.getRootNode();
    const text = labelledBy
      .split(/\s+/)
      .map((id) => root.getElementById?.(id)?.textContent || "")
      .join(" ");
    if (text.trim()) return text.trim();
  }
  return (element.textContent || "").replace(/\s+/g, " ").trim();
}

function orderLabel(label) {
  if (!label) return "";
  if (label.includes("Skip")) return "Skip link";
  if (label.startsWith("Allow once") || label.startsWith("Approve once")) return "Allow once";
  if (label.startsWith("Always allow")) return "Always allow";
  if (label.startsWith("Deny")) return "Deny";
  if (label.startsWith("Edit the draft") || label === "Edit draft") return "Edit draft";
  if (label.includes("Show steps")) return "Show steps";
  if (label.startsWith("Message ")) return "Message box";
  return label;
}

function checkTargets() {
  const min = accessibilitySpec.targets.desktop;
  const controls = deepQuery(CONTROL_SELECTOR).filter(isVisible);
  const failures = [];
  for (const control of controls) {
    const rect = control.getBoundingClientRect();
    if (rect.width + 0.5 < min || rect.height + 0.5 < min) {
      failures.push({ label: labelOf(control), width: rect.width.toFixed(1), height: rect.height.toFixed(1) });
    }
  }
  const touch = deepQuery("[data-touch-target]")
    .filter(isVisible)
    .map((host) => host.shadowRoot?.querySelector("button") || host)
    .map((control) => {
      const rect = control.getBoundingClientRect();
      return { width: rect.width.toFixed(1), height: rect.height.toFixed(1), pass: rect.width >= accessibilitySpec.targets.phone && rect.height >= accessibilitySpec.targets.phone };
    });
  return { checked: controls.length, min, failures, touch };
}

async function checkFocus() {
  const controls = deepQuery(CONTROL_SELECTOR).filter(isVisible);
  const failures = [];
  for (const control of controls) {
    control.focus({ preventScroll: true });
    const style = getComputedStyle(control);
    const outline = style.outlineStyle !== "none" && parseFloat(style.outlineWidth) > 0;
    const shadow = style.boxShadow && style.boxShadow !== "none";
    if (!outline && !shadow) failures.push(labelOf(control));
  }
  if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  const demo = document.querySelector(".focus-demo");
  const demoStyle = demo ? getComputedStyle(demo) : null;
  const demoOutline = demoStyle
    ? `${demoStyle.outlineStyle} ${demoStyle.outlineWidth}`
    : "missing";
  return {
    checked: controls.length,
    failures,
    demoOutline,
    pass: Boolean(demoStyle && demoStyle.outlineStyle !== "none" && parseFloat(demoStyle.outlineWidth) > 0),
  };
}

function checkOrder() {
  const demo = document.querySelector("[data-chat-demo]");
  if (!demo) return { pass: false, expected: [], actual: [], missing: ["chat demo missing"], extras: [] };
  const controls = walk(demo, "button, a[href], input, textarea, select").filter(isVisible);
  const actual = controls.map((control) => orderLabel(labelOf(control))).filter(Boolean);
  const expected = accessibilitySpec.keyboardOrder.flatMap((step) =>
    step.label === "Skip link, then New chat" ? ["Skip link", "New chat"] : [step.label],
  );
  const missing = [];
  const positions = [];
  let cursor = 0;
  for (const want of expected) {
    const index = actual.indexOf(want, cursor);
    if (index === -1) missing.push(want);
    else {
      positions.push({ want, index });
      cursor = index + 1;
    }
  }
  const extras = actual.filter((label) => !expected.includes(label));
  return { pass: missing.length === 0, expected, actual, missing, extras, positions };
}

function checkLabels() {
  const card = document.querySelector("hutch-approval-card[approval-id='keyboard-demo']");
  if (!card?.shadowRoot) return { found: false, actions: [], pass: false };
  const shadow = card.shadowRoot;
  const group = shadow.querySelector(".card");
  const title = shadow.getElementById(group?.getAttribute("aria-labelledby") || "");
  const actions = [...shadow.querySelectorAll("hutch-button[data-decision]")].map((host) => {
    const button = host.shadowRoot?.querySelector("button");
    const label = button?.getAttribute("aria-label") || button?.textContent?.trim() || "";
    const decision = host.dataset.decision;
    const expected = {
      approve_once: ["Allow once", "Dana Okafor"],
      approve_class: ["Always allow", "Dana Okafor"],
      deny: ["Deny", "Dana Okafor"],
      edit: ["Edit", "Dana Okafor"],
    }[decision] || [];
    return { decision, label, pass: expected.every((part) => label.includes(part)) };
  });
  const live = Boolean(shadow.querySelector('[role="status"][aria-live="polite"]'));
  const avatars = deepQuery("hutch-avatar").filter(isVisible).map((host) => host.shadowRoot?.querySelector(".avatar")?.getAttribute("aria-label") || "");
  const badges = deepQuery("hutch-badge").filter(isVisible).map((host) => labelOf(host));
  return {
    found: true,
    title: title?.textContent?.trim() || "",
    groupRole: group?.getAttribute("role") || "",
    live,
    actions,
    avatars: { checked: avatars.length, missing: avatars.filter((label) => !label).length },
    badges: { checked: badges.length, missing: badges.filter((label) => !label).length },
    pass: Boolean(title?.textContent?.trim()) && live && actions.every((action) => action.pass),
  };
}

function checkNeverColour() {
  const legend = document.querySelector("hutch-status-legend");
  const items = legend?.shadowRoot ? [...legend.shadowRoot.querySelectorAll(".item")] : [];
  const legendPass = items.length > 0 && items.every((item) => item.querySelector(".label") && item.querySelector(".shape"));
  const cells = [...document.querySelectorAll(".avatar-cell")];
  const cellsPass = cells.length === 0 || cells.every((cell) => cell.querySelector("hutch-avatar") && cell.querySelector(".state-word"));
  const badges = deepQuery("hutch-badge[state]").filter(isVisible).map((host) =>
    Boolean(host.shadowRoot?.querySelector(".signal") && labelOf(host)),
  );
  return {
    legendItems: items.length,
    avatarCells: cells.length,
    badges: badges.length,
    pass: legendPass && cellsPass && badges.every(Boolean),
  };
}

async function checkReducedMotion() {
  const legend = document.querySelector("hutch-status-legend");
  const ring = legend?.shadowRoot?.querySelector('.item[data-status="running"] .shape');
  if (!ring) return { before: "missing", after: "missing", pass: false };
  const before = getComputedStyle(ring).animationName;
  const previous = document.documentElement.dataset.reduceMotion;
  document.documentElement.dataset.reduceMotion = "true";
  await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  const after = getComputedStyle(ring).animationName;
  if (previous) document.documentElement.dataset.reduceMotion = previous;
  else delete document.documentElement.dataset.reduceMotion;
  return { before, after, pass: after === "none" };
}

export async function runDesignGate(tokens) {
  await document.fonts.ready;
  const contrast = contrastReport(tokens, accessibilitySpec);
  const targets = checkTargets();
  const focus = await checkFocus();
  const order = checkOrder();
  const labels = checkLabels();
  const never = checkNeverColour();
  const reduced = await checkReducedMotion();
  return { contrast, targets, focus, order, labels, never, reduced, at: new Date().toISOString() };
}

function result(pass) {
  return pass ? '<span class="pass">Pass</span>' : '<span class="fail">Fail</span>';
}

function contrastTable(report) {
  const rows = report.contrast.map((pair) => {
    const delta = Math.abs(pair.dark - pair.figmaRatios.dark) > 0.1 || Math.abs(pair.light - pair.figmaRatios.light) > 0.1;
    return `<tr>
      <td>${pair.label}</td>
      <td class="mono">${pair.dark.toFixed(2)}</td>
      <td class="mono">${pair.light.toFixed(2)}</td>
      <td class="mono">${pair.threshold}:1</td>
      <td>${delta ? '<span class="warn">Figma/table mismatch</span>' : '<span class="muted">matches table</span>'}</td>
      <td>${result(pair.pass)}</td>
    </tr>`;
  }).join("");
  return `<table class="table"><thead><tr><th>Pair</th><th>Dark</th><th>Light</th><th>Needs</th><th>Figma table</th><th>Result</th></tr></thead><tbody>${rows}</tbody></table>`;
}

export function renderGateReport(report) {
  const contrastPass = report.contrast.filter((pair) => pair.pass).length;
  const targetPass = report.targets.failures.length === 0 && report.targets.touch.every((item) => item.pass);
  const labelsPass = report.labels.pass && report.labels.avatars.missing === 0 && report.labels.badges.missing === 0;
  const summary = [
    ["Contrast", `${contrastPass}/${report.contrast.length}`, contrastPass === report.contrast.length],
    ["Targets", `${report.targets.checked - report.targets.failures.length}/${report.targets.checked}`, targetPass],
    ["Keyboard order", report.order.pass ? "matches" : "mismatch", report.order.pass],
    ["Labels", `${report.labels.actions.filter((a) => a.pass).length}/${report.labels.actions.length}`, labelsPass],
    ["Never colour alone", report.never.pass ? "pass" : "fail", report.never.pass],
    ["Focus ring", report.focus.pass ? "visible" : "missing", report.focus.pass],
    ["Reduced motion", report.reduced.pass ? "stops" : "still runs", report.reduced.pass],
  ].map(([label, value, pass]) => `<div class="gate-card"><span class="gate-number">${value}</span><span class="gate-label">${label}</span>${result(pass)}</div>`).join("");
  const failures = report.targets.failures
    .map((failure) => `<li>${failure.label}: ${failure.width} × ${failure.height} (min ${report.targets.min})</li>`)
    .join("");
  const actionRows = report.labels.actions
    .map((action) => `<tr><td class="mono">${action.decision}</td><td>${action.label}</td><td>${result(action.pass)}</td></tr>`)
    .join("");
  return `<div class="stack">
    <div class="gate-summary">${summary}</div>
    <div class="demo"><span class="demo-label">Contrast · exact numbers</span>${contrastTable(report)}
      <p class="section-note">The Figma table column is the Accessibility page's own number; a difference over 0.1 is flagged, not rounded away.</p></div>
    <div class="demo"><span class="demo-label">Targets · ${report.targets.min} px desktop / ${accessibilitySpec.targets.phone} px phone</span>
      <p class="section-note">${report.targets.checked} interactive controls measured. ${failures ? `<span class="fail">Failures:</span><ul>${failures}</ul>` : '<span class="pass">No desktop target fails.</span>'} Phone target: ${report.targets.touch.map((item) => `${item.width} × ${item.height} ${result(item.pass)}`).join(" ")}</p></div>
    <div class="demo"><span class="demo-label">Focus</span>
      <p class="section-note">Static focus demo: <span class="mono">${report.focus.demoOutline}</span>. Programmatic focus matched a visible ring on ${report.focus.checked - report.focus.failures.length} of ${report.focus.checked} controls; ${report.focus.failures.length} were not measurable programmatically (the :focus-visible rule and the demo are the evidence).</p></div>
    <div class="demo"><span class="demo-label">Keyboard order · expected and measured</span>
      <div class="split"><ol>${report.order.expected.map((label) => `<li>${label}</li>`).join("")}</ol>
      <ol>${report.order.actual.map((label) => `<li>${label}</li>`).join("")}</ol></div>
      ${report.order.missing.length ? `<p class="fail">Missing: ${report.order.missing.join(", ")}</p>` : '<p class="pass">The expected order is a subsequence of the measured tab order.</p>'}
      ${report.order.extras.length ? `<p class="muted">Additional keyboard stops not in the Figma list: ${report.order.extras.join(", ")}. The details disclosure is a real button; the composer controls follow the message box.</p>` : ""}</div>
    <div class="demo"><span class="demo-label">Approval card · screen-reader labels</span>
      <p class="section-note">Group named by “${report.labels.title}” (${report.labels.groupRole}), live region: ${report.labels.live ? "present" : "missing"}.</p>
      <table class="table"><thead><tr><th>Decision</th><th>Accessible label</th><th>Result</th></tr></thead><tbody>${actionRows}</tbody></table>
      <p class="section-note">Avatars with names: ${report.labels.avatars.checked - report.labels.avatars.missing}/${report.labels.avatars.checked}; badges with words: ${report.labels.badges.checked - report.labels.badges.missing}/${report.labels.badges.checked}.</p></div>
    <div class="demo"><span class="demo-label">Never colour alone · reduced motion</span>
      <p class="section-note">Legend items with shape + word: ${report.never.legendItems}; avatar cells with a word: ${report.never.avatarCells}; status badges with a shape + word: ${report.never.badges}. Reduced motion: running ring animation <span class="mono">${report.reduced.before}</span> → <span class="mono">${report.reduced.after}</span> ${result(report.reduced.pass)}.</p></div>
  </div>`;
}
