import { escapeHtml } from "../util.js";
import { emptyState, pageHeader } from "../rows.js";

const WATCH_KINDS = new Set(["mail", "folder", "calendar"]);

function findLine(brief, lineId) {
  if (!lineId) return null;
  for (const key of ["priorities", "overnight_changes", "waiting_approvals"]) {
    const found = (brief[key] || []).find((line) => line.line_id === lineId);
    if (found) return found;
  }
  const audit = brief.standing_rules;
  if (audit && audit.line_id === lineId) return audit;
  return null;
}

function valueText(value) {
  if (Array.isArray(value)) return value.map((item) => (typeof item === "object" ? JSON.stringify(item) : String(item))).join(", ");
  if (value && typeof value === "object") return JSON.stringify(value);
  return String(value);
}

function fieldRows(source) {
  return Object.entries(source || {})
    .filter(([, value]) => value !== null && value !== undefined && value !== "")
    .map(
      ([key, value]) => `<div class="brief-source-row" data-source-field="${escapeHtml(key)}">
        <dt>${escapeHtml(key)}</dt>
        <dd>${escapeHtml(valueText(value))}</dd>
      </div>`,
    )
    .join("");
}

function targetLink(source) {
  const kind = source?.kind;
  if (kind === "approval") {
    const id = source.id || "";
    const href = typeof source.href === "string" && source.href.startsWith("#/")
      ? source.href
      : `#/approvals?approval=${encodeURIComponent(id)}`;
    return `<a class="row-action" href="${escapeHtml(href)}">Open approval</a>`;
  }
  if (kind === "run") {
    const id = source.id || "";
    const href = typeof source.href === "string" && source.href.startsWith("#/")
      ? source.href
      : `#/runs/${encodeURIComponent(id)}`;
    return `<a class="row-action" href="${escapeHtml(href)}">Open run</a>`;
  }
  return "";
}

function fileAction(source) {
  if (!WATCH_KINDS.has(source?.kind) || !source.path) return "";
  if (source.change === "removed") {
    return `<span class="brief-source-state" data-brief-source-state="removed">removed — no file to open</span>`;
  }
  return `<button class="row-action" type="button" data-action="open-brief-source" data-brief-source-path="${escapeHtml(
    source.path,
  )}">Open file</button>`;
}

function sourceBody(brief, lineId) {
  const header = pageHeader("Source record", "The brief line and the source record it names, as the daemon returned them.");
  if (!brief || brief.status !== "ready" || !brief.brief) {
    const unavailable = brief?.status === "unavailable";
    return `<div class="view-narrow" data-brief-source-view data-source-state="unavailable">${header}${emptyState(
      unavailable ? "The source record is unavailable" : "No brief yet",
      unavailable
        ? brief?.error?.message || "The morning brief could not be read."
        : "No morning brief has been produced yet, so there is no source record to show.",
    )}</div>`;
  }
  const line = findLine(brief.brief, lineId);
  if (!line) {
    return `<div class="view-narrow" data-brief-source-view data-source-state="missing">${header}${emptyState(
      "That source is not in the current brief",
      "The line is no longer in the latest morning brief. Nothing was opened.",
    )}</div>`;
  }
  const source = line.source || {};
  return `<div class="view-narrow brief-source-view" data-brief-source-view data-source-state="ready" data-line-id="${escapeHtml(
    line.line_id || "",
  )}">
    ${header}
    <hutch-panel data-brief-source-panel>
      <span slot="header" class="panel-title">${escapeHtml(line.text || "")}</span>
      <div class="brief-source-actions">${targetLink(source)}${fileAction(source)}</div>
      <dl class="brief-source-fields">
        <div class="brief-source-row"><dt>line</dt><dd>${escapeHtml(line.line_id || "")}</dd></div>
        <div class="brief-source-row"><dt>kind</dt><dd>${escapeHtml(line.kind || "")}</dd></div>
        ${fieldRows(source)}
      </dl>
    </hutch-panel>
  </div>`;
}

export function renderBriefSource(brief, lineId) {
  return sourceBody(brief, lineId);
}
