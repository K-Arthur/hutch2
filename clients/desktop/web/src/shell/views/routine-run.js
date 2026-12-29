// A routine run's detail (Figma AQ07): what started it, its ordered steps,
// the scrubbed selectable log, pending approval, run facts and controls.
// Everything reads the daemon's firing projection, run detail and approval.
import { escapeHtml as esc } from "../util.js";
import { nextRunWords } from "./routines.js";

const STEP_WORDS = {
  done: ["ok", "Done"],
  running: ["run", "Running"],
  waiting: ["warn", "Waiting"],
  waiting_for_you: ["warn", "Waiting for you"],
  failed: ["bad", "Failed"],
  skipped: ["none", "Skipped"],
  queued: ["none", "Queued"],
};

function timeOf(iso) {
  const at = new Date(iso);
  if (!iso || Number.isNaN(at.getTime())) return "";
  return at.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false });
}

function shortTime(iso) {
  const at = new Date(iso);
  if (!iso || Number.isNaN(at.getTime())) return "";
  return at.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit", hour12: false });
}

function money(cost) {
  if (cost?.known === true && typeof cost.amount_usd === "number") return `$${cost.amount_usd.toFixed(2)}`;
  return "Cost unknown";
}

function stepDefinition(routine, index) {
  return Array.isArray(routine?.steps) ? routine.steps[index] : null;
}

function stepDetail(step, definition) {
  if (step.status === "waiting_for_you") return step.approval_id ? `Waiting since ${shortTime(step.started_at)} · approval ${step.approval_id}` : "Waiting for a decision";
  if (step.status === "waiting") return step.available_at ? `Until ${nextRunWords(step.available_at)}` : "Waiting";
  if (step.status === "failed") return step.detail || step.code || "Step failed";
  if (step.status === "skipped") return step.code || "Skipped because the condition was not met";
  if (definition?.kind === "condition" && step.status === "done") {
    return step.changed === false ? "Page unchanged" : "Page changed since the last run";
  }
  if (definition?.kind === "agent_turn") {
    return definition.instruction || "Ask the agent";
  }
  if (definition?.kind === "wait") return `Waited ${definition.seconds} seconds`;
  return step.label || "";
}

function banner(firing) {
  const result = firing.result || {};
  const attempt = firing.attempt_number
    ? `Attempt ${firing.attempt_number}${firing.max_attempts ? ` of ${firing.max_attempts}` : ""}`
    : "";
  if (result.run === "Retrying") {
    return `<div class="routine-run-banner" data-tone="warn"><strong>Retrying</strong> · ${esc(attempt)}${firing.note ? ` · ${esc(firing.note)}` : ""} · next try at ${esc(shortTime(result.retry_at))}
      <p>Retrying only because nothing was opened, clicked or sent. A step that may have acted is never tried again by itself.</p></div>`;
  }
  if (result.run === "Waiting for you") {
    return `<div class="routine-run-banner" data-tone="warn"><strong>Waiting for you</strong> · ${esc(attempt)} · nothing has acted yet</div>`;
  }
  if (result.run === "Failed") {
    return `<div class="routine-run-banner" data-tone="bad"><strong>Failed</strong> · ${esc(attempt)}${firing.note ? ` · ${esc(firing.note)}` : ""}</div>`;
  }
  if (result.result === "Result unknown") {
    return `<div class="routine-run-banner" data-tone="warn"><strong>Result unknown</strong> · this may have acted and is never retried by itself.</div>`;
  }
  if (result.run === "Skipped") {
    return `<div class="routine-run-banner" data-tone="none"><strong>Skipped</strong> · ${esc(firing.note || "nothing ran")}</div>`;
  }
  if (result.run === "Running" || result.run === "Starting" || result.run === "Queued") {
    return `<div class="routine-run-banner" data-tone="run"><strong>${esc(result.run)}</strong> · ${esc(attempt)}${firing.note ? ` · ${esc(firing.note)}` : ""}</div>`;
  }
  return "";
}

