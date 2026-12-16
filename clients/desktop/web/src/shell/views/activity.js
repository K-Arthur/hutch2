import { escapeHtml, stateMark } from "../util.js";
import { chatRow, emptyState, updateCard } from "../rows.js";
import { approvalCardHtml } from "../approval-view.js";

function headerControls(active, assistants, filterBot) {
  const options = [
    `<option value="all"${filterBot === "all" ? " selected" : ""}>All assistants</option>`,
    ...(assistants || []).map(
      (a) => `<option value="${escapeHtml(a.id)}"${filterBot === a.id ? " selected" : ""}>${escapeHtml(a.name)}</option>`,
    ),
  ].join("");
  return `<div class="activity-toolbar">
    <nav class="tabs" aria-label="Activity views">
      <a class="tab" href="#/activity?tab=updates"${active === "updates" ? ' aria-current="page"' : ""}>Updates</a>
      <a class="tab" href="#/activity?tab=tasks"${active === "tasks" ? ' aria-current="page"' : ""}>Tasks</a>
      <a class="tab" href="#/approvals">Approvals</a>
      <a class="tab" href="#/runs">Receipts</a>
    </nav>
    <select class="activity-filter" aria-label="Filter by assistant" data-activity-bot-filter>${options}</select>
  </div>`;
}

function renderGroup(group, approvals, notices) {
  if (group.state === "finished") {
    return `<details class="activity-group" data-state="finished">
      <summary class="group-head">${stateMark("finished", group.label)}<span>${group.count} finished</span></summary>
      ${group.chats.map((chat) => chatRow(chat, { variant: "activity" })).join("")}
    </details>`;
  }
  const rows = group.chats
    .map((chat) => {
      if (group.state === "needs-you") {
        const card = (approvals?.cards || []).find(
          (c) => c.state === "pending" && c.run_id === chat.id,
        );
        if (card) {
          return approvalCardHtml(card, notices?.[card.id]?.message || "", false, false);
        }
      }
      if (group.state === "failed") {
        return `<div class="activity-failed-row">
          ${chatRow(chat, { variant: "activity" })}
          <button class="row-action" type="button" data-activity-retry="${escapeHtml(chat.id)}" data-bot-id="${escapeHtml(chat.assistant_id || "default")}">Retry</button>
        </div>`;
      }
      return chatRow(chat, { variant: "activity" });
    })
    .join("");
  return `<section class="activity-group" data-state="${escapeHtml(group.state)}" aria-label="${escapeHtml(
    group.label,
  )}">
    <div class="group-head">${stateMark(group.state, group.label)}<span>${escapeHtml(
      group.label,
    )}</span><span class="group-count">${group.count}</span></div>
    ${rows}
  </section>`;
}

function tasksView(activity, approvals, notices, filterBot) {
  const groups = (activity.groups || [])
    .map((group) => ({
      ...group,
      chats:
        filterBot === "all"
          ? group.chats
          : group.chats.filter((c) => c.assistant_id === filterBot),
    }))
    .map((group) => ({ ...group, count: group.chats.length }))
    .filter((group) => group.count > 0);
  if (!groups.length) {
    return `<div class="activity-date">${escapeHtml(activity.date_label || "Today")}</div>
      <h1 class="activity-headline" tabindex="-1">All caught up</h1>
      ${emptyState("Nothing needs you", "New jobs appear here, sorted by state: needs you, running, failed and finished.")}`;
  }
  return `<div class="activity-date">${escapeHtml(activity.date_label || "Today")}</div>
    <h1 class="activity-headline" tabindex="-1">${escapeHtml(activity.headline || "Activity")}</h1>
    ${groups.map((g) => renderGroup(g, approvals, notices)).join("")}`;
}

function updatesView(activity) {
  const items = activity.updates || [];
  if (!items.length) {
    return emptyState("All caught up", "Nothing has happened since you last looked.");
  }
  const cards = items.map(updateCard);
  const divider = `<div class="updates-divider"><span>Since you last looked · ${escapeHtml(
    activity.since || "earlier",
  )}</span></div>`;
  return `<div class="activity-date">${escapeHtml(activity.date_label || "Today")}</div>
    <p class="activity-summary">${escapeHtml(activity.summary || "")}</p>
    <div class="updates-list">${cards[0] || ""}${divider}${cards.slice(1).join("")}</div>`;
}

export function renderActivity(activity, route, { assistants = [], approvals = null, notices = {}, filterBot = "all" } = {}) {
  const active = route.query.get("tab") === "updates" ? "updates" : "tasks";
  return `<div class="view-narrow" data-activity-view>
    ${headerControls(active, assistants, filterBot)}
    ${active === "updates" ? updatesView(activity) : tasksView(activity, approvals, notices, filterBot)}
  </div>`;
}
