import { escapeHtml as esc } from "../util.js";
import { assistantFace, sectionTitle } from "../layout.js";
import { api } from "../state.js";

function routineRow(item, byId) {
  const bot = byId[item.assistant_id] || {
    name: item.assistant_name || item.assistant_id || "Hutch",
    resident: item.resident || "capsule",
  };
  const checked = item.enabled !== false;
  const shared = item.toggle_scope === "assistant";
  const who = bot.name || item.assistant_name || "this assistant";
  const toggleTitle = shared
    ? `${checked ? "Pause" : "Resume"} ${who}: its schedule and triggers ${checked ? "stop" : "start"} together`
    : (checked ? "Pause routine" : "Resume routine");
  const scopeNote = shared
    ? `<span class="routine-scope">Pauses everything ${esc(who)} does on its own</span>`
    : "";
  return `<div class="routine-row" data-routine-id="${esc(item.id)}">
    ${assistantFace(bot, "sm")}
    <span class="routine-main">
      <span class="routine-name">${esc(item.name || item.title)}</span>
      <span class="routine-schedule">${esc(item.schedule || item.cron || "")}</span>
      ${scopeNote}
    </span>
    <span class="routine-status">${esc(item.status || (checked ? "Active" : "Paused"))}</span>
    <button type="button" class="toggle" role="switch" aria-checked="${checked ? "true" : "false"}"
      title="${esc(toggleTitle)}" data-toggle-routine="${esc(item.id)}"
      data-enabled="${checked ? "true" : "false"}"></button>
  </div>`;
}

export function renderRoutines(list, assistants = []) {
  const byId = Object.fromEntries((assistants || []).map((a) => [a.id, a]));
  const items = Array.isArray(list) ? list : [];
  const rows = items.length
    ? items.map((item) => routineRow(item, byId)).join("")
    : '<p class="empty">No scheduled routines yet. Create one to run an assistant on a schedule.</p>';

  return `<div class="routines-view">
    <div class="assistant-list-head">
      <div>
        <h1 class="screen-heading">Routines</h1>
        <p class="settings-section-copy">Recurring schedules and triggers run in the background by your assistants.</p>
      </div>
      <div class="studio-head-actions">
        <div class="studio-tabs" role="tablist" aria-label="Routines and content calendar">
          <a class="studio-tab is-current" role="tab" aria-selected="true" href="#/routines">Routines</a>
          <a class="studio-tab" role="tab" aria-selected="false" href="#/studio">Content calendar</a>
        </div>
        <hutch-button size="sm" variant="primary" data-action="open-new-routine">+ New routine</hutch-button>
      </div>
    </div>
    ${sectionTitle(`Scheduled (${items.length})`)}
    <hutch-panel><div class="routine-list">${rows}</div></hutch-panel>
  </div>`;
}

const CRON_PRESETS = [
  { label: "Weekdays 9:00 AM", cron: "0 9 * * 1-5" },
  { label: "Every morning 8:00 AM", cron: "0 8 * * *" },
  { label: "Monday 8:30 AM", cron: "30 8 * * 1" },
  { label: "Hourly", cron: "0 * * * *" },
];

export function openNewRoutineModal(assistants = [], { onCreated }) {
  document.getElementById("routine-modal-host")?.remove();
  const host = document.createElement("div");
  host.id = "routine-modal-host";
  host.className = "modal-backdrop";
  const bots = Array.isArray(assistants) && assistants.length ? assistants : [{ id: "default", name: "Hutch" }];
  const botOpts = bots.map((b) => `<option value="${esc(b.id)}">${esc(b.name)}</option>`).join("");
  const presetBtns = CRON_PRESETS.map((p) => `<button type="button" class="modal-chip-btn" data-preset-cron="${esc(p.cron)}" data-preset-label="${esc(p.label)}">${esc(p.label)}</button>`).join("");

  host.innerHTML = `<div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-label="New routine">
    <div class="modal-head">
      <h2 class="modal-title">New routine</h2>
      <button type="button" class="modal-close" data-close-modal aria-label="Close">×</button>
    </div>
    <form class="modal-body" data-routine-form>
      <label class="modal-field"><span>Routine name</span>
        <input type="text" name="name" required placeholder="e.g. Morning inbox digest">
      </label>
      <label class="modal-field"><span>Assistant</span>
        <select name="assistant_id">${botOpts}</select>
      </label>
      <div class="modal-field">
        <span>Schedule presets</span>
        <div class="modal-chip-row">${presetBtns}</div>
      </div>
      <p class="modal-note">Times use this computer's timezone.</p>
      <label class="modal-field"><span>Cron schedule (5 fields)</span>
        <input type="text" name="cron" value="0 9 * * 1-5" required placeholder="0 9 * * 1-5">
      </label>
      <label class="modal-field"><span>Human label (optional)</span>
        <input type="text" name="schedule" value="Weekdays 9:00 AM" placeholder="Weekdays 9:00 AM">
      </label>
      <label class="modal-field"><span>What to do</span>
        <textarea name="prompt" rows="3" placeholder="Check for urgent updates and post a summary to Activity"></textarea>
      </label>
      <p class="modal-error" data-routine-error hidden></p>
      <div class="modal-foot">
        <hutch-button size="sm" variant="ghost" data-close-modal>Cancel</hutch-button>
        <hutch-button size="sm" variant="primary" data-submit-routine>Create routine</hutch-button>
      </div>
    </form>
  </div>`;

  document.body.appendChild(host);
  host.addEventListener("keydown", (event) => {
    if (event.key === "Escape") { event.preventDefault(); host.remove(); }
  });
  const form = host.querySelector("[data-routine-form]");
  const errEl = host.querySelector("[data-routine-error]");

  host.addEventListener("click", async (e) => {
    if (e.target === host || e.target.closest("[data-close-modal]")) { host.remove(); return; }
    const preset = e.target.closest("[data-preset-cron]");
    if (preset) {
      form.elements.cron.value = preset.dataset.presetCron;
      form.elements.schedule.value = preset.dataset.presetLabel;
      return;
    }
    if (e.target.closest("[data-submit-routine]")) {
      const fd = new FormData(form);
      try {
        const timezone = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
        const created = await api.routineCreate({
          name: String(fd.get("name") || "").trim(),
          assistant_id: String(fd.get("assistant_id") || "default"),
          cron: String(fd.get("cron") || "").trim(),
          schedule: String(fd.get("schedule") || "").trim(),
          timezone,
          prompt: String(fd.get("prompt") || "").trim(),
        });
        host.remove();
        onCreated?.(created);
      } catch (err) {
        errEl.hidden = false;
        errEl.textContent = err?.message || String(err);
      }
    }
  });
}