function stepsPanel(routine, firing) {
  const steps = Array.isArray(firing.steps) ? firing.steps : [];
  const waitingCount = steps.filter((step) => step.status === "waiting_for_you").length;
  const rows = steps.map((step, index) => {
    const definition = stepDefinition(routine, index);
    const [tone, word] = STEP_WORDS[step.status] || ["none", "Queued"];
    const action = step.status === "waiting_for_you"
      ? '<button type="button" class="row-action" data-review-approval>Review</button>'
      : step.status === "done" && step.run_id
        ? `<button type="button" class="row-action" data-open-step-run="${esc(step.run_id)}">Log</button>`
        : "";
    return `<div class="routine-run-step" role="listitem" data-step-status="${esc(step.status)}">
      <span class="routine-step-index" aria-hidden="true">${index + 1}</span>
      <span class="routine-run-step-main">
        <span class="routine-run-step-title">${esc(step.label || step.kind || "Step")}</span>
        <span class="routine-run-step-detail">${esc(stepDetail(step, definition))}</span>
      </span>
      <span class="routine-run-step-status"><span class="routine-dot" data-tone="${tone}"></span>${esc(word)}</span>
      ${action}
    </div>`;
  }).join("");
  return `<hutch-panel><span slot="header" class="rail-title">Steps</span>
    <span slot="header" class="routine-muted">${steps.length} steps${waitingCount ? ` · one waits for you` : ""}</span>
    <div class="routine-run-steps" role="list" aria-label="Routine run steps">${rows || '<p class="empty">No steps recorded yet.</p>'}</div>
  </hutch-panel>`;
}

function logLine(event) {
  const at = timeOf(event.occurred_at);
  const type = event.type || "";
  const payload = event.payload || {};
  const tail = (value) => (value ? ` · ${value}` : "");
  if (type === "run.started") return `${at} run started${tail(payload.bot_id)}${tail(payload.model)}`;
  if (type === "tool.proposed") return `${at} tool.proposed${tail(payload.summary || payload.tool_name)}`;
  if (type === "tool.executed") return `${at} tool.executed${tail(payload.tool_name)}${tail(payload.status)}`;
  if (type === "policy.decision") return `${at} policy.decision${tail(payload.decision)}`;
  if (type === "approval.requested") return `${at} approval.requested${tail(payload.summary || payload.action_class)}`;
  if (type === "approval.decided") return `${at} approval.decided${tail(payload.decision)}`;
  if (type === "run.ended") return `${at} run ended${tail(payload.stop_reason)}`;
  if (type) return `${at} ${type}`;
  return "";
}

function logPanel(firing, runDetail) {
  const events = Array.isArray(runDetail?.events) ? runDetail.events : [];
  const lines = events.map(logLine).filter(Boolean);
  if (!lines.length) {
    for (const attempt of firing.attempts || []) {
      lines.push(`${timeOf(attempt.at)} routine attempt ${attempt.attempt} · ${attempt.record}${attempt.code ? ` · ${attempt.code}` : ""}`);
    }
    for (const step of firing.steps || []) {
      if (step.started_at) lines.push(`${timeOf(step.started_at)} step ${Number(step.index) + 1} ${step.label || step.kind} · ${step.status}`);
    }
  }
  return `<hutch-panel><span slot="header" class="rail-title">Log</span>
    <span slot="header" class="routine-muted">scrubbed · selectable</span>
    <pre class="routine-log" tabindex="0" data-routine-log>${esc(lines.join("\n") || "No log lines recorded.")}</pre>
  </hutch-panel>`;
}

function waitingPanel(approval, firing) {
  if (!firing.waiting_for_you && !approval) return "";
  const summary = approval?.summary || "Waiting for your decision";
  const since = approval?.requested_at ? `Waiting since ${shortTime(approval.requested_at)}` : "";
  const expires = approval?.expires_at ? `approval expires ${shortTime(approval.expires_at)}` : "";
  return `<hutch-panel><span slot="header" class="rail-title">Waiting for you</span>
    <p class="rail-copy"><strong>${esc(summary)}</strong></p>
    <p class="rail-copy">${esc([since, expires, "nothing has acted yet"].filter(Boolean).join(" · "))}</p>
    <hutch-button size="sm" kind="secondary" data-review-approval>Review approval</hutch-button></hutch-panel>`;
}

