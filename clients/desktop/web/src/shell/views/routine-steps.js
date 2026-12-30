// Routine step parsing, validation and the editor's step cards, action rail
// and delivery settings (Figma AQ09). Typed conditions are fixed predicates;
// notify and condition copy names what the daemon really does.
import { escapeHtml as esc, icon } from "../util.js";

export const UNIT_SECONDS = { seconds: 1, minutes: 60, hours: 3600, days: 86400 };
const MAX_WAIT_SECONDS = 604800;
const MAX_STEPS = 16;

function waitParts(seconds) {
  const value = Number(seconds) || 0;
  const unit = ["days", "hours", "minutes"].find((u) => value && value % UNIT_SECONDS[u] === 0)
    || (value % 60 === 0 && value > 0 ? "minutes" : "seconds");
  return { count: String(Math.max(1, Math.round(value / UNIT_SECONDS[unit]))), unit };
}

function savedStep(step) {
  if (step?.kind === "wait") {
    const { count, unit } = waitParts(step.seconds);
    return { kind: "wait", count, unit };
  }
  if (step?.kind === "condition") return { kind: "condition", url: step.url || "" };
  if (step?.kind === "notify") return { kind: "notify", text: step.text || "" };
  return { kind: "agent_turn", instruction: step?.instruction || "" };
}

export function stepsFromSaved(routine) {
  const steps = routine?.steps;
  if (!Array.isArray(steps) || steps.length === 0) return [{ kind: "agent_turn", instruction: "" }];
  return steps.map(savedStep);
}

export function waitSeconds(step) {
  const count = Number(step.count);
  if (!Number.isInteger(count) || count < 1) throw new Error("Wait needs a whole number, 1 or more.");
  const seconds = count * (UNIT_SECONDS[step.unit] || 1);
  if (seconds > MAX_WAIT_SECONDS) throw new Error("A wait can be at most 7 days.");
  return seconds;
}

export function stepsFromFields(fields) {
  return (fields.steps || []).map((step) => {
    if (step.kind === "wait") return { kind: "wait", seconds: waitSeconds(step) };
    if (step.kind === "condition") return { kind: "condition", check: "page_changed", url: String(step.url || "").trim() };
    if (step.kind === "notify") {
      const text = String(step.text || "").trim();
      return text ? { kind: "notify", text } : { kind: "notify" };
    }
    return { kind: "agent_turn", instruction: String(step.instruction || "").trim() };
  });
}

export function problemsFrom(fields) {
  const steps = Array.isArray(fields.steps) ? fields.steps : [];
  if (steps.length === 0) {
    return [{ code: "steps_not_supported", field: "steps", step: null, message: "A routine needs at least one step." }];
  }
  if (steps.length > MAX_STEPS) {
    return [{ code: "steps_not_supported", field: "steps", step: null, message: `A routine has at most ${MAX_STEPS} steps.` }];
  }
  const problems = [];
  let earlierAsk = false;
  steps.forEach((step, index) => {
    if (step.kind === "agent_turn") {
      if (!String(step.instruction || "").trim()) {
        problems.push({ code: "invalid_field", field: `steps[${index}].instruction`, step: index, message: "Ask needs what the agent should do." });
      }
      earlierAsk = true;
    } else if (step.kind === "wait") {
      try { waitSeconds(step); } catch (error) {
        problems.push({ code: "invalid_field", field: `steps[${index}].seconds`, step: index, message: error.message });
      }
    } else if (step.kind === "condition") {
      const url = String(step.url || "").trim();
      if (!url) {
        problems.push({
          code: "condition_needs_page", field: `steps[${index}].url`, step: index,
          message: "The condition needs a page to compare with. Choose a site or remove the condition.",
        });
      } else if (!/^https?:\/\/[^\s/@]+/i.test(url) || url.length > 2048) {
        problems.push({ code: "invalid_field", field: `steps[${index}].url`, step: index, message: "The condition page must be an http or https address without a user name." });
      }
    } else if (step.kind === "notify") {
      if (!String(step.text || "").trim() && !earlierAsk) {
        problems.push({ code: "notify_needs_answer", field: `steps[${index}]`, step: index, message: "A Notify step with no text needs an earlier Ask step." });
      }
    }
  });
  return problems;
}

function stepIcon(kind) {
  return { agent_turn: "chat", wait: "clock", condition: "filter", notify: "bell" }[kind] || "chat";
}

