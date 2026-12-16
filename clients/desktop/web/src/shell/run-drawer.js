import { escapeHtml, icon } from "./util.js";
import { costLabel, stateOf } from "./run-timeline.js";

function shortRunId(id) {
  return id ? id.slice(-4) : "—";
}

function shortTime(iso) {
  if (!iso) return "—";
  const part = iso.split("T")[1] || "";
  return part.slice(0, 8) || iso;
}

function elapsedText(run) {
  if (!run?.created_at) return "—";
  const start = Date.parse(run.created_at);
  const end = run.ended_at ? Date.parse(run.ended_at) : Date.now();
  if (!Number.isFinite(start) || !Number.isFinite(end)) return "—";
  const secs = Math.max(0, Math.round((end - start) / 1000));
  if (secs < 60) return `${secs}s`;
  return `${Math.floor(secs / 60)}m ${secs % 60}s`;
}

function accessRows(toolCalls) {
  if (!toolCalls?.length) {
    return `<p class="drawer-empty">No external tools called yet.</p>`;
  }
  const seen = new Map();
  for (const call of toolCalls) {
    const name = call.tool || call.name || "tool";
    const status = call.approval_state || call.status || "ran";
    seen.set(name, status);
  }
  return [...seen.entries()]
    .map(
      ([name, status]) =>
        `<div class="drawer-kv"><span>${escapeHtml(name)}</span><span class="drawer-access-state">${escapeHtml(status)}</span></div>`,
    )
    .join("");
}

export function renderRunDrawer({ detail, open, activeRun }) {
  if (!open) return "";
  const run = activeRun || detail?.run;
  if (!run) {
    return `<aside class="run-drawer" aria-label="Run details" data-run-drawer>
      <header class="drawer-head">
        <h2>Run details</h2>
        <button class="icon-button" type="button" data-action="toggle-run-drawer" aria-label="Close run details">✕</button>
      </header>
      <p class="drawer-empty">Start a run or open a job chat to see its live steps, tokens, cost, and tool access.</p>
    </aside>`;
  }
  const status = stateOf(run, false);
  const toolCalls = detail?.tool_calls || [];
  const events = detail?.events || [];
  const tokens = run.tokens?.total_tokens ?? run.cost?.priced_tokens ?? "—";
  const cost = costLabel(run.cost);
  const model = [run.model, run.provider].filter(Boolean).join(" via ") || "Default routing";
  const active = !run.terminal;
  return `<aside class="run-drawer" aria-label="Run details" data-run-drawer>
    <header class="drawer-head">
      <h2>Run details <span class="mono muted">${escapeHtml(shortRunId(run.id))}</span></h2>
      <button class="icon-button" type="button" data-action="toggle-run-drawer" aria-label="Close run details">✕</button>
    </header>
    <div class="drawer-status-card">
      <hutch-badge state="${escapeHtml(status.badge)}" label="${escapeHtml(status.label)}"></hutch-badge>
      <span class="muted">${escapeHtml(shortTime(run.ended_at || run.created_at))}</span>
    </div>
    <div class="drawer-section">
      <div class="drawer-kv"><span>Started</span><span>${escapeHtml(shortTime(run.created_at))}</span></div>
      <div class="drawer-kv"><span>Working time</span><span>${escapeHtml(elapsedText(run))}</span></div>
      <div class="drawer-kv"><span>Steps</span><span>${toolCalls.length || events.length}</span></div>
      <div class="drawer-kv"><span>Tokens</span><span>${escapeHtml(String(tokens))}</span></div>
      <div class="drawer-kv"><span>Cost so far</span><span class="mono">${escapeHtml(cost)}</span></div>
    </div>
    <div class="drawer-section">
      <h3>Where it ran</h3>
      <p class="drawer-route">${icon("cloud", "xs")} <span>${escapeHtml(model)}</span></p>
      <p class="drawer-note">${
        run.private
          ? "Private run: nothing is written to transcripts or memory."
          : "Recorded in this computer's transcript store."
      }</p>
    </div>
    <div class="drawer-section">
      <h3>Access used</h3>
      ${accessRows(toolCalls)}
    </div>
    <div class="drawer-actions">
      ${
        run.private
          ? ""
          : `<a class="row-action" href="#/runs/${encodeURIComponent(run.id)}">Open transcript</a>`
      }
      ${
        active
          ? `<button class="row-action" type="button" data-action="stop-run">Stop run</button>`
          : ""
      }
    </div>
    <p class="drawer-foot">Every figure here is read from this run's transcript.</p>
  </aside>`;
}
