// The routine editor (Figma AI03): who does it, what to do, and when, with
// the next three times from the daemon. New routines are saved off; turning
// one on is the person's own step. The daemon checks every field.
import { escapeHtml as esc } from "../util.js";

const UNIT_SECONDS = { minutes: 60, hours: 3600, days: 86400 };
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

export function localZone() {
  return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
}

/** The editor's fields from a saved routine file, or defaults for a new one. */
export function fieldsFrom(routine, agent = "") {
  const schedule = routine?.schedule || { kind: "cron", expression: "0 9 * * 1-5", timezone: localZone() };
  const fields = {
    routine_id: routine?.id || "",
    name: routine?.name || "",
    agent: routine?.agent || agent,
    instruction: routine?.steps?.[0]?.instruction || "",
    stagger: (routine?.stagger_seconds ?? 0) > 0,
    enabled: routine?.enabled === true,
    when: "schedule", preset: "weekdays", time: "09:00", weekday: "1",
    cron: "", timezone: schedule.timezone || localZone(),
    every_count: "15", every_unit: "minutes", once_at: "",
  };
  return { ...fields, ...whenFields(schedule) };
}

function whenFields(schedule) {
  if (schedule.kind === "manual") return { when: "manual" };
  if (schedule.kind === "at") return { when: "once", once_at: localInput(schedule.at) };
  if (schedule.kind === "every") {
    const seconds = Number(schedule.seconds) || 0;
    const unit = ["days", "hours", "minutes"].find((u) => seconds && seconds % UNIT_SECONDS[u] === 0) || "minutes";
    return { when: "every", every_unit: unit, every_count: String(Math.max(1, Math.round(seconds / UNIT_SECONDS[unit]))) };
  }
  return cronFields(schedule.expression || "");
}

function cronFields(expression) {
  const parts = expression.trim().split(/\s+/);
  const [minute, hour, dom, month, weekday] = parts;
  const plain = parts.length === 5 && /^\d+$/.test(minute) && /^\d+$/.test(hour) && dom === "*" && month === "*";
  if (!plain) return { when: "schedule", preset: "custom", cron: expression };
  const time = `${hour.padStart(2, "0")}:${minute.padStart(2, "0")}`;
  if (weekday === "*") return { when: "schedule", preset: "daily", time, cron: expression };
  if (weekday === "1-5") return { when: "schedule", preset: "weekdays", time, cron: expression };
  if (/^[0-6]$/.test(weekday)) return { when: "schedule", preset: "weekly", time, weekday, cron: expression };
  return { when: "schedule", preset: "custom", cron: expression };
}

function localInput(iso) {
  const at = new Date(iso);
  if (!iso || Number.isNaN(at.getTime())) return "";
  const pad = (n) => String(n).padStart(2, "0");
  return `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}T${pad(at.getHours())}:${pad(at.getMinutes())}`;
}

function cronFor(fields) {
  if (fields.preset === "custom") return fields.cron.trim();
  const [hour, minute] = (fields.time || "09:00").split(":").map((n) => String(Number(n)));
  const weekday = { daily: "*", weekdays: "1-5", weekly: String(fields.weekday) }[fields.preset] || "*";
  return `${minute} ${hour} * * ${weekday}`;
}

/** The schedule the daemon stores, from the editor's fields. */
export function scheduleFrom(fields) {
  if (fields.when === "manual") return { kind: "manual" };
  if (fields.when === "once") {
    const at = new Date(fields.once_at);
    if (!fields.once_at || Number.isNaN(at.getTime())) throw new Error("Choose the date and time it should run.");
    return { kind: "at", at: at.toISOString().replace(/\.\d{3}Z$/, "Z") };
  }
  if (fields.when === "every") {
    const count = Number(fields.every_count);
    if (!Number.isInteger(count) || count < 1) throw new Error("Every needs a whole number, 1 or more.");
    return { kind: "every", seconds: count * UNIT_SECONDS[fields.every_unit] };
  }
  return { kind: "cron", expression: cronFor(fields), timezone: fields.timezone.trim() || localZone() };
}

