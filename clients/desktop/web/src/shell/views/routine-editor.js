// The routine editor (Figma AI03 + AQ09): who does it, ordered Ask / Wait /
// typed condition / Notify steps, triggers, execution limits and delivery,
// with the next runs and "Fix one thing first" validation from the same
// daemon rules. New routines are saved off; turning one on is the person's
// own step.
import { escapeHtml as esc } from "../util.js";
import { backoffFromText, problemsFrom, stepsFromFields, stepsFromSaved } from "./routine-steps.js";
import { nextTimesWords, previewHtml, renderEditor } from "./routine-editor-view.js";

export { nextTimesWords, previewHtml, renderEditor };

const UNIT_SECONDS = { minutes: 60, hours: 3600, days: 86400 };

export function localZone() {
  return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
}

/** The editor's fields from a saved routine file, or defaults for a new one. */
export function fieldsFrom(routine, agent = "") {
  const schedule = routine?.schedule || { kind: "cron", expression: "0 9 * * 1-5", timezone: localZone() };
  const triggers = Array.isArray(routine?.triggers) ? routine.triggers : [];
  const webhook = triggers.find((trigger) => trigger?.kind === "webhook");
  const watcher = triggers.find((trigger) => trigger?.kind === "watcher");
  const ask = routine?.steps?.find((step) => step?.kind === "agent_turn");
  const fields = {
    routine_id: routine?.id || "",
    name: routine?.name || "",
    agent: routine?.agent || agent,
    steps: stepsFromSaved(routine),
    stagger: (routine?.stagger_seconds ?? 0) > 0,
    enabled: routine?.enabled === true,
    when: "schedule", preset: "weekdays", time: "09:00", weekday: "1",
    cron: "", timezone: schedule.timezone || localZone(),
    every_count: "15", every_unit: "minutes", once_at: "",
    triggers,
    webhook_path: webhook?.path || "",
    watcher_source: watcher?.source_id || "",
    original_webhook: webhook?.path || "",
    original_watcher: watcher?.source_id || "",
    delivery_conversation: routine?.delivery?.conversation !== false,
    delivery_feed: routine?.delivery?.feed !== false,
    after_failures: routine?.failure_alert?.after_failures ?? 3,
    cooldown_hours: (routine?.failure_alert?.cooldown_seconds ?? 21600) / 3600,
    retry_attempts: routine?.retry?.max_attempts ?? 3,
    retry_backoff: (routine?.retry?.backoff_seconds ?? [30, 120, 600]).join(", "),
    overlap: routine?.overlap || "queue_one",
    missed_policy: routine?.missed?.policy || "run_latest",
    missed_late_minutes: (routine?.missed?.late_limit_seconds ?? 3600) / 60,
    instruction: ask?.instruction || "",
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

function triggersFrom(fields) {
  const triggers = (fields.triggers || []).filter((trigger) => {
    if (trigger?.kind === "webhook" && trigger.path === fields.original_webhook) return false;
    if (trigger?.kind === "watcher" && trigger.source_id === fields.original_watcher) return false;
    return trigger?.kind === "webhook" || trigger?.kind === "watcher";
  });
  const webhook = String(fields.webhook_path || "").trim();
  if (webhook) triggers.push({ kind: "webhook", path: webhook });
  const watcher = String(fields.watcher_source || "").trim();
  if (watcher) triggers.push({ kind: "watcher", source_id: watcher });
  return triggers;
}

/** What the desktop sends to save or preview. */
export function formFrom(fields, turnOn = false) {
  const steps = stepsFromFields(fields);
  const ask = steps.find((step) => step.kind === "agent_turn");
  if (ask && typeof fields.instruction === "string" && fields.instruction.trim()) {
    ask.instruction = fields.instruction.trim();
  }
  const attempts = Math.min(5, Math.max(1, Math.round(Number(fields.retry_attempts) || 3)));
  const afterFailures = Math.min(20, Math.max(1, Math.round(Number(fields.after_failures) || 3)));
  const cooldown = Math.min(7 * 24, Math.max(1 / 60, Number(fields.cooldown_hours) || 6));
  const lateMinutes = Math.min(10080, Math.max(1, Math.round(Number(fields.missed_late_minutes) || 60)));
  return {
    routine_id: fields.routine_id || null,
    name: fields.name.trim(),
    agent: fields.agent,
    instruction: ask?.instruction || "",
    steps,
    schedule: scheduleFrom(fields),
    triggers: triggersFrom(fields),
    delivery: {
      conversation: fields.delivery_conversation !== false,
      feed: fields.delivery_feed !== false,
      phone: "off",
      webhook: "off",
    },
    failure_alert: { after_failures: afterFailures, cooldown_seconds: Math.round(cooldown * 3600) },
    retry: { max_attempts: attempts, backoff_seconds: backoffFromText(fields.retry_backoff) },
    overlap: fields.overlap === "skip" ? "skip" : "queue_one",
    missed: { policy: fields.missed_policy === "skip" ? "skip" : "run_latest", late_limit_seconds: lateMinutes * 60 },
    stagger_seconds: fields.stagger ? 300 : 0,
    turn_on: turnOn,
  };
}

function readSteps(form) {
  return [...form.querySelectorAll("[data-step-index]")].map((card) => {
    const kind = card.dataset.stepKind;
    const val = (name) => card.querySelector(`[name="${name}"]`)?.value ?? "";
    if (kind === "wait") return { kind, count: val("step_wait_count"), unit: val("step_wait_unit") || "minutes" };
    if (kind === "condition") return { kind, url: val("step_url") };
    if (kind === "notify") return { kind, text: val("step_notify_text") };
    return { kind: "agent_turn", instruction: val("step_instruction") };
  });
}

function readFields(form, fields) {
  const data = new FormData(form);
  const steps = readSteps(form);
  const ask = steps.find((step) => step.kind === "agent_turn");
  const next = {
    ...fields,
    steps,
    instruction: ask?.instruction || "",
    stagger: data.get("stagger") === "on",
    delivery_conversation: data.get("delivery_conversation") === "on",
    delivery_feed: data.get("delivery_feed") === "on",
    webhook_path: data.has("webhook_path") ? String(data.get("webhook_path")) : fields.webhook_path,
    watcher_source: data.has("watcher_source") ? String(data.get("watcher_source")) : fields.watcher_source,
  };
  for (const key of ["name", "agent", "time", "weekday", "cron", "timezone", "every_count", "every_unit",
    "once_at", "retry_attempts", "retry_backoff", "after_failures", "cooldown_hours", "overlap",
    "missed_policy", "missed_late_minutes"]) {
    if (data.has(key)) next[key] = String(data.get(key));
  }
  return next;
}

function addedStep(kind) {
  if (kind === "wait") return { kind: "wait", count: "10", unit: "minutes" };
  if (kind === "condition") return { kind: "condition", url: "" };
  if (kind === "notify") return { kind: "notify", text: "" };
  return { kind: "agent_turn", instruction: "" };
}

/** Opens the editor; `routine` is a saved file for an edit, or null. */
export function openRoutineEditor({ routine = null, assistants = [], api, onSaved }) {
  document.getElementById("routine-modal-host")?.remove();
  const host = document.createElement("div");
  host.id = "routine-modal-host";
  host.className = "modal-backdrop";
  let fields = fieldsFrom(routine, assistants[0]?.id || "");
  let preview = { lines: [], error: "" };
  let problems = [];
  let validateNow = false;
  let asked = 0;
  const draw = () => { host.innerHTML = renderEditor(fields, assistants, preview, validateNow ? problems : []); };
  const refreshPreview = async () => {
    const mine = ++asked;
    problems = validateNow ? problemsFrom(fields) : [];
    draw();
    if (validateNow && problems.length) {
      preview = { lines: [], error: "" };
      const slot = host.querySelector("[data-routine-preview]");
      if (slot) slot.innerHTML = previewHtml(preview);
      return;
    }
    if (!fields.name.trim()) {
      preview = { lines: [], error: "", note: "Fill in the name to see the next three runs." };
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
    validateNow = true;
    problems = problemsFrom(fields);
    if (problems.length) { draw(); return; }
    try {
      await api.routineSave(formFrom(fields, turnOn));
      host.remove();
      onSaved?.();
    } catch (err) {
      const errEl = host.querySelector("[data-routine-error]");
      if (errEl) {
        errEl.hidden = false;
        errEl.textContent = err?.message || String(err);
      }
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
      body.innerHTML = renderHistory(await api.routineHistory(`file:${fields.routine_id}`), new Date(), fields.routine_id);
    } catch (err) {
      body.innerHTML = `<p class="modal-error">${esc(err?.message || String(err))}</p>`;
    }
  };
  draw();
  document.body.appendChild(host);
  refreshPreview();
  host.addEventListener("keydown", (event) => { if (event.key === "Escape") { event.preventDefault(); host.remove(); } });
  host.addEventListener("change", (event) => {
    if (event.target.matches("[data-new-step-kind]")) return;
    const form = event.target.closest("[data-routine-editor]");
    if (!form) return;
    fields = readFields(form, fields);
    validateNow = true;
    refreshPreview();
  });
  host.addEventListener("click", (event) => {
    if (event.target === host || event.target.closest("[data-close-modal]")) { host.remove(); return; }
    const tab = event.target.closest("[data-routine-tab]");
    if (tab) { showTab(tab.dataset.routineTab); return; }
    const openRun = event.target.closest("[data-open-routine-run]");
    if (openRun) {
      const target = `#/routines?run=${encodeURIComponent(openRun.dataset.openRoutineRun)}&firing=${encodeURIComponent(openRun.dataset.firing || "")}`;
      host.remove();
      window.location.hash = target;
      return;
    }
    const form = host.querySelector("[data-routine-editor]");
    if (!form) return;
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
    const add = event.target.closest("[data-add-step]");
    if (add) {
      fields = readFields(form, fields);
      const kind = form.querySelector("[data-new-step-kind]")?.value || "agent_turn";
      fields.steps = [...fields.steps, addedStep(kind)];
      validateNow = true;
      problems = problemsFrom(fields);
      draw();
      refreshPreview();
      return;
    }
    const remove = event.target.closest("[data-remove-step]");
    if (remove) {
      fields = readFields(form, fields);
      fields.steps = fields.steps.filter((_, index) => index !== Number(remove.dataset.removeStep));
      validateNow = true;
      problems = problemsFrom(fields);
      draw();
      refreshPreview();
      return;
    }
    const go = event.target.closest("[data-go-step]");
    if (go) {
      const card = host.querySelector(`[data-step-index="${go.dataset.goStep}"]`);
      card?.scrollIntoView({ block: "center" });
      card?.querySelector("input, textarea, select")?.focus();
      return;
    }
    const fixGo = event.target.closest("[data-fix-go]");
    if (fixGo) {
      const card = host.querySelector(`[data-step-index="${fixGo.dataset.fixGo}"]`);
      card?.querySelector("input, textarea, select")?.focus();
      return;
    }
    if (event.target.closest("[data-save-routine]")) { fields = readFields(form, fields); save(false); }
    if (event.target.closest("[data-turn-on-routine]")) { fields = readFields(form, fields); save(true); }
  });
}