export function stepTitle(step, index, agentName) {
  if (step.kind === "agent_turn") return `${index + 1} · Ask ${agentName || "the agent"}`;
  if (step.kind === "wait") return "Wait";
  if (step.kind === "condition") return "Only if the page text changed since the last run";
  return "Notify";
}

function stepBody(step, index, problem) {
  if (step.kind === "agent_turn") {
    return `<textarea name="step_instruction" rows="2" placeholder="What should the agent do?" aria-label="What Ask step ${index + 1} does">${esc(step.instruction || "")}</textarea>`;
  }
  if (step.kind === "wait") {
    const units = ["seconds", "minutes", "hours", "days"].map((unit) =>
      `<option value="${unit}"${unit === step.unit ? " selected" : ""}>${unit}</option>`).join("");
    return `<div class="routine-step-inline"><label>Wait <input type="number" name="step_wait_count" min="1" step="1" value="${esc(step.count)}" aria-label="Wait count"></label>
      <select name="step_wait_unit" aria-label="Wait unit">${units}</select><span>then go on</span></div>`;
  }
  if (step.kind === "condition") {
    return `<label class="routine-step-field"><span>Page address</span>
      <input type="url" name="step_url" value="${esc(step.url || "")}" placeholder="https://example.com/orders" spellcheck="false"></label>
      ${problem ? `<p class="routine-step-error">${esc(problem.message)}</p>` : '<p class="routine-step-hint">Compares the page text with the last run; it never runs a script.</p>'}`;
  }
  return `<label class="routine-step-field"><span>Message</span>
    <input type="text" name="step_notify_text" value="${esc(step.text || "")}" placeholder="Use the last Ask answer"></label>
    <p class="routine-step-hint">Posts the answer to this routine's conversation and to Feed.</p>`;
}

export function renderSteps(fields, agentName, problems) {
  const steps = Array.isArray(fields.steps) ? fields.steps : [];
  const cards = steps.map((step, index) => {
    const problem = problems.find((item) => item.step === index);
    return `<div class="routine-step${problem ? " has-error" : ""}" data-step-index="${index}" data-step-kind="${esc(step.kind)}">
      <span class="routine-step-icon" aria-hidden="true">${icon(stepIcon(step.kind))}</span>
      <div class="routine-step-main">
        <div class="routine-step-title">${esc(stepTitle(step, index, agentName))}</div>
        ${stepBody(step, index, problem)}
      </div>
      <button type="button" class="icon-button routine-step-remove" data-remove-step="${index}" aria-label="Remove step ${index + 1}">×</button>
    </div>`;
  }).join("");
  const kinds = [["agent_turn", "Ask"], ["wait", "Wait"], ["condition", "Condition"], ["notify", "Notify"]]
    .map(([value, label]) => `<option value="${value}">${label}</option>`).join("");
  return `<div class="routine-steps-head">
      <h3 class="section-heading">Steps</h3>
      <span class="routine-steps-order">in order · each is a normal run</span>
      <div class="routine-add-step"><label class="visually-hidden" for="new-step-kind">New step kind</label>
        <select id="new-step-kind" data-new-step-kind>${kinds}</select>
        <hutch-button size="sm" kind="secondary" data-add-step>Add step</hutch-button></div>
    </div>
    <div class="routine-step-list">${cards}</div>`;
}

function scheduleWords(fields) {
  if (fields.when === "manual") return "Only when you run it";
  if (fields.when === "once") return `Once, ${fields.once_at || "choose a date"}`;
  if (fields.when === "every") return `Every ${fields.every_count || 1} ${fields.every_unit || "minutes"}`;
  const time = fields.time || "09:00";
  if (fields.preset === "daily") return `Every day at ${time}`;
  if (fields.preset === "weekdays") return `Weekdays at ${time}`;
  if (fields.preset === "weekly") return `Weekly on day ${fields.weekday ?? "1"} at ${time}`;
  return fields.cron ? `Cron ${fields.cron}` : "Choose a schedule";
}

