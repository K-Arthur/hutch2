// The routine editor's rendered form and summary rail (Figma AI03 + AQ09).
import { escapeHtml as esc } from "../util.js";
import {
  renderLimitsFields, renderResultsGoTo, renderSteps, renderWhatHappens,
} from "./routine-steps.js";

const WEEKDAY_NAMES = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const WHEN = [
  ["schedule", "On a schedule"],
  ["every", "Every"],
  ["once", "Once"],
  ["manual", "Only when you run it"],
];
const PRESETS = [
  ["daily", "Every day"],
  ["weekdays", "Weekdays"],
  ["weekly", "Weekly"],
  ["custom", "Custom cron"],
];

/** The next times, in the routine's own time zone ("Tue 29 Dec 09:00 MST"). */
export function nextTimesWords(times, timezone) {
  return (times || []).slice(0, 3).map((iso) => {
    const at = new Date(iso);
    if (Number.isNaN(at.getTime())) return String(iso);
    try {
      return at.toLocaleString("en-GB", { timeZone: timezone || undefined, weekday: "short", day: "numeric",
        month: "short", hour: "2-digit", minute: "2-digit", hour12: false, timeZoneName: "short" }).replace(/,/g, "");
    } catch {
      return at.toISOString();
    }
  });
}

function chips(name, options, current) {
  return options.map(([value, label]) => `<button type="button" class="routine-filter" data-edit-${name}="${value}"
    aria-pressed="${value === current ? "true" : "false"}">${esc(label)}</button>`).join("");
}

function whenBody(f) {
  if (f.when === "manual") return '<p class="modal-note">It runs only when you press Run now or a trigger fires.</p>';
  if (f.when === "once") {
    return `<label class="modal-field"><span>On</span><input type="datetime-local" name="once_at" value="${esc(f.once_at)}"></label>`;
  }
  if (f.when === "every") {
    const units = ["minutes", "hours", "days"].map((u) => `<option value="${u}"${u === f.every_unit ? " selected" : ""}>${u}</option>`).join("");
    return `<div class="routine-edit-pair"><label class="modal-field"><span>Every</span>
      <input type="number" min="1" step="1" name="every_count" value="${esc(f.every_count)}"></label>
      <label class="modal-field"><span>Unit</span><select name="every_unit">${units}</select></label></div>`;
  }
  return scheduleBody(f);
}

function scheduleBody(f) {
  const days = WEEKDAY_NAMES.map((day, i) => `<option value="${i}"${String(i) === String(f.weekday) ? " selected" : ""}>${day}</option>`).join("");
  const custom = f.preset === "custom";
  return `<div class="routine-filters" role="group" aria-label="Schedule">${chips("preset", PRESETS, f.preset)}</div>
    <div class="routine-edit-pair">
      ${custom
        ? `<label class="modal-field"><span>Cron (minute hour day month weekday)</span><input type="text" name="cron" value="${esc(f.cron)}"></label>`
        : `<label class="modal-field"><span>At</span><input type="time" name="time" value="${esc(f.time)}"></label>`}
      ${f.preset === "weekly" && !custom ? `<label class="modal-field"><span>On</span><select name="weekday">${days}</select></label>` : ""}
      <label class="modal-field"><span>Time zone</span><input type="text" name="timezone" value="${esc(f.timezone)}" spellcheck="false"></label>
    </div>`;
}

function triggersBody(f) {
  return `<div class="routine-edit-pair">
    <label class="modal-field"><span>Also run when a webhook calls</span>
      <input type="text" name="webhook_path" value="${esc(f.webhook_path || "")}" placeholder="/build" spellcheck="false"></label>
    <label class="modal-field"><span>Also run when this watcher sees a change</span>
      <input type="text" name="watcher_source" value="${esc(f.watcher_source || "")}" placeholder="inbox" spellcheck="false"></label>
  </div>
  <p class="modal-note">A webhook needs a token from the routine's hook panel before callers can fire it. Watcher sources come from the local watcher config.</p>`;
}

export function previewHtml(preview) {
  if (preview.note) return `<p class="modal-note">${esc(preview.note)}</p>`;
  return preview.error
    ? `<p class="modal-error">${esc(preview.error)}</p>`
    : `<pre class="routine-next-runs">NEXT THREE RUNS\n${esc(preview.lines.join("\n") || "—")}</pre>`;
}

