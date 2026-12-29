// Data loaders for the coding routes. Every screen fetches live daemon state;
// real events, diffs, checks and approvals are rendered from those responses.

import { codingClient } from "./coding-api.js";
import { buildCommands, buildConversation, latestChecks, latestCommit, parsePlanSteps } from "./coding-events.js";
import { changesPayload, checksSummary } from "./coding-diff.js";
import { renderCodingEngines, renderCodingHub, renderCodingSessions } from "./views/coding-hub.js";
import { renderNewSession } from "./views/coding-new.js";
import { renderCodingSession } from "./views/coding-session.js";
import { errorState, pageHead } from "./views/coding-html.js";

function uiState(state) {
  state.codingUi ||= { drafts: {}, queue: {}, probes: {}, lastCommit: {}, commitDrafts: {}, commitPending: null };
  state.codingUi.drafts ||= {};
  state.codingUi.queue ||= {};
  state.codingUi.probes ||= {};
  state.codingUi.lastCommit ||= {};
  state.codingUi.commitDrafts ||= {};
  return state.codingUi;
}

function workspaceNameMap(workspaces) {
  return new Map((workspaces || []).map((workspace) => [workspace.id, workspace.name]));
}

function enrichSessions(sessions, workspaces) {
  const names = workspaceNameMap(workspaces);
  return (sessions || []).map((session) => ({
    ...session,
    workspace_name: names.get(session.workspace_id) || session.workspace,
  }));
}

async function fetchProbe(client, state, engine, force = false) {
  const ui = uiState(state);
  const cached = ui.probes[engine];
  if (!force && cached && Date.now() - cached.at < 30000) return cached.value;
  try {
    const value = await client.probe(engine);
    ui.probes[engine] = { at: Date.now(), value };
    return value;
  } catch (error) {
    const value = { ok: false, engine, code: error?.code || "probe_failed", message: error?.message || String(error) };
    ui.probes[engine] = { at: Date.now(), value };
    return value;
  }
}

async function loadHub(client, api, state) {
  try {
    const [engineView, workspaceView, sessionView] = await Promise.all([
      client.engines(),
      client.workspaces(),
      client.sessions(),
    ]);
    const workspaces = workspaceView.workspaces || [];
    return {
      data: {
        engines: engineView.engines || [],
        workspaces,
        sessions: enrichSessions(sessionView.sessions || [], workspaces),
      },
      html: renderCodingHub({
        engines: engineView.engines || [],
        workspaces,
        sessions: enrichSessions(sessionView.sessions || [], workspaces),
      }),
    };
  } catch (error) {
    const message = error?.message || String(error);
    return { data: { error: message }, html: renderCodingHub({ error: message }) };
  }
}

async function loadEngines(client) {
  try {
    const view = await client.engines();
    const data = {
      engines: view.engines || [],
      processes: view.processes || [],
      pool: view.pool || {},
      defaults: view.defaults || {},
    };
    return { data, html: renderCodingEngines(data) };
  } catch (error) {
    const message = error?.message || String(error);
    return { data: { error: message }, html: `${pageHead("Coding engines", "Two coding engines behind one Hutch-managed session, policy and transcript layer.")}${errorState("Cannot read coding engines", message)}` };
  }
}

async function loadSessions(client, route) {
  const filter = route.query.get("status") || "all";
  try {
    const [workspaceView, sessionView, engineView] = await Promise.all([
      client.workspaces(),
      client.sessions(),
      client.engines(),
    ]);
    const workspaces = workspaceView.workspaces || [];
    const data = {
      filter,
      workspaces,
      engines: engineView.engines || [],
      sessions: enrichSessions(sessionView.sessions || [], workspaces),
      processes: engineView.processes || [],
      pool: engineView.pool || {},
    };
    return { data, html: renderCodingSessions(data) };
  } catch (error) {
    const message = error?.message || String(error);
    return { data: { error: message, filter, sessions: [] }, html: `${pageHead("Sessions & workspaces", "Every coding session is bound to a workspace, branch, engine and model.")}${errorState("Cannot load sessions", message)}` };
  }
}

function pickEngine(engines, requested, defaults) {
  const installed = engines.filter((engine) => engine.installed);
  return installed.find((engine) => engine.id === requested)
    || installed.find((engine) => engine.id === (defaults?.engine || "opencode"))
    || installed[0]
    || engines[0]
    || null;
}

