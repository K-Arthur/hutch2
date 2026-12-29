import { escapeHtml, icon } from "../util.js";
import { shortDate, shortTime, statusInfo } from "../coding-events.js";
import { shortPath } from "../coding-format.js";
import {
  card, codeStatus, emptyState, engineStatus, pageHead, policyNotes, sessionCountLabel,
  trustLabel, windowMeta, workspaceMeta,
} from "./coding-html.js";

function workspaceRow(workspace) {
  const sessions = workspace.session_count || 0;
  return `<a class="code-workspace-row" href="#/code/new?workspace=${encodeURIComponent(workspace.id)}" data-workspace-id="${escapeHtml(workspace.id)}">
    <span class="code-folder" aria-hidden="true">${icon("folder", "sm")}</span>
    <span class="code-row-main">
      <strong>${escapeHtml(workspace.name)}</strong>
      <span class="mono code-dim">${escapeHtml(shortPath(workspace.path))}</span>
      <span class="code-row-meta">${escapeHtml(workspaceMeta(workspace))} · ${escapeHtml(sessionCountLabel(sessions))}</span>
    </span>
    <span class="code-row-side">${trustLabel(workspace)}${icon("chevR", "xs")}</span>
  </a>`;
}

function sessionRow(session) {
  const info = statusInfo(session.status);
  return `<a class="code-session-row" href="#/code/sessions/${encodeURIComponent(session.session_id)}">
    <span class="code-session-mark" aria-hidden="true">${icon("terminal", "sm")}</span>
    <span class="code-row-main">
      <strong>${escapeHtml(session.title || "Coding session")}</strong>
      <span class="code-row-meta">${escapeHtml(session.workspace_name || shortPath(session.workspace))} · ${escapeHtml(windowMeta(session))} · ${escapeHtml(shortDate(session.updated_at))} ${escapeHtml(shortTime(session.updated_at))}</span>
    </span>
    <span class="code-row-side">${codeStatus(info.state)}${icon("chevR", "xs")}</span>
  </a>`;
}

export function renderCodingHub(data) {
  const engines = data.engines || [];
  const workspaces = data.workspaces || [];
  const sessions = data.sessions || [];
  const ready = engines.filter((engine) => engine.status === "ready");
  const engineNote = ready.length ? `${ready.map((engine) => engine.display_name).join(" and ")} ready` : "No engine ready";
  const actions = `<a class="row-action" href="#/code/engines">Engine settings</a>`;
  if (data.error) {
    return `${pageHead("Coding workspace", "Pick a repository, a coding engine and a first task. Hutch asks before edits, shell commands and network use, and the policy layer stays in front of both engines.", `<a class="row-action" href="#/code/engines">Open engine settings</a>`)}
      <div class="code-state-code" data-tone="error" role="alert"><strong>Cannot load workspaces</strong><p>${escapeHtml(data.error)}</p></div>`;
  }
  const workspaceBody = workspaces.length
    ? `${workspaces.map(workspaceRow).join("")}<div class="code-card-foot"><span>Add a folder.</span><span>Folders stay on this computer.</span></div>`
    : emptyState("No workspace yet", "Add a folder to start a coding session. Hutch reads its Git state and keeps the folder on this computer.", `<button class="row-action" type="button" data-action="coding-choose-folder">Add a folder</button>`);
  const sessionBody = sessions.length
    ? sessions.slice(0, 6).map(sessionRow).join("")
    : emptyState("No sessions yet", "Start one from a workspace; real transcript events appear here as the engine works.");
  const engineBody = engines.length
    ? engines.map((engine) => `<div class="code-engine-row">
        <span class="code-engine-icon" aria-hidden="true">${icon("terminal", "sm")}</span>
        <span class="code-row-main"><strong>${escapeHtml(engine.display_name)}</strong><span class="code-row-meta mono">${escapeHtml(engine.version || "not installed")} · ${escapeHtml(engine.id === "opencode" ? "ACP · load, fork, plan" : "ACP · modes, agents")}</span></span>
        ${engineStatus(engine)}
      </div>`).join("") + `<div class="code-card-foot"><a href="#/code/engines">Engine settings</a></div>`
    : emptyState("No coding engine available", "OpenCode and Command Code are separate from model providers; install one to start.", `<a class="row-action" href="#/code/engines">Open engine settings</a>`);
  return `${pageHead("Coding workspace", "Pick a repository, a coding engine and a first task. Hutch asks before edits, shell commands and network use, and the policy layer stays in front of both engines.", `${codeStatus(ready.length ? "done" : "needs_you", engineNote)}<a class="row-action" href="#/code/engines">Engine settings</a>`)}
    <div class="code-layout">
      <div class="code-main-col">
        ${card("Workspaces", workspaceBody, `${workspaces.length} registered`)}
        ${card("Continue a session", sessionBody, `${sessions.length} recent`)}
      </div>
      <aside class="code-rail">
        ${card("Engines", engineBody, `${engines.filter((engine) => engine.installed).length} installed`)}
        ${card("What Hutch asks first", policyNotes(), "Policy")}
      </aside>
    </div>
    <p class="code-footnote">Workspaces, sessions and engine status come from the coding routes; counts and states are read from the transcript store.</p>`;
}

