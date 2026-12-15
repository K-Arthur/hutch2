import { escapeHtml } from "../util.js";
import { presenceAvatar } from "../presence.js";
import { emptyState, pageHeader } from "../rows.js";

function routineRow(routine, assistant) {
  const name = assistant?.name || routine.assistant_id;
  const resident = assistant?.resident || "capsule";
  const status = routine.last || routine.next || "";
  return `<div class="routine-row">
    ${presenceAvatar(routine.assistant_id, resident, "md", true, name)}
    <div class="routine-main">
      <span class="routine-name">${escapeHtml(routine.name)}</span>
      <span class="routine-schedule">${escapeHtml(name)} · ${escapeHtml(routine.schedule)}</span>
    </div>
    <span class="routine-status">${escapeHtml(status)}</span>
    <span class="toggle" role="switch" aria-checked="${routine.enabled ? "true" : "false"}" aria-disabled="true" title="Routine editing arrives with S1.12" aria-label="${escapeHtml(
      `${routine.name} ${routine.enabled ? "on" : "paused"}, editing arrives with S1.12`,
    )}"></span>
  </div>`;
}

export function renderRoutines(routines, assistants) {
  const header = pageHeader(
    "Work that runs on a schedule",
    "Each run shows up in Activity. Anything that needs your yes waits in Feed, the same as work you asked for.",
  );
  if (!routines?.length) {
    return `<div class="view-narrow">${header}${emptyState(
      "No routines yet",
      "Ask Hutch in a chat for something on a schedule and it will appear here.",
    )}</div>`;
  }
  const rows = routines
    .map((routine) => routineRow(routine, assistants.find((item) => item.id === routine.assistant_id)))
    .join("");
  return `<div class="view-narrow">${header}<hutch-panel flush><div class="routine-list">${rows}</div></hutch-panel>
    <p class="view-note">You can also ask in chat, for example \"every Friday at 4, summarise new grant calls\". Hutch sets the routine up and shows it here.</p>
  </div>`;
}