async function loadNew(client, api, state, route) {
  try {
    const [workspaceView, engineView] = await Promise.all([client.workspaces(), client.engines()]);
    const workspaces = workspaceView.workspaces || [];
    const engines = engineView.engines || [];
    const requestedWorkspace = route.query.get("workspace");
    const workspace = workspaces.find((item) => item.id === requestedWorkspace) || workspaces[0] || null;
    const engine = pickEngine(engines, route.query.get("engine"), engineView.defaults);
    let probe = { ok: false, session_options: null };
    if (engine?.installed && engine?.authenticated) probe = await fetchProbe(client, state, engine.id);
    const options = probe?.ok ? probe.session_options || {} : {};
    const authAvailable = (engine?.auth_modes || []).filter((mode) => mode.available).map((mode) => mode.id);
    const authMode = route.query.get("auth") || authAvailable[0] || "external";
    const modelSource = route.query.get("source") || (engine?.id === "opencode" && authMode === "proxy" ? "hutch_router" : "engine_native");
    const data = {
      workspaces,
      workspace,
      engines,
      selectedEngine: engine,
      sessionOptions: options,
      authMode,
      modelSource,
      model: route.query.get("model") || "",
      mode: route.query.get("mode") || "build",
      effort: route.query.get("effort") || "",
      probeError: probe && probe.ok === false ? probe.message || probe.code : "",
    };
    return { data, html: renderNewSession(data) };
  } catch (error) {
    const message = error?.message || String(error);
    return { data: { error: message }, html: renderNewSession({ error: message }) };
  }
}

async function loadSession(client, api, state, route) {
  const sessionId = route.id;
  let session;
  try {
    session = await client.session(sessionId);
  } catch (error) {
    const message = error?.message || String(error);
    return {
      data: { error: message, session: { session_id: sessionId, title: "Coding session" } },
      html: `${pageHead("Coding session", "This session could not be opened.")}${errorState("Cannot open session", message, `<a class="row-action" href="#/code/sessions">Back to sessions</a>`)}`,
    };
  }
  const ui = uiState(state);
  const [engineView, workspaceLoad, changesLoad, checksLoad] = await Promise.all([
    client.engines().catch(() => ({ engines: [] })),
    client.workspace(session.workspace_id).catch(() => null),
    client.sessionChanges(sessionId).catch((error) => ({ error: error?.message || String(error) })),
    client.sessionChecks(sessionId).catch((error) => ({ error: error?.message || String(error) })),
  ]);
  const runId = session.last_run_id;
  const runDetail = runId ? await api.runDetail(runId).catch(() => null) : null;
  const conversation = buildConversation(runDetail);
  const changesError = changesLoad?.error || "";
  const runError = session.last_run_id && !runDetail ? "The latest run transcript could not be loaded." : "";
  const changes = changesLoad?.error ? null : changesPayload(changesLoad);
  const latest = latestChecks(runDetail, checksLoad?.checks || null);
  const checksConfig = checksLoad?.config || { available: false, lint: [], test: [] };
  const checks = {
    config: checksConfig,
    configAvailable: Boolean(checksConfig.available),
    latest,
    summary: checksSummary(latest),
  };
  const active = Boolean(runDetail?.run && !runDetail.run.terminal && !String(runDetail.run.backend || "").endsWith("-checks"));
  const checksRunActive = Boolean(runDetail?.run && !runDetail.run.terminal && String(runDetail.run.backend || "").endsWith("-checks"));
  const engine = (engineView.engines || []).find((item) => item.id === session.engine) || null;
  const tab = ["conversation", "changes", "checks", "commands", "review"].includes(route.query.get("tab"))
    ? route.query.get("tab")
    : "conversation";
  const data = {
    session,
    engine,
    engines: engineView.engines || [],
    workspace: workspaceLoad,
    runDetail,
    conversation,
    runError,
    changes,
    changesError,
    checks,
    checksRunActive,
    commands: buildCommands(conversation),
    plan: parsePlanSteps(conversation, session),
    active,
    tab,
    selectedFile: route.query.get("file") || null,
    selectedCheck: route.query.get("check") || null,
    selectedCommand: route.query.get("command") || null,
    draft: ui.drafts[sessionId] || "",
    queued: ui.queue[sessionId] || "",
    commitMessage: ui.commitDrafts?.[sessionId] || "",
    commitPending: ui.pendingCommit?.sessionId === sessionId ? ui.pendingCommit : null,
    lastCommit: ui.lastCommit[sessionId] || latestCommit(runDetail),
    error: route.query.get("error") || "",
  };
  return { data, html: renderCodingSession(data) };
}

export async function loadCodingScreen(route, state, api) {
  const client = codingClient(api);
  uiState(state);
  if (route.name === "code-new") return loadNew(client, api, state, route);
  if (route.name === "code-engines") return loadEngines(client);
  if (route.name === "code-sessions") return loadSessions(client, route);
  if (route.name === "code-session") return loadSession(client, api, state, route);
  return loadHub(client, api, state);
}
