import {
  announcer,
  approvalCue,
  runStartCue,
  runTerminalCue,
} from "./announcer.js";

export function announceRunStart(view, run) {
  const key = `run:${run.id}:working`;
  if (view.seenCues.has(key)) return;
  view.seenCues.add(key);
  announcer.polite(runStartCue(view.assistant?.name), { key, immediate: true });
}

export function announceApprovalRecord(record) {
  const approvalId = record?.payload?.approval_id;
  if (!approvalId) return;
  announcer.assertive(approvalCue(record.payload || {}), {
    key: `approval:${approvalId}`,
  });
}

function toolInfo(records, record) {
  const payload = record.payload || {};
  const receipt = payload.receipt || {};
  const id = receipt.tool_call_id || payload.tool_call_id || receipt.id || "";
  let name = payload.tool_name || receipt.tool_name || receipt.name || "";
  if (!name && id) {
    const prior = records.find(
      (item) =>
        item?.type === "tool.proposed" &&
        (item.payload?.tool_call_id === id || item.payload?.id === id),
    );
    name = prior?.payload?.tool_name || "";
  }
  const failed =
    receipt.kind === "denial" ||
    receipt.outcome === "failed" ||
    payload.status === "failed" ||
    payload.result?.status === "failed";
  return { id, name: name || "tool", failed };
}

export function seedRunCues(view) {
  view.seenCues = new Set();
  if (!view.run?.id) return;
  const runId = view.run.id;
  const mark = (key) => {
    view.seenCues.add(key);
    announcer.markSeen(key);
  };
  mark(`run:${runId}:working`);
  for (const record of view.records) {
    if (["tool.proposed", "tool.executed", "receipt.stored"].includes(record.type)) {
      const info = toolInfo(view.records, record);
      if (info.id) {
        const phase = record.type === "tool.proposed" ? "proposed" : "executed";
        mark(`run:${runId}:tool:${info.id}:${phase}`);
      }
    }
    if (record.type === "approval.requested" && record.payload?.approval_id) {
      mark(`approval:${record.payload.approval_id}`);
    }
    if (record.type === "run.ended") mark(`run:${runId}:terminal`);
  }
}

export function announceRunTool(view, record) {
  if (!view.run?.id) return;
  const info = toolInfo(view.records, record);
  const phase = record.type === "tool.proposed" ? "proposed" : "executed";
  const key = `run:${view.run.id}:tool:${info.id || info.name}:${phase}`;
  if (view.seenCues.has(key)) return;
  view.seenCues.add(key);
  if (phase === "proposed") {
    announcer.polite(`Working with ${info.name}.`, {
      key,
      coalesceKey: `run:${view.run.id}:tools`,
    });
    return;
  }
  const executedIds = new Set();
  const knownIds = new Set();
  for (const item of view.records) {
    if (!["tool.proposed", "tool.executed", "receipt.stored"].includes(item.type)) continue;
    const tool = toolInfo(view.records, item);
    const toolKey = tool.id || tool.name;
    knownIds.add(toolKey);
    if (item.type !== "tool.proposed") executedIds.add(toolKey);
  }
  const done = Math.max(1, executedIds.size);
  const total = Math.max(done, knownIds.size);
  const label = info.failed
    ? `Step ${done} of ${total} failed: ${info.name}`
    : `Step ${done} of ${total} done: ${info.name}`;
  announcer.polite(label, {
    key,
    coalesceKey: `run:${view.run.id}:tools`,
  });
}

export function announceRunTerminal(view, record) {
  if (!view.run?.id) return;
  const key = `run:${view.run.id}:terminal`;
  if (view.seenCues.has(key)) return;
  view.seenCues.add(key);
  const interrupted = record?.source?.ref === "supervisor:interrupted";
  const state = interrupted
    ? "interrupted"
    : view.run.state === "cancelled"
      ? "stopped"
      : view.run.state === "completed"
        ? "completed"
        : "failed";
  const persistent = view.persistentInfo();
  const verified = persistent.verification?.verified === true;
  const text = runTerminalCue({
    state,
    persistent: persistent.isPersistent,
    verified,
  });
  if (state === "failed" || state === "interrupted") {
    announcer.assertive(text, { key });
  } else {
    announcer.polite(text, { key, terminal: true });
  }
}
