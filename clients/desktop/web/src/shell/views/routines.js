import { escapeHtml as esc, icon } from "../util.js";
import { assistantFace, sectionTitle } from "../layout.js";
import { api } from "../state.js";

const DAY_MS = 86_400_000;
const RUNNING_WORDS = new Set(["Running", "Starting", "Retrying", "Queued"]);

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

function lastWord(item) {
  const last = item?.last_result;
  return last?.result || last?.run || "";
}

function isFailing(item) {
  return item?.last_result?.tone === "bad" || item?.last_result?.run === "Failed";
}

function isRunning(item) {
  return item?.source === "routine_file" && RUNNING_WORDS.has(item?.last_result?.run);
}

function isWaiting(item) {
  return item?.source === "routine_file" && (item?.waiting_for_you === true || item?.last_result?.run === "Waiting for you");
}

function isPaused(item) {
  return item?.enabled === false || item?.status === "Paused";
}

function nextCell(item, now) {
  if (item.source !== "routine_file") return "";
  if (!item.enabled) return "Paused";
  if (!item.can_change) return "When Hutch is running";
  if (isWaiting(item)) return item.last_result?.at ? `Waiting since ${nextRunWords(item.last_result.at, now).replace(/^Today /, "")}` : "Waits for you";
  return nextRunWords(item.next_fire_at, now) || "Not scheduled";
}

function resultWords(item, now) {
  const last = item.last_result;
  if (item.source !== "routine_file") return `<span class="routine-status">${esc(item.status || (item.enabled !== false ? "Active" : "Paused"))}</span>`;
  if (!last && item.can_change === false) return '<span class="routine-status">Shown when Hutch is running</span>';
  if (!last) return '<span class="routine-status">Not run yet</span>';
  const word = last.result || last.run;
  const when = last.at ? nextRunWords(last.at, now) : "";
  const retry = last.retry_at ? `retry ${nextRunWords(last.retry_at, now).replace(/^Today /, "at ")}` : "";
  const sub = [when, last.manual ? "run now" : "", last.detail || "", retry].filter(Boolean).join(" · ");
  const head = `<span class="routine-result-head"><span class="routine-dot" data-tone="${esc(last.tone)}"></span>${esc(word)}</span>`;
  const content = `<span class="routine-result">
      ${head}
      ${sub ? `<span class="routine-status">${esc(sub)}</span>` : ""}
    </span>`;
  if (item.can_change && item.last_firing_id && item.routine_id) {
    return `<button type="button" class="routine-result-link" data-open-routine-run="${esc(item.routine_id)}"
      data-firing="${esc(item.last_firing_id)}" aria-label="Open run of ${esc(item.name)}">${content}</button>`;
  }
  return content;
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
    ? `<span class="routine-failing-icon" data-tone="bad" role="img" aria-label="Last run failed">${icon("alert", "sm")}</span>`
    : "";
  const steps = item.source === "routine_file" && Number(item.steps_count) > 0
    ? ` · ${Number(item.steps_count)} ${Number(item.steps_count) === 1 ? "step" : "steps"}`
    : "";
  const runNow = item.source === "routine_file" && item.can_change
    ? `<hutch-button size="sm" kind="ghost" data-run-routine="${esc(item.id)}" aria-label="Run ${esc(item.name || item.title)} now">Run now</hutch-button>`
    : "";
  const when = item.when || item.schedule || "";
  return `<div class="routine-row" role="row" data-routine-id="${esc(item.id)}"
      data-on="${checked ? "true" : "false"}" data-failing="${isFailing(item) ? "true" : "false"}"
      data-running="${isRunning(item) ? "true" : "false"}" data-waiting="${isWaiting(item) ? "true" : "false"}"
      data-paused="${isPaused(item) ? "true" : "false"}">
    <span class="routine-who" role="cell">
      ${assistantFace(bot, "sm")}
      <span class="routine-main">
        <span class="routine-name">${nameCell(item)} ${failing}</span>
        <span class="routine-schedule">${esc(who)}${steps}${item.source === "routine_file" ? "" : ` · ${esc(item.schedule || item.cron || "")}`}</span>
        ${scopeNote}
      </span>
    </span>
    <span class="routine-when" role="cell">${item.source === "routine_file" || item.source === "trigger" ? esc(when) : ""}</span>
    <span class="routine-next" role="cell">${esc(nextCell(item, now))}</span>
    <span class="routine-last" role="cell">${resultWords(item, now)}</span>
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

function summaryLine(items, counts) {
  if (!items.length) return "";
  return `${items.length} routines: ${counts.on} on, ${counts.running} running, ${counts.failing} failing, ${counts.waiting} waiting for you, ${counts.paused} paused. Long names wrap; counts come from the store.`;
}

export function renderRoutines(list, assistants = [], now = new Date()) {
  const byId = Object.fromEntries((assistants || []).map((a) => [a.id, a]));
  const items = Array.isArray(list) ? list : [];
  const counts = {
    all: items.length,
    on: items.filter((item) => item.enabled !== false).length,
    running: items.filter(isRunning).length,
    failing: items.filter(isFailing).length,
    waiting: items.filter(isWaiting).length,
    paused: items.filter(isPaused).length,
  };
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone || "this computer's time zone";
  const readOnly = items.some((item) => item.can_change === false);
  const rows = items.length
    ? items.map((item) => routineRow(item, byId, now)).join("")
    : '<p class="empty">No routines yet. A routine runs an assistant on a schedule, when a webhook calls, or when you press Run now.</p>';

  return `<div class="routines-view" data-filter="all">
    <div class="assistant-list-head">
      <div>
        <h1 class="screen-heading">Work that runs on its own</h1>
        <p class="settings-section-copy">${esc(summaryLine(items, counts) || "A routine runs an assistant on a schedule, when a webhook calls, or when you press Run now.")}</p>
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
      ${filterChip("all", "All", counts.all, true)}
      ${filterChip("on", "On", counts.on, false)}
      ${filterChip("running", "Running", counts.running, false)}
      ${filterChip("failing", "Failing", counts.failing, false)}
      ${filterChip("waiting", "Waiting for you", counts.waiting, false)}
      ${filterChip("paused", "Paused", counts.paused, false)}
      <label class="routine-search"><span class="visually-hidden">Search routines</span>
        <input type="search" data-routine-search placeholder="Search routines" aria-label="Search routines"></label>
      <span class="routine-zone">Times in ${esc(zone)}</span>
    </div>
    ${sectionTitle(`Routines (${items.length})`)}
    <hutch-panel><div class="routine-list" role="table" aria-label="Routines">
      <div class="routine-row routine-head" role="row">
        <span role="columnheader">Routine</span><span role="columnheader">When</span>
        <span role="columnheader">Next run</span><span role="columnheader">Last result</span>
        <span role="columnheader">On</span>
      </div>
      ${rows}
    </div></hutch-panel>
    <p class="routine-hint">Times are in this computer's time zone when you edit them; the daemon fires with its own time zone database. Filters stack with AND; status words never truncate.</p>
  </div>`;
}

/** Opens the routine editor (Figma AI03 / AQ09): a new routine, or
 * `routineId`'s saved file read fresh from the daemon. */
export async function openNewRoutineModal(assistants = [], { onCreated, routineId = null } = {}) {
  const { openRoutineEditor } = await import("./routine-editor.js");
  const routine = routineId ? await api.routineGet(routineId) : null;
  openRoutineEditor({ routine, assistants, api, onSaved: onCreated });
}