export function renderWhatHappens(fields) {
  const steps = fields.steps || [];
  const waits = steps.filter((step) => step.kind === "wait").map((step) => `${step.count} ${step.unit}`);
  const condition = steps.find((step) => step.kind === "condition");
  const then = steps.map((step) => ({ agent_turn: "Ask", wait: "Wait", condition: "Condition", notify: "Notify" }[step.kind] || step.kind)).join(" → ");
  const triggers = [scheduleWords(fields)];
  if (String(fields.webhook_path || "").trim()) triggers.push(`Webhook /hooks${String(fields.webhook_path).trim().startsWith("/") ? "" : "/"}${String(fields.webhook_path).trim()}`);
  if (String(fields.watcher_source || "").trim()) triggers.push(`Watcher ${String(fields.watcher_source).trim()}`);
  return `<div class="rail-row"><span>Starts</span><span>${esc(triggers.join(" · "))}</span></div>
    <div class="rail-row"><span>Waits</span><span>${esc(waits.join(" · ") || "None")}</span></div>
    <div class="rail-row"><span>Only if</span><span>${esc(condition ? (condition.url ? "the page changed" : "choose a page") : "Always")}</span></div>
    <div class="rail-row"><span>Then</span><span>${esc(then || "No steps yet")}</span></div>`;
}

export function renderResultsGoTo(fields) {
  const conversation = fields.delivery_conversation !== false;
  const feed = fields.delivery_feed !== false;
  return `<label class="rail-row routine-rail-check"><span>Conversation</span><span><input type="checkbox" name="delivery_conversation"${conversation ? " checked" : ""}> ${conversation ? "On" : "Off"}</span></label>
    <label class="rail-row routine-rail-check"><span>Feed</span><span><input type="checkbox" name="delivery_feed"${feed ? " checked" : ""}> ${feed ? "On" : "Off"}</span></label>
    <div class="rail-row"><span>Phone</span><span class="routine-muted">Not in this version</span></div>
    <div class="rail-row"><span>Webhook</span><span class="routine-muted">Not in this version</span></div>
    <p class="routine-rail-note">Results go to this routine's conversation and Feed when on. Phone alerts and outbound webhooks are not in this version; nothing pretends they are on.</p>`;
}

export function backoffFromText(text) {
  const values = String(text || "").split(",").map((part) => Number(part.trim())).filter((value) => Number.isFinite(value));
  return values.length ? values : [30, 120, 600];
}

export function renderLimitsFields(fields) {
  return `<div class="routine-limit-grid">
      <label class="modal-field"><span>Tries</span><input type="number" name="retry_attempts" min="1" max="5" value="${esc(fields.retry_attempts ?? 3)}"></label>
      <label class="modal-field"><span>Backoff seconds</span><input type="text" name="retry_backoff" value="${esc(fields.retry_backoff ?? "30, 120, 600")}" spellcheck="false"></label>
      <label class="modal-field"><span>Alert after failures</span><input type="number" name="after_failures" min="1" max="20" value="${esc(fields.after_failures ?? 3)}"></label>
      <label class="modal-field"><span>Alert cooldown (hours)</span><input type="number" name="cooldown_hours" min="1" max="168" step="0.5" value="${esc(fields.cooldown_hours ?? 6)}"></label>
      <label class="modal-field"><span>Overlap</span><select name="overlap">
        <option value="queue_one"${fields.overlap !== "skip" ? " selected" : ""}>Queue one</option>
        <option value="skip"${fields.overlap === "skip" ? " selected" : ""}>Skip</option></select></label>
      <label class="modal-field"><span>Missed runs</span><select name="missed_policy">
        <option value="run_latest"${fields.missed_policy !== "skip" ? " selected" : ""}>Run the latest once</option>
        <option value="skip"${fields.missed_policy === "skip" ? " selected" : ""}>Skip</option></select></label>
      <label class="modal-field"><span>Late limit (minutes)</span><input type="number" name="missed_late_minutes" min="1" max="10080" value="${esc(fields.missed_late_minutes ?? 60)}"></label>
    </div>`;
}

export function renderLimitsSummary(fields) {
  const attempts = fields.retry_attempts ?? 3;
  const backoff = backoffFromText(fields.retry_backoff);
  return `<div class="rail-row"><span>Tries</span><span>${esc(attempts)} · after ${esc(backoff.join(", "))} s</span></div>
    <div class="rail-row"><span>Alert me</span><span>after ${esc(fields.after_failures ?? 3)} failures in a row</span></div>
    <div class="rail-row"><span>Not more than</span><span>one alert every ${esc(fields.cooldown_hours ?? 6)} hours</span></div>
    <div class="rail-row"><span>Missed runs</span><span>${fields.missed_policy === "skip" ? "skipped" : "run the latest once"} · ${esc(fields.missed_late_minutes ?? 60)} min late limit</span></div>
    <div class="rail-row"><span>Overlap</span><span>${fields.overlap === "skip" ? "skip while busy" : "queue one"}</span></div>`;
}
