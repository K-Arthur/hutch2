import { escapeHtml, stateMark } from "../util.js";
import { chatRow, emptyState, updateCard } from "../rows.js";

function tabs(active) {
  return `<nav class="tabs" aria-label="Activity views">
    <a class="tab" href="#/activity?tab=updates"${active === "updates" ? ' aria-current="page"' : ""}>Updates</a>
    <a class="tab" href="#/activity?tab=tasks"${active === "tasks" ? ' aria-current="page"' : ""}>Tasks</a>
    <a class="tab" href="#/runs">Receipts</a>
  </nav>`;
}

function tasks(activity) {
  if (!activity.groups?.length) {
    return emptyState("Nothing needs you", "New jobs appear here, sorted by state: needs you, running, failed and finished.");
  }
  const groups = activity.groups
    .map(
      (group) => `<section class="activity-group" data-state="${escapeHtml(group.state)}" aria-label="${escapeHtml(
        group.label,
      )}">
        <div class="group-head">${stateMark(group.state, group.label)}<span>${escapeHtml(
          group.label,
        )}</span><span class="group-count">${group.count}</span></div>
        ${group.chats.map((chat) => chatRow(chat, { variant: "activity" })).join("")}
      </section>`,
    )
    .join("");
  return `<div class="activity-date">${escapeHtml(activity.date_label)}</div>
    <h1 class="activity-headline" tabindex="-1">${escapeHtml(activity.headline)}</h1>
    ${groups}`;
}

function updates(activity) {
  const items = activity.updates || [];
  if (!items.length) {
    return emptyState("All caught up", "Nothing has happened since you last looked.");
  }
  const cards = items.map(updateCard);
  const divider = `<div class="updates-divider"><span>Since you last looked · ${escapeHtml(
    activity.since || "",
  )}</span></div>`;
  return `<div class="activity-date">${escapeHtml(activity.date_label)}</div>
    <p class="activity-summary">${escapeHtml(activity.summary)}</p>
    <div class="updates-list">${cards[0] || ""}${divider}${cards.slice(1).join("")}</div>`;
}

export function renderActivity(activity, route) {
  const active = route.query.get("tab") === "updates" ? "updates" : "tasks";
  return `<div class="view-narrow">${tabs(active)}${active === "updates" ? updates(activity) : tasks(activity)}</div>`;
}
