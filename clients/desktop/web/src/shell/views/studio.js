import { escapeHtml, icon } from "../util.js";
import { renderPostInspector } from "./studio-inspector.js";
import { renderStudioRail } from "./studio-rail.js";
import {
  PLATFORM_FILTERS,
  PLATFORM_SHORT,
  STATE_FILTERS,
  STATE_LABELS,
  STATE_TONES,
  activePlan,
  filterItems,
  selectedItem,
  titleOf,
} from "./studio-model.js";

const WEEK_DAYS = ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"];

function stateBadge(state) {
  return `<hutch-badge tone="${escapeHtml(STATE_TONES[state] || "neutral")}" label="${escapeHtml(STATE_LABELS[state] || state || "Idea")}"></hutch-badge>`;
}

function weekDays(weekOffset = 0) {
  const now = new Date();
  const utc = new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate() + weekOffset * 7));
  const todayKey = new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate())).toISOString().slice(0, 10);
  const shift = (utc.getUTCDay() + 6) % 7;
  const monday = new Date(utc.getTime() - shift * 86_400_000);
  const days = [];
  for (let i = 0; i < 7; i += 1) {
    const date = new Date(monday.getTime() + i * 86_400_000);
    const key = date.toISOString().slice(0, 10);
    days.push({ key, dow: WEEK_DAYS[i], date: String(date.getUTCDate()), today: key === todayKey });
  }
  const endIso = new Date(monday.getTime() + 6 * 86_400_000).toISOString().slice(5, 10);
  return { days, range: `${monday.toISOString().slice(5, 10)} – ${endIso}` };
}

function itemsByDay(items) {
  const map = new Map();
  for (const item of items) {
    const day = item?.scheduled_for ? String(item.scheduled_for).slice(0, 10) : "unscheduled";
    if (!map.has(day)) map.set(day, []);
    map.get(day).push(item);
  }
  return map;
}

function chipHtml(item, planId, selectedId) {
  const time = item.scheduled_for ? String(item.scheduled_for).slice(11, 16) : "—";
  return `<button type="button" class="studio-chip${item.item_id === selectedId ? " is-selected" : ""}" data-studio-select-item="${escapeHtml(item.item_id)}" data-plan-id="${escapeHtml(planId)}" title="${escapeHtml(titleOf(item))}">
    <span class="studio-chip-main">${escapeHtml(PLATFORM_SHORT[item.platform] || "•")} · ${escapeHtml(time)}</span>
    <span class="studio-chip-state" data-state="${escapeHtml(item.state || "idea")}">${escapeHtml(STATE_LABELS[item.state] || item.state || "Idea")}</span>
  </button>`;
}

function calendarHtml(plan, items, selectedId, weekOffset) {
  const { days, range } = weekDays(weekOffset);
  const grouped = itemsByDay(items);
  const cells = days
    .map((day) => {
      const dayItems = grouped.get(day.key) || [];
      const chips = dayItems.slice(0, 3).map((item) => chipHtml(item, plan.plan_id, selectedId)).join("");
      const more = dayItems.length > 3 ? `<span class="studio-day-more">+${dayItems.length - 3} more</span>` : "";
      const empty = dayItems.length ? "" : '<span class="studio-day-empty">No posts</span>';
      return `<div class="studio-day${day.today ? " is-today" : ""}" data-day="${escapeHtml(day.key)}">
        <span class="studio-day-dow">${escapeHtml(day.dow)}</span>
        <span class="studio-day-date">${escapeHtml(day.date)}</span>
        <div class="studio-day-posts">${chips}${more}${empty}</div>
      </div>`;
    })
    .join("");
  return `<section class="studio-week" aria-label="Content calendar week">
    <div class="studio-week-head">
      <div>
        <span class="studio-week-range">Week of ${escapeHtml(range)}</span>
        <span class="studio-week-tz">All times UTC · stored locally</span>
      </div>
      <div class="studio-week-nav">
        <button type="button" class="row-action" data-studio-week="-1" aria-label="Previous week">← Prev</button>
        <button type="button" class="row-action" data-studio-week="0">Today</button>
        <button type="button" class="row-action" data-studio-week="1" aria-label="Next week">Next →</button>
      </div>
    </div>
    <div class="studio-day-grid">${cells}</div>
  </section>`;
}

function queueTableHtml(plan, items, selectedId) {
  const sorted = items.slice().sort((a, b) => String(a.scheduled_for || "9999").localeCompare(String(b.scheduled_for || "9999")));
  const rows = sorted
    .map(
      (item) => `<button type="button" class="studio-queue-row${item.item_id === selectedId ? " is-selected" : ""}" data-studio-select-item="${escapeHtml(item.item_id)}" data-plan-id="${escapeHtml(plan.plan_id)}">
        <span class="studio-queue-top">
          <span class="studio-mono">${escapeHtml(PLATFORM_SHORT[item.platform] || "•")} · ${escapeHtml(item.platform)} · ${escapeHtml(item.scheduled_for || "unscheduled")}</span>
          ${stateBadge(item.state)}
        </span>
        <span class="studio-queue-title">${escapeHtml(titleOf(item))}</span>
      </button>`,
    )
    .join("");
  return `<section class="studio-panel" aria-label="Social queue list">
    <span class="studio-overline">CONTENT QUEUE (${sorted.length})</span>
    <div class="studio-queue-table">${rows || '<p class="studio-note">No posts match these filters.</p>'}</div>
  </section>`;
}

