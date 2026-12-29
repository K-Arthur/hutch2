// Stateful coding actions: folder/trust/engine/session/approval/commit flows.
// Every call hits a real daemon route and reports the daemon's problem text.

import { codingProblemText } from "./coding-api.js";

export function routeHash(route, overrides = {}) {
  const query = new URLSearchParams(route.query);
  for (const [key, value] of Object.entries(overrides)) {
    if (value == null || value === "") query.delete(key);
    else query.set(key, String(value));
  }
  const queryText = query.toString();
  if (route.name === "code-new") return `#/code/new${queryText ? `?${queryText}` : ""}`;
  if (route.name === "code-session") return `#/code/sessions/${encodeURIComponent(route.id)}${queryText ? `?${queryText}` : ""}`;
  if (route.name === "code-sessions") return `#/code/sessions${queryText ? `?${queryText}` : ""}`;
  if (route.name === "code-engines") return "#/code/engines";
  return "#/code";
}

export function uiState(state) {
  state.codingUi ||= { drafts: {}, queue: {}, probes: {}, lastCommit: {}, commitDrafts: {}, commitPending: null };
  state.codingUi.drafts ||= {};
  state.codingUi.queue ||= {};
  state.codingUi.probes ||= {};
  state.codingUi.lastCommit ||= {};
  state.codingUi.commitDrafts ||= {};
  return state.codingUi;
}

async function chooseFolder(ctx, client) {
  const chosen = await ctx.api.chooseWorkspace();
  if (!chosen?.path) return;
  const workspace = await client.addWorkspace(chosen.path);
  ctx.navigate(routeHash(ctx.route, { workspace: workspace.id }));
  await ctx.refreshRoute();
}

function selectValue(name) {
  const value = document.querySelector(`[data-coding-select="${name}"]`)?.value || null;
  if (!value || value === "engine default" || value === "default") return null;
  return value;
}

async function startSession(ctx, client, data, main) {
  const workspace = data.workspace;
  if (!workspace) throw new Error("No workspace selected.");
  if (!data.selectedEngine?.id) throw new Error("No coding engine available.");
  const branchInput = main.querySelector('[data-coding-field="worktree"]');
  let workspaceId = workspace.id;
  if (branchInput?.value.trim()) {
    const worktree = await client.addWorktree(workspace.id, branchInput.value.trim());
    workspaceId = worktree.id;
  }
  const body = {
    engine: data.selectedEngine.id,
    workspace_id: workspaceId,
    model_source: selectValue("source") || data.modelSource,
    auth_mode: selectValue("auth") || data.authMode,
    mode: selectValue("mode") || data.mode || "build",
    effort: selectValue("effort"),
    model: selectValue("model"),
  };
  const session = await client.createSession(body);
  ctx.navigate(`#/code/sessions/${encodeURIComponent(session.session_id)}`);
  await ctx.refreshRoute();
}

export async function sendPrompt(ctx, client, data, text) {
  const sessionId = data.session.session_id;
  const trimmed = text.trim();
  if (!trimmed) return;
  if (data.active) {
    uiState(ctx.state).queue[sessionId] = trimmed;
    uiState(ctx.state).drafts[sessionId] = "";
    await ctx.refreshRoute();
    return;
  }
  await client.sendMessage(sessionId, trimmed);
  delete uiState(ctx.state).drafts[sessionId];
  await ctx.refreshRoute();
}

async function commit(ctx, client, data, main) {
  const sessionId = data.session.session_id;
  const input = main.querySelector('[data-coding-field="commit-message"]');
  const message = (input?.value || uiState(ctx.state).commitDrafts[sessionId] || "").trim();
  if (!message) throw new Error("Write a commit message first.");
  const run = await client.commit(data.session.workspace_id, message);
  uiState(ctx.state).commitDrafts[sessionId] = "";
  ctx.state.codingUi.pendingCommit = { sessionId, runId: run.id };
}

export function trackCommit(ctx, api, sessionId, runId, timers) {
  const poll = async () => {
    try {
      const detail = await api.runDetail(runId);
      if (!detail?.run?.terminal) {
        timers.push(window.setTimeout(poll, 1000));
        return;
      }
      const records = [...(detail.unmapped || [])].reverse().map((item) => item.raw || {});
      const result = records.find((raw) => raw.artifact_kind === "coding_commit");
      if (result) uiState(ctx.state).lastCommit[sessionId] = result;
      if (ctx.state.codingUi.pendingCommit?.runId === runId) ctx.state.codingUi.pendingCommit = null;
      if (ctx.route.name === "code-session" && ctx.route.id === sessionId) await ctx.refreshRoute();
    } catch {
      timers.push(window.setTimeout(poll, 1200));
    }
  };
  timers.push(window.setTimeout(poll, 600));
}

export async function handleAction(ctx, client, action, node, data, main) {
  if (action === "coding-choose-folder") {
    await chooseFolder(ctx, client);
  } else if (action === "coding-probe" || action === "coding-probe-all") {
    const engines = action === "coding-probe-all"
      ? (data.engines || []).filter((engine) => engine.installed)
      : (data.engines || []).filter((engine) => engine.id === node.dataset.engine);
    for (const engine of engines) {
      await client.probe(engine.id);
      delete uiState(ctx.state).probes[engine.id];
    }
    await ctx.refreshRoute();
  } else if (action === "coding-toggle-trust") {
    const next = node.dataset.trusted !== "true";
    await client.setTrust(node.dataset.workspaceId, next);
    if (ctx.route.name === "code-new") ctx.navigate(routeHash(ctx.route, { workspace: node.dataset.workspaceId }));
    await ctx.refreshRoute();
  } else if (action === "coding-start-session") {
    await startSession(ctx, client, data, main);
  } else if (action === "coding-toggle-mode") {
    const session = data.session;
    await client.setMode(session.session_id, session.mode === "plan" ? "build" : "plan");
    await ctx.refreshRoute();
  } else if (action === "coding-start-build") {
    await client.setMode(data.session.session_id, "build");
    await ctx.refreshRoute();
  } else if (action === "coding-run-checks") {
    await client.runChecks(data.session.session_id);
    await ctx.refreshRoute();
  } else if (action === "coding-approve" || action === "coding-deny") {
    const decision = action === "coding-approve" ? "approve_once" : "deny";
    const result = await ctx.api.decideApprovalResult(node.dataset.approvalId, decision, false);
    if (result && result.ok === false) throw new Error(result.error?.message || "Approval decision failed");
    await ctx.refreshRoute();
  } else if (action === "coding-cancel") {
    const runId = data.runDetail?.run?.id;
    if (runId) await ctx.api.cancelRun(runId);
    else await client.cancelSession(data.session.session_id);
    await ctx.refreshRoute();
  } else if (action === "coding-commit") {
    await commit(ctx, client, data, main);
    await ctx.refreshRoute();
  }
}

