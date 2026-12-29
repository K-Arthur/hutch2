// Turns real coding run records into conversation, plan, commands and review
// items. Every value comes from the transcript or Git payload; nothing here
// invents progress, output or verification.

const STATE_WORDS = {
  idle: "Ready",
  working: "Working",
  needs_you: "Needs you",
  done: "Done",
  failed: "Failed",
  cancelled: "Cancelled",
};

export function statusInfo(state) {
  const key = state || "idle";
  const shape = {
    working: "ring",
    needs_you: "dot-warn",
    failed: "diamond",
    done: "dot-ok",
    cancelled: "hollow",
    idle: "hollow",
  }[key] || "hollow";
  return { state: key, word: STATE_WORDS[key] || key, shape };
}

export function runStatus(detail, session) {
  if (detail?.run && !detail.run.terminal) {
    if (detail.run.state === "waiting_approval" || detail.run.pending_approval_id) {
      return statusInfo("needs_you");
    }
    return statusInfo("working");
  }
  if (detail?.run?.terminal) {
    const state = detail.run.state;
    if (state === "completed") return statusInfo("done");
    if (state === "cancelled") return statusInfo("cancelled");
    return statusInfo("failed");
  }
  return statusInfo(session?.status || "idle");
}

export function shortTime(iso) {
  if (!iso) return "";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

export function shortDate(iso) {
  if (!iso) return "";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleDateString([], { month: "short", day: "numeric" });
}

export function elapsedLabel(start, end) {
  if (!start || !end) return "";
  const ms = new Date(end).getTime() - new Date(start).getTime();
  if (!Number.isFinite(ms) || ms < 0) return "";
  if (ms < 1000) return `${ms} ms`;
  return `${(ms / 1000).toFixed(1)} s`;
}

export function outputText(value) {
  if (typeof value === "string") return value;
  if (!value) return "";
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
}

export function buildConversation(detail) {
  const events = Array.isArray(detail?.events) ? detail.events : [];
  const unmapped = Array.isArray(detail?.unmapped) ? detail.unmapped : [];
  const records = [
    ...events.map((record) => ({ ...record, recordKind: "event" })),
    ...unmapped.map((record) => ({ ...record, recordKind: "unmapped" })),
  ].sort((left, right) => Number(left.store_seq || left.seq || 0) - Number(right.store_seq || right.seq || 0));
  const tools = new Map();
  const approvals = new Map();
  let streamed = "";
  let finalText = "";
  let ended = null;
  const errors = [];
  const planUpdates = [];
  let usage = null;
  for (const record of records) {
    const raw = record.raw || {};
    if (record.recordKind === "unmapped") {
      if (raw.event === "assistant_delta" && typeof raw.text === "string") streamed += raw.text;
      if (raw.artifact_kind === "coding_plan") planUpdates.push(raw.plan);
      if (raw.artifact_kind === "coding_usage") usage = raw.usage;
      if (raw.event === "coding_permission_denied" || raw.event === "coding_turn_error") {
        errors.push({ seq: record.store_seq || record.seq, text: raw.reason || raw.detail || "Coding action failed", detail: raw });
      }
      continue;
    }
    const type = record.type;
    const payload = record.payload || {};
    if (type === "tool.proposed") {
      const id = payload.tool_call_id || `${record.store_seq}`;
      tools.set(id, {
        id,
        kind: "tool",
        name: payload.tool_name || "tool",
        rawInput: payload.raw_input || {},
        proposedAt: payload.proposed_at || record.occurred_at,
        startedAt: payload.proposed_at || record.occurred_at,
        status: "pending",
        seq: Number(record.store_seq || 0),
      });
    } else if (type === "tool.executed") {
      const id = payload.tool_call_id;
      const existing = tools.get(id) || { id, kind: "tool", name: payload.tool_name || "tool", rawInput: {} };
      existing.name = payload.tool_name || existing.name;
      existing.status = payload.status === "failed" ? "failed" : "completed";
      existing.output = payload.result?.output || payload.receipt?.output || "";
      existing.duration = elapsedLabel(payload.started_at || existing.startedAt, payload.ended_at);
      existing.endedAt = payload.ended_at;
      existing.receipt = payload.receipt;
      tools.set(id, existing);
    } else if (type === "approval.requested") {
      approvals.set(payload.approval_id, {
        id: payload.approval_id,
        kind: "approval",
        actionClass: payload.action?.class || "",
        tool: payload.action?.tool || "",
        target: payload.target?.value || "",
        summary: payload.summary || "",
        command: payload.command || "",
        expiresAt: payload.expires_at || "",
        reason: payload.policy_reason || "",
        state: "pending",
        seq: Number(record.store_seq || 0),
      });
    } else if (type === "approval.decided") {
      const item = approvals.get(payload.approval_id);
      if (item) item.state = String(payload.decision || "").startsWith("deny") ? "denied" : "approved";
    } else if (type === "approval.expired" || type === "approval.withdrawn") {
      const item = approvals.get(payload.approval_id);
      if (item) item.state = type === "approval.expired" ? "expired" : "withdrawn";
    } else if (type === "run.ended") {
      ended = payload;
      finalText = payload.content || "";
    }
  }
  const assistantText = finalText || streamed;
  const items = [];
  if (detail?.run?.prompt) {
    items.push({ kind: "user", text: detail.run.prompt, at: detail.run.created_at });
  }
  const middle = [...tools.values(), ...approvals.values()].sort((left, right) => (left.seq || 0) - (right.seq || 0));
  for (const item of middle) items.push(item);
  for (const error of errors) items.push({ kind: "error", ...error });
  if (assistantText) {
    items.push({ kind: "assistant", text: assistantText, at: ended?.ended_at || detail?.run?.ended_at });
  }
  return {
    items,
    assistantText,
    ended,
    planUpdates,
    usage,
    pendingApprovalId: detail?.run?.pending_approval_id || null,
  };
}

export function parsePlanSteps(conversation, session) {
  const explicit = conversation.planUpdates.at(-1);
  if (explicit && Array.isArray(explicit.entries) && explicit.entries.length) {
    return explicit.entries.map((entry, index) => ({
      index,
      text: entry.content || entry.text || entry.title || "Step",
      state: entry.status === "completed" ? "done" : entry.status === "in_progress" ? "active" : "pending",
    }));
  }
  if (session?.mode !== "plan") return [];
  const lines = String(conversation.assistantText || "")
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => /^(\d+[.)]|[-*])\s+/.test(line));
  if (!lines.length) return [];
  return lines.map((line, index) => ({
    index,
    text: line.replace(/^(\d+[.)]|[-*])\s+/, ""),
    state: "pending",
  }));
}