function fixCard(problems) {
  if (!problems.length) return "";
  const first = problems[0];
  const go = first.step != null
    ? `<hutch-button size="sm" kind="secondary" data-go-step="${first.step}">${first.code === "condition_needs_page" ? "Go to condition" : "Go to step"}</hutch-button>`
    : "";
  return `<hutch-panel class="routine-fix-card" data-fix-card><span slot="header" class="rail-title">Fix one thing first</span>
    <p class="rail-copy">${esc(first.message)}</p>${go}</hutch-panel>`;
}

export function renderEditor(f, assistants, preview = { lines: [], error: "" }, problems = []) {
  const agents = (assistants || []).map((a) => `<option value="${esc(a.id)}"${a.id === f.agent ? " selected" : ""}>${esc(a.name || a.id)}</option>`).join("");
  const agentName = (assistants || []).find((a) => a.id === f.agent)?.name || f.agent || "the agent";
  const next = `<div data-routine-preview aria-live="polite">${previewHtml(preview)}</div>`;
  return `<div class="modal-card modal-card--wide routine-editor-card" role="dialog" aria-modal="true" aria-label="${f.routine_id ? "Edit routine" : "New routine"}">
    <div class="modal-head"><h2 class="modal-title">${esc(f.routine_id ? f.name || "Routine" : "New routine")}</h2>
      ${f.routine_id ? `<div class="studio-tabs" role="tablist" aria-label="Routine">
        <button type="button" class="studio-tab is-current" role="tab" aria-selected="true" data-routine-tab="edit">Edit</button>
        <button type="button" class="studio-tab" role="tab" aria-selected="false" data-routine-tab="history">History</button>
      </div>` : ""}
      <span class="routine-status">${f.enabled ? "On" : "Draft · not on"}</span>
      ${problems.length ? `<span class="routine-flag" data-tone="bad">1 thing to fix</span>` : ""}
      <button type="button" class="modal-close" data-close-modal aria-label="Close">×</button></div>
    <form class="modal-body routine-editor-body" data-routine-editor novalidate>
      <section class="routine-editor-main">
        <h3 class="section-heading">Who</h3>
        <div class="routine-edit-pair">
          <label class="modal-field"><span>Name</span><input type="text" name="name" required value="${esc(f.name)}"></label>
          <label class="modal-field"><span>Agent</span><select name="agent">${agents}</select></label>
        </div>
        ${renderSteps(f, agentName, problems)}
        <h3 class="section-heading">When</h3>
        <div class="routine-filters" role="group" aria-label="When">${chips("when", WHEN, f.when)}</div>
        ${whenBody(f)}
        ${f.when === "manual" ? "" : next}
        ${triggersBody(f)}
        <label class="routine-edit-toggle"><input type="checkbox" name="stagger"${f.stagger ? " checked" : ""}>
          <span><strong>Start within 5 minutes</strong><br>Spreads runs so they don't all start at once. Off means exactly on time.</span></label>
        <h3 class="section-heading">Execution limits</h3>
        ${renderLimitsFields(f)}
        <p class="modal-note">Turning a routine on is yours to do. An agent can draft one in chat, but only you turn it on. A step that may have acted is never tried again by itself.</p>
        <p class="modal-error" data-routine-error hidden></p>
      </section>
      <aside class="routine-editor-rail" aria-label="Routine summary">
        ${fixCard(problems)}
        <hutch-panel><span slot="header" class="rail-title">What happens</span>${renderWhatHappens(f)}</hutch-panel>
        <hutch-panel><span slot="header" class="rail-title">Results go to</span>${renderResultsGoTo(f)}</hutch-panel>
        <hutch-panel><span slot="header" class="rail-title">Cost so far</span>
          <p class="rail-copy">Recorded on each run. Open History to see a run's cost.</p></hutch-panel>
        <hutch-panel><span slot="header" class="rail-title">Never retried</span>
          <p class="rail-copy">A run that may have clicked, sent or submitted ends as Result unknown and is not tried again by itself.</p></hutch-panel>
      </aside>
      <div class="modal-foot routine-editor-foot">
        <hutch-button size="sm" kind="ghost" data-close-modal>Cancel</hutch-button>
        <hutch-button size="sm" kind="secondary" data-save-routine>Save</hutch-button>
        ${f.enabled ? "" : '<hutch-button size="sm" kind="primary" data-turn-on-routine>Turn on</hutch-button>'}
      </div>
    </form>
  </div>`;
}