function factsPanel(routine, firing, runDetail, agentName) {
  const cost = money(runDetail?.run?.cost);
  return `<hutch-panel><span slot="header" class="rail-title">This run</span>
    <div class="rail-row"><span>Agent</span><span>${esc(agentName || routine.agent || "")}</span></div>
    <div class="rail-row"><span>Started by</span><span>${esc(firing.started_by || "Schedule")}</span></div>
    <div class="rail-row"><span>Attempt</span><span>${esc(firing.attempt || "1")}</span></div>
    ${firing.result?.retry_at ? `<div class="rail-row"><span>Next try</span><span>${esc(shortTime(firing.result.retry_at))}</span></div>` : ""}
    <div class="rail-row"><span>Cost so far</span><span>${esc(cost)}</span></div>
    ${firing.run_id ? `<div class="rail-row"><span>Conversation</span><span><a href="#/runs/${esc(firing.run_id)}">Open run</a></span></div>` : ""}</hutch-panel>`;
}

function controlsPanel(routine, firing, runDetail) {
  const terminal = runDetail?.run?.terminal === true;
  const canCancel = firing.run_id && !terminal;
  return `<hutch-panel><span slot="header" class="rail-title">Controls</span>
    <div class="routine-run-controls">
      <hutch-button size="sm" kind="secondary" data-toggle-routine-run="${esc(routine.enabled ? "off" : "on")}">
        ${routine.enabled ? "Pause routine" : "Resume routine"}</hutch-button>
      ${canCancel ? `<hutch-button size="sm" kind="secondary" data-cancel-routine-run="${esc(firing.run_id)}">Cancel run</hutch-button>` : ""}
    </div>
    <p class="rail-copy">Cancel stops this attempt and keeps history. Retry now stays off while a step may still act; a run that may have clicked is never retried by itself.</p></hutch-panel>`;
}

export function renderRoutineRun(detail, assistants = []) {
  const routine = detail?.routine || {};
  const firing = detail?.firing || {};
  const runDetail = detail?.run_detail || null;
  const approval = detail?.approval || null;
  const id = routine.id || "";
  const agentName = (assistants || []).find((a) => a.id === routine.agent)?.name || routine.agent || "Agent";
  const runTitle = firing.when ? nextRunWords(firing.when) : "Run";
  return `<div class="routine-run-view" data-routine-run-id="${esc(id)}" data-firing="${esc(firing.firing || "")}">
    <div class="assistant-list-head">
      <div>
        <p class="routine-breadcrumb"><a href="#/routines">Routines</a> / <button type="button" class="routine-edit-link" data-open-routine-editor="${esc(id)}">${esc(routine.name || id)}</button> / Run</p>
        <h1 class="screen-heading">Run · ${esc(runTitle)}</h1>
      </div>
      <div class="studio-head-actions">
        <hutch-button size="sm" kind="ghost" data-open-routine-editor="${esc(id)}">Open routine</hutch-button>
        <hutch-button size="sm" kind="secondary" data-toggle-routine-run="${routine.enabled ? "off" : "on"}">${routine.enabled ? "Pause routine" : "Resume routine"}</hutch-button>
      </div>
    </div>
    ${banner(firing)}
    <div class="routine-run-grid">
      <div class="routine-run-main">
        ${stepsPanel(routine, firing)}
        ${logPanel(firing, runDetail)}
      </div>
      <aside class="routine-run-rail" aria-label="This run">
        ${waitingPanel(approval, firing)}
        ${factsPanel(routine, firing, runDetail, agentName)}
        ${controlsPanel(routine, firing, runDetail)}
      </aside>
    </div>
  </div>`;
}
/** Loads one firing for the run detail screen, with an honest error panel. */
export async function loadRoutineRun(api, runId, firingId, assistants = []) {
  try {
    const detail = await api.routineRunDetail(`file:${runId}`, firingId);
    return { data: { routineRun: detail }, html: renderRoutineRun(detail, assistants) };
  } catch (error) {
    const message = error?.message || String(error);
    const escaped = String(message).replace(/[&<>"]/g, (ch) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[ch]));
    return {
      data: { routineRun: null, error: message },
      html: `<div class="routine-run-view"><div class="assistant-list-head"><div>
        <p class="routine-breadcrumb"><a href="#/routines">Routines</a> / Run</p>
        <h1 class="screen-heading">Run unavailable</h1></div></div>
        <p class="modal-error">${escaped}</p>
        <a href="#/routines">Back to routines</a></div>`,
    };
  }
}