/** What the desktop sends to save or preview. */
export function formFrom(fields, turnOn = false) {
  return {
    routine_id: fields.routine_id || null,
    name: fields.name.trim(),
    agent: fields.agent,
    instruction: fields.instruction.trim(),
    schedule: scheduleFrom(fields),
    stagger_seconds: fields.stagger ? 300 : 0,
    turn_on: turnOn,
  };
}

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
  if (f.when === "manual") return '<p class="modal-note">It runs only when you press Run now.</p>';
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

export function previewHtml(preview) {
  if (preview.note) return `<p class="modal-note">${esc(preview.note)}</p>`;
  return preview.error
    ? `<p class="modal-error">${esc(preview.error)}</p>`
    : `<pre class="routine-next-runs">NEXT THREE RUNS\n${esc(preview.lines.join("\n") || "—")}</pre>`;
}

export function renderEditor(f, assistants, preview = { lines: [], error: "" }) {
  const agents = (assistants || []).map((a) => `<option value="${esc(a.id)}"${a.id === f.agent ? " selected" : ""}>${esc(a.name || a.id)}</option>`).join("");
  const next = `<div data-routine-preview aria-live="polite">${previewHtml(preview)}</div>`;
  return `<div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-label="${f.routine_id ? "Edit routine" : "New routine"}">
    <div class="modal-head"><h2 class="modal-title">${esc(f.routine_id ? f.name || "Routine" : "New routine")}</h2>
      ${f.routine_id ? `<div class="studio-tabs" role="tablist" aria-label="Routine">
        <button type="button" class="studio-tab is-current" role="tab" aria-selected="true" data-routine-tab="edit">Edit</button>
        <button type="button" class="studio-tab" role="tab" aria-selected="false" data-routine-tab="history">History</button>
      </div>` : ""}
      <span class="routine-status">${f.enabled ? "On" : "Draft · not on"}</span>
      <button type="button" class="modal-close" data-close-modal aria-label="Close">×</button></div>
    <form class="modal-body" data-routine-editor>
      <h3 class="section-heading">Who and what</h3>
      <div class="routine-edit-pair">
        <label class="modal-field"><span>Name</span><input type="text" name="name" required value="${esc(f.name)}"></label>
        <label class="modal-field"><span>Agent</span><select name="agent">${agents}</select></label>
      </div>
      <label class="modal-field"><span>What to do</span><textarea name="instruction" rows="3">${esc(f.instruction)}</textarea></label>
      <h3 class="section-heading">When</h3>
      <div class="routine-filters" role="group" aria-label="When">${chips("when", WHEN, f.when)}</div>
      ${whenBody(f)}
      ${f.when === "manual" ? "" : next}
      <label class="routine-edit-toggle"><input type="checkbox" name="stagger"${f.stagger ? " checked" : ""}>
        <span><strong>Start within 5 minutes</strong><br>Spreads runs so they don't all start at once. Off means exactly on time.</span></label>
      <p class="modal-note">Turning a routine on is yours to do. An agent can draft one in chat, but only you turn it on.</p>
      <p class="modal-error" data-routine-error hidden></p>
      <div class="modal-foot">
        <hutch-button size="sm" kind="ghost" data-close-modal>Cancel</hutch-button>
        <hutch-button size="sm" kind="secondary" data-save-routine>Save</hutch-button>
        ${f.enabled ? "" : '<hutch-button size="sm" kind="primary" data-turn-on-routine>Turn on</hutch-button>'}
      </div>
    </form>
  </div>`;
}

function readFields(form, fields) {
  const data = new FormData(form);
  const next = { ...fields, stagger: data.get("stagger") === "on" };
  for (const key of ["name", "agent", "instruction", "time", "weekday", "cron", "timezone", "every_count", "every_unit", "once_at"]) {
    if (data.has(key)) next[key] = String(data.get(key));
  }
  return next;
}