export function buildCommands(conversation) {
  return conversation.items
    .filter((item) => item.kind === "tool")
    .map((tool) => {
      const raw = tool.rawInput || {};
      const command = raw.command || raw.cmd || tool.receipt?.command || "";
      const target = raw.path || raw.filePath || raw.file_path || raw.url || tool.receipt?.target || "";
      return {
        name: tool.name,
        command: command || target || tool.name,
        target,
        status: tool.status,
        output: tool.output || "",
        exitCode: tool.status === "failed" ? 1 : tool.status === "completed" ? 0 : null,
        startedAt: tool.startedAt,
        endedAt: tool.endedAt,
        duration: tool.duration || "",
      };
    });
}

export function latestChecks(detail, fallback = null) {
  const unmapped = Array.isArray(detail?.unmapped) ? detail.unmapped : [];
  let found = null;
  for (const record of unmapped) {
    const raw = record.raw || {};
    if (raw.artifact_kind === "coding_checks") found = raw;
  }
  return found || fallback || null;
}

export function latestCommit(detail) {
  const unmapped = Array.isArray(detail?.unmapped) ? detail.unmapped : [];
  let found = null;
  for (const record of unmapped) {
    const raw = record.raw || {};
    if (raw.artifact_kind === "coding_commit") found = raw;
  }
  return found;
}

export function subagentTasks(conversation) {
  return conversation.items.filter((item) => {
    if (item.kind !== "tool") return false;
    const raw = item.rawInput || {};
    const name = String(item.name || "").toLowerCase();
    return raw.subagent_type || raw.subagentType || ["task", "subagent", "agent"].includes(name);
  });
}
