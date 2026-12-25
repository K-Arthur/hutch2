import { escapeHtml } from "../util.js";

const GLYPHS = { pass: "✓", warn: "!", fail: "✕" };

/** `pre` is `{report}` when the daemon answered, `{error}` when it did not, and nothing before it loads. */
export function isBlocked(pre) {
  return Boolean(pre?.report?.blocked);
}

export function failingCount(pre) {
  return Number(pre?.report?.summary?.fail || 0);
}

function headline(report) {
  const parts = [`${report.checks.length} CHECKS`];
  if (report.summary.warn) parts.push(`${report.summary.warn} WARN`);
  if (report.summary.fail) parts.push(`${report.summary.fail} FAIL`);
  return `PRE-FLIGHT · ${parts.join(" · ")}`;
}

function rowHtml(check) {
  return `<li class="pf-row" data-status="${escapeHtml(check.status)}" data-check="${escapeHtml(check.id)}">
    <span class="pf-glyph" aria-hidden="true">${GLYPHS[check.status] || "•"}</span>
    <span class="pf-label">${escapeHtml(check.label)}<span class="sr-only"> ${escapeHtml(check.status)}</span></span>
    <span class="pf-detail">${escapeHtml(check.detail)}</span>
  </li>`;
}

export function preflightHtml(pre) {
  if (pre?.error) {
    return `<div class="pf-panel"><span class="studio-overline" data-tone="warning">PRE-FLIGHT UNAVAILABLE</span>
      <p class="form-error" role="alert">${escapeHtml(pre.error)}</p></div>`;
  }
  if (!pre?.report) {
    return `<div class="pf-panel"><span class="studio-overline">PRE-FLIGHT</span>
      <p class="studio-note">Checks load with the selected post.</p></div>`;
  }
  const { report } = pre;
  return `<div class="pf-panel" data-blocked="${report.blocked}">
    <span class="studio-overline" data-tone="${report.blocked ? "error" : report.summary.warn ? "warning" : "primary"}">${escapeHtml(headline(report))}</span>
    <ul class="pf-list" aria-label="Pre-flight checks">${report.checks.map(rowHtml).join("")}</ul>
  </div>`;
}