/** Opens the editor; `routine` is a saved file for an edit, or null. */
export function openRoutineEditor({ routine = null, assistants = [], api, onSaved }) {
  document.getElementById("routine-modal-host")?.remove();
  const host = document.createElement("div");
  host.id = "routine-modal-host";
  host.className = "modal-backdrop";
  let fields = fieldsFrom(routine, assistants[0]?.id || "");
  let preview = { lines: [], error: "" };
  let asked = 0;
  const draw = () => { host.innerHTML = renderEditor(fields, assistants, preview); };
  const refreshPreview = async () => {
    const mine = ++asked;
    if (!fields.name.trim() || !fields.instruction.trim()) {
      preview = { lines: [], error: "", note: "Fill in the name and what to do to see the next three runs." };
      const slot = host.querySelector("[data-routine-preview]");
      if (slot) slot.innerHTML = previewHtml(preview);
      return;
    }
    try {
      const answer = await api.routinePreview(formFrom(fields));
      if (mine === asked) preview = { lines: nextTimesWords(answer?.next, scheduleFrom(fields).timezone), error: "" };
    } catch (err) {
      if (mine === asked) preview = { lines: [], error: err?.message || String(err) };
    }
    const slot = host.querySelector("[data-routine-preview]");
    if (mine === asked && slot) slot.innerHTML = previewHtml(preview);
  };
  const save = async (turnOn) => {
    try {
      await api.routineSave(formFrom(fields, turnOn));
      host.remove();
      onSaved?.();
    } catch (err) {
      const errEl = host.querySelector("[data-routine-error]");
      errEl.hidden = false;
      errEl.textContent = err?.message || String(err);
    }
  };
  const showTab = async (which) => {
    if (which === "edit") { draw(); refreshPreview(); return; }
    const body = host.querySelector("[data-routine-editor]");
    for (const t of host.querySelectorAll("[data-routine-tab]")) {
      const on = t.dataset.routineTab === which;
      t.classList.toggle("is-current", on);
      t.setAttribute("aria-selected", on ? "true" : "false");
    }
    body.innerHTML = '<p class="modal-note" role="status">Reading the history…</p>';
    try {
      const { renderHistory } = await import("./routine-history.js");
      body.innerHTML = renderHistory(await api.routineHistory(`file:${fields.routine_id}`));
    } catch (err) {
      body.innerHTML = `<p class="modal-error">${esc(err?.message || String(err))}</p>`;
    }
  };
  draw();
  document.body.appendChild(host);
  refreshPreview();
  host.addEventListener("keydown", (event) => { if (event.key === "Escape") { event.preventDefault(); host.remove(); } });
  host.addEventListener("change", (event) => {
    const form = event.target.closest("[data-routine-editor]");
    if (!form) return;
    fields = readFields(form, fields);
    refreshPreview();
  });
  host.addEventListener("click", (event) => {
    if (event.target === host || event.target.closest("[data-close-modal]")) { host.remove(); return; }
    const tab = event.target.closest("[data-routine-tab]");
    if (tab) { showTab(tab.dataset.routineTab); return; }
    const form = host.querySelector("[data-routine-editor]");
    const pick = event.target.closest("[data-edit-when], [data-edit-preset]");
    if (pick) {
      fields = readFields(form, fields);
      if (pick.dataset.editWhen) fields.when = pick.dataset.editWhen;
      if (pick.dataset.editPreset) fields.preset = pick.dataset.editPreset;
      if (fields.preset === "custom" && !fields.cron) fields.cron = cronFor({ ...fields, preset: "weekdays" });
      draw();
      refreshPreview();
      return;
    }
    if (event.target.closest("[data-save-routine]")) { fields = readFields(form, fields); save(false); }
    if (event.target.closest("[data-turn-on-routine]")) { fields = readFields(form, fields); save(true); }
  });
}
