// A routine's history (Figma AI06): when each firing was, what started it,
// what came of it and which attempt, and the last thirty days counted.
import { escapeHtml as esc } from "../util.js";
import { nextRunWords } from "./routines.js";

function resultWords(result) {
  if (!result) return "";
  const word = result.result || result.run;
  const tone = result.result === "Succeeded" ? "ok" : result.tone;
  return `<span class="routine-dot" data-tone="${esc(tone)}"></span>${esc(word)}`;
}

function row(item, now, routineId) {
  const when = item.when ? nextRunWords(item.when, now) : "—";
  const result = `<span class="routine-result-head">${resultWords(item.result)}</span>`;
  const linked = routineId && item.firing
    ? `<button type="button" class="routine-result-link" data-open-routine-run="${esc(routineId)}" data-firing="${esc(item.firing)}" aria-label="Open run ${esc(item.firing)}">${result}</button>`
    : result;
  return `<div class="routine-row routine-history-row" role="row">
    <span role="cell">${esc(when)}</span>
    <span role="cell">${esc(item.started_by || "")}</span>
    <span role="cell">${linked}</span>
    <span role="cell">${esc(item.attempt || "—")}</span>
    ${item.note ? `<span role="cell" class="routine-history-note"${item.warn ? ' data-tone="warn"' : ""}>${esc(item.note)}</span>` : ""}
  </div>`;
}

export function renderHistory(view, now = new Date(), routineId = "") {
  const items = Array.isArray(view?.items) ? view.items : [];
  const c = view?.last_30_days || {};
  const rows = items.length
    ? items.map((item) => row(item, now, routineId)).join("")
    : '<p class="empty">No runs yet. A run shows here when the schedule fires or you press Run now.</p>';
  return `<div class="routine-history">
    <div class="routine-list" role="table" aria-label="Routine history">
      <div class="routine-row routine-history-row routine-head" role="row">
        <span role="columnheader">When</span><span role="columnheader">Started by</span>
        <span role="columnheader">Result</span><span role="columnheader">Attempt</span>
      </div>
      ${rows}
    </div>
    <dl class="routine-history-counts" aria-label="Last 30 days">
      <div><dt>Runs</dt><dd>${Number(c.runs) || 0}</dd></div>
      <div><dt>Succeeded</dt><dd>${Number(c.succeeded) || 0}</dd></div>
      <div><dt>Failed</dt><dd>${Number(c.failed) || 0}</dd></div>
      <div><dt>Result unknown</dt><dd>${Number(c.unknown) || 0}</dd></div>
      <div><dt>Skipped</dt><dd>${Number(c.skipped) || 0}</dd></div>
    </dl>
    <p class="modal-note">The last 30 days. A run whose result is unknown may have acted, so Hutch never tries it again by itself.</p>
  </div>`;
}
