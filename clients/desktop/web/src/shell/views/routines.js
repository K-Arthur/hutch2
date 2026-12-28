import { escapeHtml as esc } from "../util.js";
import { assistantFace, sectionTitle } from "../layout.js";
import { api } from "../state.js";

const DAY_MS = 86_400_000;

/** A next-run time in this computer's time zone, as the design reads it:
 * "Today 08:00", "Tomorrow 08:00", or "Fri 1 Jan 16:00". */
export function nextRunWords(iso, now = new Date()) {
  const at = new Date(iso);
  if (!iso || Number.isNaN(at.getTime())) return "";
  const time = at.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit", hour12: false });
  const startOf = (d) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((startOf(at) - startOf(now)) / DAY_MS);
  if (days === 0) return `Today ${time}`;
  if (days === 1) return `Tomorrow ${time}`;
  const day = at.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" });
  return `${day} ${time}`;
}

function isFailing(item) {
  return item?.last_result?.tone === "bad";
}

function nextCell(item, now) {
  if (item.source !== "routine_file") return "";
  if (!item.enabled) return "Paused";
  if (!item.can_change) return "When Hutch is running";
  return nextRunWords(item.next_fire_at, now) || "Not scheduled";
}

function resultCell(item, now) {
  const last = item.last_result;
  if (item.source !== "routine_file") return `<span class="routine-status">${esc(item.status || (item.enabled !== false ? "Active" : "Paused"))}</span>`;
  if (!last && item.can_change === false) return '<span class="routine-status">Shown when Hutch is running</span>';
  if (!last) return '<span class="routine-status">Not run yet</span>';
  const result = last.result ? ` <span class="routine-dot" data-tone="${last.result === "Succeeded" ? "ok" : "warn"}"></span>${esc(last.result)}` : "";
  const when = last.at ? nextRunWords(last.at, now) : "";
  const retry = last.retry_at ? `retry ${nextRunWords(last.retry_at, now).replace(/^Today /, "at ")}` : "";
  const sub = [when, last.manual ? "run now" : "", last.detail || "", retry].filter(Boolean).join(" · ");
  return `<span class="routine-result">
      <span class="routine-result-head"><span class="routine-dot" data-tone="${esc(last.tone)}"></span>${esc(last.run)}${result}</span>
      <span class="routine-status">${esc(sub)}</span>
    </span>`;
}

function toggleCell(item, who, shared, checked) {
  if (item.can_change === false) {
    return '<span class="routine-status">Read only</span>';
  }
  const toggleTitle = shared
    ? `${checked ? "Pause" : "Resume"} ${who}: its schedule and triggers ${checked ? "stop" : "start"} together`
    : (checked ? "Pause routine" : "Resume routine");
  return `<button type="button" class="toggle" role="switch" aria-checked="${checked ? "true" : "false"}"
      title="${esc(toggleTitle)}" aria-label="${esc(toggleTitle)}" data-toggle-routine="${esc(item.id)}"
      data-enabled="${checked ? "true" : "false"}"></button>`;
}

function routineRow(item, byId, now) {
  const bot = byId[item.assistant_id] || {
    name: item.assistant_name || item.assistant_id || "Hutch",
    resident: item.resident || "capsule",
  };
  const checked = item.enabled !== false;
  const shared = item.toggle_scope === "assistant";
  const who = bot.name || item.assistant_name || "this assistant";
  const scopeNote = shared
    ? `<span class="routine-scope">Pauses everything ${esc(who)} does on its own</span>`
    : "";
  const failing = isFailing(item)
    ? '<span class="routine-flag" data-tone="bad">Last run failed</span>'
    : "";
  const runNow = item.source === "routine_file" && item.can_change
    ? `<hutch-button size="sm" kind="ghost" data-run-routine="${esc(item.id)}" aria-label="Run ${esc(item.name || item.title)} now">Run now</hutch-button>`
    : "";
  return `<div class="routine-row" role="row" data-routine-id="${esc(item.id)}"
      data-on="${checked ? "true" : "false"}" data-failing="${isFailing(item) ? "true" : "false"}">
    <span class="routine-who" role="cell">
      ${assistantFace(bot, "sm")}
      <span class="routine-main">
        <span class="routine-name">${nameCell(item)} ${failing}</span>
        <span class="routine-schedule">${esc(who)}${item.source === "routine_file" ? "" : ` · ${esc(item.schedule || item.cron || "")}`}</span>
        ${scopeNote}
      </span>
    </span>
    <span class="routine-when" role="cell">${item.source === "routine_file" ? esc(item.schedule || "") : ""}</span>
    <span class="routine-next" role="cell">${esc(nextCell(item, now))}</span>
    <span class="routine-last" role="cell">${resultCell(item, now)}</span>
    <span class="routine-on" role="cell">${runNow}${toggleCell(item, who, shared, checked)}</span>
  </div>`;
}

