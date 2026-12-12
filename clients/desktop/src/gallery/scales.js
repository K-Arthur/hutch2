import { escapeHtml, section } from "./util.js";

function spacingRows(tokens) {
  return Object.entries(tokens.spacing.all)
    .map(([name, value]) => `<div class="spacing-row">
      <span class="token-name">space/${escapeHtml(name)}</span>
      <span class="spacing-bar" style="width:${escapeHtml(value)}"></span>
      <span class="token-value">${escapeHtml(value)}</span>
    </div>`)
    .join("");
}

function radiusTiles(tokens) {
  return Object.entries(tokens.radius.all)
    .map(([name, value]) => `<div class="swatch">
      <div class="radius-tile" style="border-radius:${escapeHtml(value)}">${escapeHtml(value)}</div>
      <span class="token-name">radius/${escapeHtml(name)}</span>
    </div>`)
    .join("");
}

function roleTable(tokens) {
  const spacing = Object.entries(tokens.spacing.roles)
    .map(([role, value]) => `<tr><td>${escapeHtml(role)}</td><td class="mono">${escapeHtml(value)}</td></tr>`)
    .join("");
  const radius = Object.entries(tokens.radius.roles)
    .map(([role, value]) => `<tr><td>${escapeHtml(role)}</td><td class="mono">${escapeHtml(value)}</td></tr>`)
    .join("");
  return `<div class="split">
    <table class="table"><thead><tr><th>Spacing role</th><th>Value</th></tr></thead><tbody>${spacing}</tbody></table>
    <table class="table"><thead><tr><th>Radius role</th><th>Value</th></tr></thead><tbody>${radius}</tbody></table>
  </div>`;
}

function motion(tokens) {
  const durations = Object.entries(tokens.motion.durations)
    .map(([name, value]) => `<tr><td>${escapeHtml(name)}</td><td class="mono">${escapeHtml(value)}</td></tr>`)
    .join("");
  const states = Object.entries(tokens.motion.states)
    .map(([name, state]) => `<tr><td>${escapeHtml(name)}</td><td class="mono">${escapeHtml(state.duration || "static")}</td><td>${escapeHtml(state.expression)}</td></tr>`)
    .join("");
  return `<div class="split">
    <table class="table"><thead><tr><th>Duration</th><th>Value</th></tr></thead><tbody>${durations}</tbody></table>
    <table class="table"><thead><tr><th>State</th><th>Motion</th><th>Expression</th></tr></thead><tbody>${states}</tbody></table>
  </div>`;
}

export function renderScales(tokens) {
  const body = `<div class="stack">
    <div class="demo"><span class="demo-label">Spacing · ${Object.keys(tokens.spacing.all).length} values</span>${spacingRows(tokens)}</div>
    <div class="demo"><span class="demo-label">Radius · ${Object.keys(tokens.radius.all).length} values</span><div class="grid grid-4">${radiusTiles(tokens)}</div></div>
    ${roleTable(tokens)}
    <div class="demo"><span class="demo-label">Motion · C5 snapshot (the finished file has no motion collection)</span>${motion(tokens)}</div>
  </div>`;
  return section(
    "scales",
    "01 Foundation · radius and spacing",
    "Scales and motion",
    "The 19 spacing values and 13 radius values are generated from the finished file. " +
      "Motion keeps the C5 snapshot because the file has no motion collection; the PR says so.",
    body,
  );
}