function chipsHtml(list, current, attr, label) {
  const chips = list
    .map(
      (f) =>
        `<button type="button" class="chip" ${attr}="${f.id}" aria-pressed="${current === f.id}">${f.label}</button>`,
    )
    .join("");
  return `<div class="chip-row" role="group" aria-label="${label}">${chips}</div>`;
}

function filterBarHtml(ui) {
  return `<div class="studio-filter-bar">
    ${chipsHtml(STATE_FILTERS, ui.stateFilter || "all", "data-studio-state-filter", "Post state filters")}
    <div class="studio-platform-filter">
      <span class="studio-overline">PLATFORM</span>
      ${chipsHtml(PLATFORM_FILTERS, ui.platformFilter || "all", "data-studio-platform-chip", "Platform filters")}
    </div>
  </div>`;
}

function headerHtml(overview, plan, ui) {
  const plans = overview?.plans || [];
  const viewMode = ui.viewMode || "calendar";
  const items = plan?.items || [];
  const pending = items.filter((i) => ["scheduled", "review"].includes(i.state) && i.approval?.state !== "approved").length;
  const select = plans.length > 1
    ? `<label class="studio-plan-select">${icon("calendar", "sm")}<select data-studio-plan aria-label="Active content plan">${plans.map((p) => `<option value="${escapeHtml(p.plan_id)}"${p.plan_id === plan?.plan_id ? " selected" : ""}>${escapeHtml(p.campaign?.name || p.plan_id)}</option>`).join("")}</select></label>`
    : "";
  const subtitle = plan
    ? `${plan.campaign?.name || "Plan"} · ${items.length} post${items.length === 1 ? "" : "s"} · ${pending} need${pending === 1 ? "s" : ""} approval · Routines dispatches approved slots`
    : "Create a plan or run a workflow to start a content calendar.";
  return `<div class="studio-head">
    <div>
      <h1 class="screen-heading" tabindex="-1">Content calendar &amp; social queue</h1>
      <p class="studio-subtitle">${escapeHtml(subtitle)}</p>
    </div>
    <div class="studio-head-actions">
      ${select}
      <div class="studio-tabs" role="tablist" aria-label="Calendar or queue view">
        <button type="button" class="studio-tab${viewMode === "calendar" ? " is-current" : ""}" data-studio-view-mode="calendar" role="tab" aria-selected="${viewMode === "calendar"}">Calendar</button>
        <button type="button" class="studio-tab${viewMode === "queue" ? " is-current" : ""}" data-studio-view-mode="queue" role="tab" aria-selected="${viewMode === "queue"}">Queue</button>
      </div>
      <div class="studio-tabs" role="tablist" aria-label="Routines and content calendar">
        <a class="studio-tab" role="tab" aria-selected="false" href="#/routines">Routines</a>
        <a class="studio-tab is-current" role="tab" aria-selected="true" href="#/studio">Content calendar</a>
      </div>
      <hutch-button kind="secondary" size="sm" data-studio-action="workflow-run">Run workflow</hutch-button>
      <hutch-button kind="primary" size="sm" data-studio-action="new-post">New post</hutch-button>
    </div>
  </div>`;
}

export function renderStudio(overview, ui = {}, extras = {}) {
  const plan = activePlan(overview, ui);
  const filtered = plan ? filterItems(plan.items || [], ui) : [];
  const selected = selectedItem(overview, ui);
  const selectedId = selected?.item_id || "";
  const board = ui.viewMode === "queue" ? queueTableHtml(plan, filtered, selectedId) : plan ? calendarHtml(plan, filtered, selectedId, Number(ui.weekOffset || 0)) : "";
  const mainBody = plan
    ? `${board}${renderPostInspector(plan, selected, extras.preflight)}`
    : `<section class="studio-panel studio-empty-plan"><span class="studio-overline">CREATOR STUDIO</span><h2 class="studio-panel-title">No content plan yet</h2><p class="studio-note">Run the built-in launch workflow to create a plan, derive multi-platform variants, validate them and schedule review-ready drafts.</p><hutch-button kind="primary" size="sm" data-studio-action="workflow-run">Run workflow</hutch-button></section>`;
  return `<div class="studio-view" data-studio-view data-plan-id="${escapeHtml(plan?.plan_id || "")}">
    ${headerHtml(overview, plan, ui)}
    <p class="studio-notice" data-studio-notice role="status"></p>
    ${plan ? filterBarHtml(ui) : ""}
    <div class="studio-grid">
      <div class="studio-main-col">${mainBody}</div>
      <aside class="studio-rail" aria-label="Creator Studio controls">${renderStudioRail(plan, filtered, selectedId, extras.settings)}</aside>
    </div>
  </div>`;
}
