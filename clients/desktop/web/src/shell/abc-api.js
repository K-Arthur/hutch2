// Agents, conversations and bot packages over the daemon's C1 1.11 routes.
// Every mutating call carries an Idempotency-Key the caller keeps across a
// retry, so pressing Retry after a dropped connection never acts twice.

let counter = 0;

export function newKey(prefix = "ui") {
  counter += 1;
  return `${prefix}-${Date.now().toString(36)}-${counter}-${Math.random().toString(36).slice(2, 8)}`;
}

const enc = encodeURIComponent;

export function abcClient(api) {
  const call = (method, path, body = null, key = null) => api.abcRequest(method, path, body, key);
  const write = (method, path, body, key) => call(method, path, body ?? {}, key || newKey());
  return {
    agents: (state = null) => call("GET", state ? `/v1/agents?state=${enc(state)}` : "/v1/agents"),
    agent: (id) => call("GET", `/v1/agents/${enc(id)}`),
    templates: () => call("GET", "/v1/agent-templates"),
    createAgent: (body, key) => write("POST", "/v1/agents", body, key),
    patchAgent: (id, body, key) => write("PATCH", `/v1/agents/${enc(id)}`, body, key),
    cloneAgent: (id, body, key) => write("POST", `/v1/agents/${enc(id)}/clone`, body, key),
    conversations: (query = "") => call("GET", `/v1/conversations${query ? `?${query}` : ""}`),
    conversation: (id) => call("GET", `/v1/conversations/${enc(id)}`),
    createConversation: (body, key) => write("POST", "/v1/conversations", body, key),
    patchConversation: (id, body, key) => write("PATCH", `/v1/conversations/${enc(id)}`, body, key),
    messages: (id, after = 0, limit = 200) =>
      call("GET", `/v1/conversations/${enc(id)}/messages?after=${after}&limit=${limit}`),
    post: (id, text, key) => write("POST", `/v1/conversations/${enc(id)}/messages`, { text }, key),
    cancel: (id) => write("POST", `/v1/conversations/${enc(id)}/cancel`, {}, null),
    addMember: (id, agentId, key) =>
      write("POST", `/v1/conversations/${enc(id)}/participants`, { agent_id: agentId }, key),
    removeMember: (id, agentId, key) =>
      write("DELETE", `/v1/conversations/${enc(id)}/participants/${enc(agentId)}`, {}, key),
    handoff: (id, body, key) => write("POST", `/v1/conversations/${enc(id)}/handoff`, body, key),
    packages: () => call("GET", "/v1/bot-packages"),
    review: (pkg) => call("POST", "/v1/bot-packages/review", { package: pkg }),
    install: (pkg, digest, key) => write("POST", "/v1/bot-packages", { package: pkg, digest }, key),
    exportPackage: (body, key) => write("POST", "/v1/bot-packages/export", body, key),
    applyUpdate: (id, key) => write("POST", `/v1/bot-packages/${enc(id)}/update`, {}, key),
    removePackage: (id, key) => write("DELETE", `/v1/bot-packages/${enc(id)}`, {}, key),
    computerDiagnostics: () => call("GET", "/v1/computer/diagnostics"),
    computerRefresh: () => write("POST", "/v1/computer/diagnostics/refresh", {}, null),
    computerSessions: () => call("GET", "/v1/computer/sessions"),
    computerStop: (agentId) => write("POST", `/v1/computer/sessions/${enc(agentId)}/stop`, {}, null),
    computerTakeover: (agentId) => write("POST", `/v1/computer/sessions/${enc(agentId)}/takeover`, {}, null),
    computerHandback: (agentId) => write("POST", `/v1/computer/sessions/${enc(agentId)}/handback`, {}, null),
    computerPause: (agentId) => write("POST", `/v1/computer/sessions/${enc(agentId)}/pause`, {}, null),
    computerResume: (agentId) => write("POST", `/v1/computer/sessions/${enc(agentId)}/resume`, {}, null),
    computerInput: (agentId, message) => call("POST", `/v1/computer/sessions/${enc(agentId)}/input`, message),
    computerAccess: (agentId) => call("GET", `/v1/agents/${enc(agentId)}/computer`),
    setComputerAccess: (agentId, body, key) => write("PUT", `/v1/agents/${enc(agentId)}/computer`, body, key),
    addComputerSite: (agentId, body, key) => write("POST", `/v1/agents/${enc(agentId)}/computer/sites`, body, key),
    removeComputerSite: (agentId, body, key) => write("POST", `/v1/agents/${enc(agentId)}/computer/sites/remove`, body, key),
    clearBrowserProfile: (agentId, key) => write("POST", `/v1/agents/${enc(agentId)}/computer/profile/clear`, {}, key),
    runScreen: (runId) => call("GET", `/v1/runs/${enc(runId)}/screen`),
  };
}

/// The daemon's problem as words a person can act on. Unknown codes keep the
/// daemon's own message.
export function problemText(error) {
  if (!error) return "Something went wrong.";
  if (typeof error === "string") return error;
  const code = error.code || "";
  const known = {
    engine_offline: "The Hutch engine is not connected. Nothing was sent; try again when it is back.",
    connect_failed: "The Hutch engine is not answering. Nothing was sent; try again when it is back.",
    invalid_signature: "This file's signature does not match its publisher key, so nothing was created.",
    digest_mismatch: "The file changed after you reviewed it. Review it again before installing.",
    publisher_changed: "This bot is installed from a different publisher key, so this file can't update it.",
    agent_archived: "This agent is archived. Restore it to let it answer.",
    queue_full: "This agent already has 20 messages waiting here. Wait for it to catch up.",
    conversation_archived: "This conversation is archived. Restore it to post.",
    no_browser: "This assistant's browser is not open.",
    not_taken_over: "Take over the browser before controlling it.",
    person_has_control: "You have control of this browser. Hand it back first.",
    browser_stopped: "The browser was stopped.",
  };
  return known[code] || error.message || String(error);
}
