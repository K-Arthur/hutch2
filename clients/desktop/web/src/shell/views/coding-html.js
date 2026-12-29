import { escapeHtml, icon } from "../util.js";
import { statusInfo } from "../coding-events.js";

export function codeStatus(state, word = null) {
  const info = statusInfo(state);
  return `<span class="code-status" data-state="${escapeHtml(info.state)}"><span class="code-shape" aria-hidden="true"></span><span>${escapeHtml(word || info.word)}</span></span>`;
}

export function engineStatus(engine) {
  if (!engine?.installed) return codeStatus("failed", "Unavailable");
  if (!engine.authenticated) return codeStatus("needs_you", "Sign-in needed");
  return codeStatus("done", "Ready");
}

export function pageHead(title, subtitle, actions = "", overline = "") {
  return `<header class="code-head">
    <div class="code-head-text">
      ${overline ? `<span class="code-overline">${escapeHtml(overline)}</span>` : ""}
      <h1 class="code-title" tabindex="-1">${escapeHtml(title)}</h1>
      <p class="code-subtitle">${escapeHtml(subtitle)}</p>
    </div>
    ${actions ? `<div class="code-head-actions">${actions}</div>` : ""}
  </header>`;
}

export function card(title, body, meta = "", extraClass = "") {
  return `<section class="code-card ${extraClass}">
    <header class="code-card-head"><h2>${escapeHtml(title)}</h2>${meta ? `<span class="code-card-meta">${escapeHtml(meta)}</span>` : ""}</header>
    <div class="code-card-body">${body}</div>
  </section>`;
}

export function emptyState(title, body, actionHtml = "") {
  return `<div class="code-empty"><strong>${escapeHtml(title)}</strong><p>${escapeHtml(body)}</p>${actionHtml}</div>`;
}

export function errorState(title, message, actionHtml = "") {
  return `<div class="code-state-code" data-tone="error" role="alert"><strong>${escapeHtml(title)}</strong><p>${escapeHtml(message)}</p>${actionHtml}</div>`;
}

export function engineTile(engine) {
  const name = engine?.display_name || engine?.id || "Engine";
  const version = engine?.version ? `${engine.version.replace(/^v/, "")} · ACP` : "not installed";
  return `<div class="code-engine-tile" data-engine="${escapeHtml(engine?.id || "")}">
    <span class="code-engine-icon" aria-hidden="true">${icon("terminal", "sm")}</span>
    <div class="code-engine-copy">
      <strong>${escapeHtml(name)}</strong>
      <span class="mono">${escapeHtml(version)}</span>
    </div>
    ${engineStatus(engine)}
  </div>`;
}

export function windowMeta(record) {
  const parts = [];
  if (record?.engine) parts.push(record.engine === "command_code" ? "Command Code" : "OpenCode");
  if (record?.model) parts.push(record.model);
  return parts.join(" · ");
}

export function workspaceMeta(workspace) {
  const git = workspace?.git || {};
  if (!git.is_repo) return "No Git · snapshot only";
  const branch = git.branch || "detached";
  const clean = git.clean ? "clean tree" : `${git.changed_files} changed`;
  return `Git · ${branch} · ${clean}`;
}

export function trustLabel(workspace) {
  if (!workspace?.git?.is_repo) return codeStatus("idle", "No Git");
  if (workspace.trusted) return codeStatus("done", "Trusted");
  return codeStatus("needs_you", "Needs trust");
}

export function sessionCountLabel(count) {
  return `${count} ${count === 1 ? "session" : "sessions"}`;
}

export function policyNotes() {
  return `<ul class="code-policy-list">
    <li><span class="code-policy-dot ok" aria-hidden="true"></span><div><strong>Allowed</strong><span>Read files inside this workspace</span></div></li>
    <li><span class="code-policy-dot warn" aria-hidden="true"></span><div><strong>Asks you</strong><span>Edit files, run shell commands, use network</span></div></li>
    <li><span class="code-policy-dot deny" aria-hidden="true"></span><div><strong>Denied</strong><span>git push, credentials, outside paths</span></div></li>
  </ul>`;
}