function nameCell(item) {
  if (item.source === "routine_file" && item.can_change) {
    return `<button type="button" class="routine-edit-link" data-edit-routine="${esc(item.routine_id)}" aria-label="Edit ${esc(item.name)}">${esc(item.name)}</button>`;
  }
  if (item.source === "trigger" && item.hook_path) {
    return `<button type="button" class="routine-edit-link" data-webhook-bot="${esc(item.assistant_id)}" data-webhook-path="${esc(item.hook_path)}" data-webhook-name="${esc(item.assistant_name)}" aria-label="Webhook trigger of ${esc(item.assistant_name)}">${esc(item.name || item.title)}</button>`;
  }
  return esc(item.name || item.title);
}

function filterChip(id, label, count, current) {
  return `<button type="button" class="routine-filter" data-routine-filter="${id}"
    aria-pressed="${current ? "true" : "false"}">${esc(label)} <span class="routine-filter-count">${count}</span></button>`;
}

export function renderRoutines(list, assistants = [], now = new Date()) {
  const byId = Object.fromEntries((assistants || []).map((a) => [a.id, a]));
  const items = Array.isArray(list) ? list : [];
  const on = items.filter((item) => item.enabled !== false).length;
  const failing = items.filter(isFailing).length;
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone || "this computer's time zone";
  const readOnly = items.some((item) => item.can_change === false);
  const rows = items.length
    ? items.map((item) => routineRow(item, byId, now)).join("")
    : '<p class="empty">No routines yet. A routine runs an assistant on a schedule, when a webhook calls, or when you press Run now.</p>';

  return `<div class="routines-view" data-filter="all">
    <div class="assistant-list-head">
      <div>
        <h1 class="screen-heading">Routines</h1>
        <p class="settings-section-copy">Work that runs by itself: on a schedule, or when something arrives. Anything that needs your yes waits in Approvals, the same as work you asked for.</p>
      </div>
      <div class="studio-head-actions">
        <div class="studio-tabs" role="tablist" aria-label="Routines and content calendar">
          <a class="studio-tab is-current" role="tab" aria-selected="true" href="#/routines">Routines</a>
          <a class="studio-tab" role="tab" aria-selected="false" href="#/studio">Content calendar</a>
        </div>
        <hutch-button size="sm" variant="primary" data-action="open-new-routine">+ New routine</hutch-button>
      </div>
    </div>
    ${readOnly ? '<p class="routine-notice" role="status">Hutch is not running. You can read your routines, but nothing can change until it starts again; routines catch up as their missed-run setting says.</p>' : ""}
    <div class="routine-filters" role="group" aria-label="Show routines">
      ${filterChip("all", "All", items.length, true)}
      ${filterChip("on", "On", on, false)}
      ${filterChip("failing", "Failing", failing, false)}
      ${filterChip("paused", "Paused", items.length - on, false)}
      <span class="routine-zone">Times in ${esc(zone)}</span>
    </div>
    ${sectionTitle(`Scheduled (${items.length})`)}
    <hutch-panel><div class="routine-list" role="table" aria-label="Routines">
      <div class="routine-row routine-head" role="row">
        <span role="columnheader">Routine</span><span role="columnheader">When</span>
        <span role="columnheader">Next run</span><span role="columnheader">Last result</span>
        <span role="columnheader">On</span>
      </div>
      ${rows}
    </div></hutch-panel>
    <p class="routine-hint">You can also ask in chat, for example “every weekday at 9, check my order page”. The agent drafts the routine, and you review it here and turn it on.</p>
  </div>`;
}

/** Opens the routine editor (Figma AI03): a new routine, or `routineId`'s
 * saved file read fresh from the daemon. */
export async function openNewRoutineModal(assistants = [], { onCreated, routineId = null } = {}) {
  const { openRoutineEditor } = await import("./routine-editor.js");
  const routine = routineId ? await api.routineGet(routineId) : null;
  openRoutineEditor({ routine, assistants, api, onSaved: onCreated });
}