export function renderCodingEngines(data) {
  const engines = data.engines || [];
  const processes = data.processes || [];
  const defaults = data.defaults || {};
  const rows = engines.map((engine) => {
    const auth = (engine.auth_modes || []).map((mode) =>
      `<li><span class="code-policy-dot ${mode.available ? "ok" : "warn"}" aria-hidden="true"></span><span>${escapeHtml(mode.note || mode.id)}</span></li>`).join("");
    const probe = engine.probe;
    const caps = probe?.capabilities ? `<p class="code-dim mono">Session: ${escapeHtml((probe.capabilities.session_capabilities || []).join(", ") || "none")} · Prompt image: ${probe.capabilities.prompt?.image ? "yes" : "no"} · Embedded context: ${probe.capabilities.prompt?.embedded_context ? "yes" : "no"}</p>` : "";
    const probeFailure = probe && probe.ok === false
      ? `<p class="code-warn" role="status">Last probe: ${escapeHtml(probe.message || probe.code || "failed")}</p>`
      : "";
    return `<section class="code-engine-card" data-engine-card="${escapeHtml(engine.id)}">
      <header class="code-engine-head"><span class="code-engine-icon" aria-hidden="true">${icon("terminal", "sm")}</span><div><h2>${escapeHtml(engine.display_name)}</h2><span class="mono code-dim">${escapeHtml(engine.version || "not installed")} · ${escapeHtml(engine.binary || "")}</span></div>${engineStatus(engine)}</header>
      <div class="code-engine-body">
        ${engine.installed ? `<p class="code-dim">Capabilities are negotiated on connect; models, modes and effort stay the engine's own.</p>` : `<p>Not installed or not on PATH. Hutch never bundles this engine.</p>`}
        ${caps}
        ${probeFailure}
        <ul class="code-auth-list">${auth}</ul>
        <div class="code-engine-actions">
          <button class="row-action" type="button" data-action="coding-probe" data-engine="${escapeHtml(engine.id)}">Test connection</button>
          <a class="row-action" href="#/settings/connections">Plan keys</a>
        </div>
        ${engine.id === "command_code" ? `<p class="code-warn">Never uses --yolo or --trust. External login shares ~/.commandcode only after explicit opt-in.</p>` : `<p class="code-dim">Project config, hooks and MCP stay off until this workspace is trusted.</p>`}
      </div>
    </section>`;
  }).join("");
  const processRows = processes.length
    ? processes.map((process) => `<tr><td class="mono">${escapeHtml(process.engine)}</td><td class="mono">${escapeHtml(process.workspace)}</td><td class="mono">${escapeHtml(process.pid)}</td><td>${process.alive ? "Alive" : "Exited"}</td></tr>`).join("")
    : `<tr><td colspan="4" class="code-dim">No engine process is running.</td></tr>`;
  return `${pageHead("Coding engines", "Two coding engines behind one Hutch-managed session, policy and transcript layer. Engines are separate from model providers.", `<button class="row-action" type="button" data-action="coding-probe-all">Re-probe</button>`)}
    <div class="code-layout">
      <div class="code-main-col">${rows || emptyState("No engines configured", "OpenCode and Command Code are operator-installed binaries; Hutch detects them on PATH or through HUTCH_*_BIN.")}</div>
      <aside class="code-rail">
        ${card("Defaults for new sessions", `<dl class="code-kv"><div><dt>Default engine</dt><dd>${escapeHtml(defaults.engine || "opencode")}</dd></div><div><dt>Default mode</dt><dd>${escapeHtml(defaults.mode || "build")}</dd></div><div><dt>Default effort</dt><dd>${escapeHtml(defaults.effort || "high")}</dd></div></dl><p class="code-dim">Engine, provider and model are separate choices.</p>`, "Saved here")}
        ${card("Engine processes", `<div class="code-table-wrap"><table class="code-table"><thead><tr><th>Engine</th><th>Workspace</th><th>PID</th><th>State</th></tr></thead><tbody>${processRows}</tbody></table></div><p class="code-dim">One process per (engine, workspace) variant; sessions share it and idle sessions close after ${escapeHtml(String(data.pool?.idle_close_seconds || 600))} seconds. Pool ${escapeHtml(String((data.processes || []).length))} of ${escapeHtml(String(data.pool?.max_processes || 6))}.</p>`, "Isolation")}
      </aside>
    </div>`;
}

export function renderCodingSessions(data) {
  const sessions = data.sessions || [];
  const filter = data.filter || "all";
  const filters = [["all", "All"], ["working", "Active"], ["needs_you", "Needs you"], ["done", "Done"], ["failed", "Failed"]];
  const filtered = sessions.filter((session) => filter === "all" || session.status === filter || (filter === "working" && session.status === "working"));
  const rows = filtered.length
    ? filtered.map((session) => {
        const info = statusInfo(session.status);
        return `<a class="code-session-row" href="#/code/sessions/${encodeURIComponent(session.session_id)}">
          <span class="code-session-mark" aria-hidden="true">${icon("terminal", "sm")}</span>
          <span class="code-row-main"><strong>${escapeHtml(session.title || "Coding session")}</strong><span class="code-row-meta">${escapeHtml(session.workspace_name || shortPath(session.workspace))} · ${escapeHtml(windowMeta(session))} · ${escapeHtml(shortDate(session.updated_at))} ${escapeHtml(shortTime(session.updated_at))}</span></span>
          <span class="code-row-side">${codeStatus(info.state)}${icon("chevR", "xs")}</span>
        </a>`;
      }).join("")
    : emptyState("No sessions match", "Change the filter or start a new session from a registered workspace.");
  const tabs = filters.map(([id, label]) =>
    `<a class="code-filter-tab" href="#/code/sessions?status=${id}"${filter === id ? ' aria-current="page"' : ""}>${escapeHtml(label)}</a>`).join("");
  return `${pageHead("Sessions & workspaces", "Every coding session is a conversation bound to a workspace, branch or worktree, engine and model. Resume, cancel or open a transcript; counts come from the transcript store.", `<a class="row-action" href="#/code">Add folder</a><a class="row-action" href="#/code/new">New session</a>`)}
    <div class="code-layout">
      <div class="code-main-col">${card("Sessions", `<nav class="code-filter-tabs" aria-label="Session filter">${tabs}</nav>${rows}`, `${sessions.length} total`)}</div>
      <aside class="code-rail">
        ${card("Workspaces", (data.workspaces || []).map((workspace) => `<a class="code-mini-row" href="#/code/new?workspace=${encodeURIComponent(workspace.id)}"><span>${icon("folder", "sm")}</span><span class="code-row-main"><strong>${escapeHtml(workspace.name)}</strong><span class="code-row-meta mono">${escapeHtml(shortPath(workspace.path))}</span></span>${trustLabel(workspace)}</a>`).join("") || `<p class="code-dim">No workspace registered.</p>`, "Folders")}
        ${card("Engine processes", `<p class="code-dim">${escapeHtml(String((data.processes || []).length))} process(es) active · pool ${escapeHtml(String(data.pool?.max_processes || 6))} · sessions close after ${escapeHtml(String(data.pool?.idle_close_seconds || 600))}s idle.</p>`, "Pool")}
      </aside>
    </div>`;
}
