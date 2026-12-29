// Coding workspace daemon calls. Mutating requests carry one Idempotency-Key
// per action so a retried click never creates a second session or prompt.

import { newKey } from "./abc-api.js";

const enc = encodeURIComponent;

export function codingClient(api) {
  const call = (method, path, body = null, key = null) => api.abcRequest(method, path, body, key);
  const write = (method, path, body, key) => call(method, path, body ?? {}, key || newKey("code"));
  return {
    engines: () => call("GET", "/v1/coding/engines"),
    probe: (engine) => write("POST", `/v1/coding/engines/${enc(engine)}/probe`, {}),
    workspaces: () => call("GET", "/v1/coding/workspaces"),
    workspace: (id) => call("GET", `/v1/coding/workspaces/${enc(id)}`),
    addWorkspace: (path, name = null) =>
      write("POST", "/v1/coding/workspaces", { path, name }),
    setTrust: (id, trusted) =>
      write("POST", `/v1/coding/workspaces/${enc(id)}/trust`, { trusted }),
    addWorktree: (id, branch, base = null) =>
      write("POST", `/v1/coding/workspaces/${enc(id)}/worktrees`, { branch, base }),
    workspaceChanges: (id) => call("GET", `/v1/coding/workspaces/${enc(id)}/changes`),
    commit: (id, message, files = null) =>
      write("POST", `/v1/coding/workspaces/${enc(id)}/commit`, { message, files }),
    sessions: (workspaceId = null) =>
      call("GET", workspaceId ? `/v1/coding/sessions?workspace_id=${enc(workspaceId)}` : "/v1/coding/sessions"),
    session: (id) => call("GET", `/v1/coding/sessions/${enc(id)}`),
    createSession: (body) => write("POST", "/v1/coding/sessions", body),
    resumeSession: (id) => write("POST", `/v1/coding/sessions/${enc(id)}/resume`, {}),
    sendMessage: (id, prompt) =>
      write("POST", `/v1/coding/sessions/${enc(id)}/messages`, { prompt }),
    cancelSession: (id) => write("POST", `/v1/coding/sessions/${enc(id)}/cancel`, {}),
    setMode: (id, mode) => write("POST", `/v1/coding/sessions/${enc(id)}/mode`, { mode }),
    sessionChanges: (id) => call("GET", `/v1/coding/sessions/${enc(id)}/changes`),
    sessionChecks: (id) => call("GET", `/v1/coding/sessions/${enc(id)}/checks`),
    runChecks: (id) => write("POST", `/v1/coding/sessions/${enc(id)}/checks`, {}),
  };
}

export function codingProblemText(error) {
  if (!error) return "Something went wrong.";
  if (typeof error === "string") return error;
  const known = {
    engine_unavailable: "This coding engine is not installed or could not start.",
    engine_auth_required: "This coding engine needs a sign-in or plan key first.",
    engine_auth_failed: "The engine rejected its sign-in.",
    workspace_missing: "That folder is no longer accessible.",
    workspace_untrusted: "Trust this workspace before running its check configuration.",
    session_busy: "This session is already answering a prompt.",
    session_pool_full: "Every coding engine process is busy. Finish or cancel a session first.",
    config_missing: "Connect a model provider before using the Hutch router.",
    config_invalid: "The workspace check configuration is not valid.",
    policy_denied: "Hutch policy denied that action.",
    invalid_mode: "That mode is not available for this engine.",
  };
  return known[error.code] || error.message || String(error);
}
