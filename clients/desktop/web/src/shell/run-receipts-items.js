import { usd } from "./run-receipts-shared.js";

function num(value) {
  return Number(value || 0);
}

export function bySeq(left, right) {
  return num(left.run_seq) - num(right.run_seq);
}

function commandOf(input) {
  if (!input || typeof input !== "object") return "";
  return input.command || input.url || input.path || "";
}

function isTurnCancelled(update) {
  return (
    update?.sessionUpdate === "tool_call" &&
    update?.name === "turn-cancelled" &&
    update?.kind === "think" &&
    String(update?.toolCallId || "").startsWith("turn-cancelled-")
  );
}

function eventKind(type) {
  switch (type) {
    case "run.started":
      return "start";
    case "tool.proposed":
      return "tool-proposed";
    case "approval.requested":
      return "approval-requested";
    case "approval.decided":
      return "approval-decided";
    case "tool.executed":
      return "tool-executed";
    case "receipt.stored":
      return "receipt";
    case "budget.tick":
      return "budget-tick";
    case "run.ended":
      return "run-ended";
    case "policy.decision":
      return "policy";
    case "standing_rule":
      return "standing-rule";
    case "approval.expired":
    case "approval.withdrawn":
      return "approval-terminal";
    case "run.interrupted":
      return "run-interrupted";
    case "persistent.step":
      return "persistent-step";
    case "verification.check":
      return "verification-check";
    default:
      return "record";
  }
}

function nextSeq(record) {
  return num(record.run_seq);
}

function receiptOf(record) {
  if (record.type === "tool.executed" || record.type === "receipt.stored") {
    const receipt = record.payload?.receipt;
    if (receipt && typeof receipt === "object" && receipt.tool_call_id) return receipt;
  }
  return null;
}

function buildIndexes(events, toolCalls) {
  const receiptsByTool = new Map();
  const requests = new Map();
  const decisions = new Map();
  const byProposedSeq = new Map();
  for (const event of events) {
    const payload = event.payload || {};
    const seq = nextSeq(event);
    if (event.type === "tool.executed" || event.type === "receipt.stored") {
      const receipt = receiptOf(event);
      if (receipt) receiptsByTool.set(receipt.tool_call_id, { receipt, seq });
    }
    if (event.type === "approval.requested") requests.set(payload.approval_id, { payload, seq });
    if (event.type === "approval.decided") decisions.set(payload.approval_id, { payload, seq });
  }
  for (const call of toolCalls) byProposedSeq.set(num(call.proposed_run_seq), call);
  return { receiptsByTool, requests, decisions, byProposedSeq };
}

function approvalOf(payload, indexes) {
  const exact = payload?.approval_id ? indexes.requests.get(payload.approval_id) : null;
  return exact ? { ...exact.payload } : null;
}

function appendChunk(items, kind, record, text) {
  const last = items[items.length - 1];
  if (last?.kind === kind && last.seqs[last.seqs.length - 1] === nextSeq(record) - 1) {
    last.seqs.push(nextSeq(record));
    last.text += text;
    return;
  }
  items.push({
    seq: nextSeq(record),
    seqs: [nextSeq(record)],
    kind,
    type: record.type || "unmapped",
    at: record.occurred_at || record.recorded_at || "",
    title: kind === "thought" ? "Thinking" : "Assistant",
    text,
    status: kind === "thought" ? "info" : "done",
  });
}

function eventItem(record, indexes) {
  const payload = record.payload || {};
  const seq = nextSeq(record);
  const base = {
    seq,
    seqs: [seq],
    kind: eventKind(record.type),
    type: record.type,
    at: record.occurred_at || record.recorded_at || "",
    status: "info",
  };
  if (record.type === "run.started") {
    return {
      ...base,
      status: "done",
      title: "Run started",
      text: payload.request_id ? `Request ${payload.request_id}` : "",
      meta: [payload.model, payload.provider].filter(Boolean).join(" · "),
    };
  }
  if (record.type === "tool.proposed") {
    const join = indexes.byProposedSeq.get(seq);
    const request = approvalOf(payload, indexes);
    const decision = request ? indexes.decisions.get(payload.approval_id)?.payload || null : null;
    const joined = join?.approval?.decision ? { decision: join.approval.decision } : null;
    const approval = request || joined ? { request, decision: decision || joined } : null;
    const recorded = indexes.receiptsByTool.get(payload.tool_call_id);
    const denied = recorded?.receipt.kind === "denial" || approval?.decision?.decision === "deny";
    const failed = recorded?.receipt.outcome === "failed";
    return {
      ...base,
      status: denied
        ? "denied"
        : failed
          ? "failed"
          : recorded
            ? "done"
            : approval && !approval.decision?.decision
              ? "waiting"
              : "info",
      title: payload.tool_name || "Tool call",
      text: commandOf(payload.raw_input),
      args: payload.raw_input || {},
      toolCallId: payload.tool_call_id || "",
      approval,
      receiptRef: recorded ? { receipt_id: recorded.receipt.receipt_id, run_seq: recorded.seq } : null,
    };
  }
  if (record.type === "approval.requested") {
    const decision = indexes.decisions.get(payload.approval_id)?.payload || null;
    return {
      ...base,
      status: decision ? (decision.decision === "deny" ? "denied" : "done") : "waiting",
      title: `Approval requested · ${payload.action?.tool || "action"}`,
      text: payload.summary || "",
      approval: { request: payload, decision },
    };
  }
  if (record.type === "approval.decided") {
    const request = indexes.requests.get(payload.approval_id)?.payload || null;
    return {
      ...base,
      status: payload.decision === "deny" ? "denied" : "done",
      title: `Approval ${payload.decision === "deny" ? "denied" : "allowed"}`,
      text: request?.summary || payload.approval_id,
      approval: { request, decision: payload },
    };
  }
  if (record.type === "tool.executed") {
    const receipt = receiptOf(record);
    return {
      ...base,
      status: receipt?.outcome === "failed" ? "failed" : "done",
      title: `Executed ${payload.tool_name || "tool"}`,
      text: payload.result?.output || "",
      meta: [payload.started_at, payload.ended_at].filter(Boolean).join(" → "),
      receipt,
      receiptRef: receipt ? { receipt_id: receipt.receipt_id, run_seq: seq } : null,
    };
  }
  if (record.type === "receipt.stored") {
    const receipt = receiptOf(record);
    return {
      ...base,
      status: receipt?.kind === "denial" ? "denied" : receipt?.outcome === "failed" ? "failed" : "done",
      title: `Receipt · ${receipt?.kind || "recorded"}`,
      receipt,
      receiptRef: receipt ? { receipt_id: receipt.receipt_id, run_seq: seq } : null,
    };
  }
  if (record.type === "budget.tick") {
    const cost = payload.cost || null;
    const known = cost?.pricing_available === true && cost?.computed_usd !== null;
    return {
      ...base,
      status: known ? "info" : "unknown",
      title: known ? `Cost recorded · ${usd(cost.computed_usd)}` : "Cost unknown",
      text: known
        ? `${cost.model || "model"} · ${cost.priced_tokens || 0} priced tokens`
        : `${cost?.unpriced_tokens || 0} tokens could not be priced`,
      cost,
    };
  }
  if (record.type === "run.ended") {
    const interrupted = record.source?.ref === "supervisor:interrupted";
    return {
      ...base,
      status:
        interrupted || payload.stop_reason === "error"
          ? "failed"
          : payload.stop_reason === "cancelled"
            ? "info"
            : "done",
      title: "Run ended",
      text: payload.cost_summary?.pricing_available === false ? "Ended with unknown cost" : "",
      terminalCost: payload.cost_summary || null,
      content: payload.content || "",
      contentMatches: payload.content_matches,
      stopReason: payload.stop_reason || "",
      endedAt: payload.ended_at || "",
    };
  }
  if (record.type === "policy.decision") {
    const decision = payload.decision || {};
    const word = decision.decision === "deny" ? "denied" : decision.decision === "park" ? "parked" : "allowed";
    const rule = decision.matched_rule?.kind ? `${decision.matched_rule.kind.replace(/_/g, " ")}` : "";
    return {
      ...base,
      status: decision.decision === "deny" ? "denied" : decision.decision === "park" ? "waiting" : "done",
      title: `Policy decision: ${word}`,
      text: [decision.explanation, rule ? `Matched rule kind: ${rule}` : ""].filter(Boolean).join(" · "),
      policy: decision,
      approvalId: payload.approval_id || null,
    };
  }
  if (record.type === "standing_rule") {
    const event = payload.event || "event";
    return {
      ...base,
      status: event === "refused" || event === "revoked" ? "denied" : "done",
      title: `Standing rule ${event}`,
      text: [payload.action_class, payload.scope?.kind ? `${payload.scope.kind} ${payload.scope.value || ""}` : ""]
        .filter(Boolean)
        .join(" · "),
      ruleId: payload.rule_id || null,
    };
  }
  if (record.type === "approval.expired" || record.type === "approval.withdrawn") {
    return {
      ...base,
      title: record.type === "approval.expired" ? "Approval expired" : "Approval withdrawn",
      text: payload.reason || "",
    };
  }
  if (record.type === "run.interrupted") {
    return { ...base, status: "failed", title: "Run interrupted", text: payload.detail || "" };
  }
  if (record.type === "persistent.step") {
    const text = [payload.state_chaining, payload.store ? "stored" : "stateless"].filter(Boolean).join(" · ");
    return { ...base, status: payload.completed ? "done" : "failed", title: `Persistent step · turn ${payload.turn || 0}`, text };
  }
  if (record.type === "verification.check") {
    const text = [payload.basis, payload.summary].filter(Boolean).join(" · ");
    return { ...base, status: payload.passed ? "done" : "failed", title: `Verification ${payload.passed ? "passed" : "failed"} · attempt ${payload.attempt || 0}`, text };
  }
  return { ...base, title: `Record · ${record.type}`, text: record.reason || "" };
}

function policyItem(record) {
  const raw = record.raw || {};
  const decision = raw.decision || null;
  const seq = nextSeq(record);
  if (!decision) {
    return {
      seq,
      seqs: [seq],
      kind: "policy",
      type: "unmapped",
      source: "hutch:policy",
      at: record.recorded_at || "",
      status: raw.state === "denied" ? "denied" : "info",
      title: `Policy record · ${raw.state || "state"}`,
      text: raw.reason || record.reason || "",
    };
  }
  return {
    seq,
    seqs: [seq],
    kind: "policy",
    type: "unmapped",
    source: "hutch:policy",
    at: record.recorded_at || "",
    status: decision.decision === "deny" ? "denied" : decision.decision === "park" ? "waiting" : "done",
    title: `Policy ${decision.decision} · ${decision.reason_code || ""}`,
    text: decision.explanation || record.reason || "",
    policy: decision,
    approvalId: raw.approval_id || null,
  };
}

function unmappedItem(record) {
  if (record.source === "hutch:policy") return policyItem(record);
  if (record.source === "hutch:scheduler") {
    const raw = record.raw || {};
    const schedule = raw.schedule || {};
    const seq = nextSeq(record);
    const reason = record.reason === "schedule run" ? "Scheduled run" : "Triggered run";
    const text =
      record.reason === "schedule run"
        ? `Scheduled for ${raw.scheduled_for_local || raw.scheduled_for || "an unrecorded time"} · ${schedule.expression || ""} (${schedule.timezone || "UTC"})`
        : `${raw.trigger_kind || "trigger"} · ${raw.fired_at || ""}`;
    return { seq, seqs: [seq], kind: "record", type: "unmapped", source: "hutch:scheduler", at: record.recorded_at || "", status: "info", title: reason, text };
  }
  if (record.source === "supervisor") {
    const raw = record.raw || {};
    const seq = nextSeq(record);
    return { seq, seqs: [seq], kind: "record", type: "unmapped", source: "supervisor", at: record.recorded_at || "", status: raw.state === "failed" || raw.state === "interrupted" ? "failed" : "info", title: `Engine ${raw.state || "state"}`, text: raw.detail || record.reason || "" };
  }
  const update = record.raw?.params?.update;
  const seq = nextSeq(record);
  if (!update) {
    return {
      seq,
      seqs: [seq],
      kind: "record",
      type: "unmapped",
      source: record.source || "store",
      at: record.recorded_at || "",
      status: "info",
      title: record.reason || "Record",
      text: "",
    };
  }
  if (isTurnCancelled(update)) {
    return {
      seq,
      seqs: [seq],
      kind: "record",
      type: "unmapped",
      source: record.source || "store",
      at: record.recorded_at || "",
      status: "info",
      title: "Turn cancelled",
      text: "The run was stopped at your request.",
      toolCallId: update.toolCallId || "",
    };
  }
  if (update.sessionUpdate === "agent_message_chunk") {
    return { chunk: "message", text: update.content?.text || "", seq };
  }
  if (update.sessionUpdate === "agent_thought_chunk") {
    return { chunk: "thought", text: update.content?.text || "", seq };
  }
  return {
    seq,
    seqs: [seq],
    kind: "record",
    type: "unmapped",
    source: record.source || "store",
    at: record.recorded_at || "",
    status: "info",
    title: `Update · ${update.sessionUpdate || "record"}`,
    text: update.title || update.name || update.status || "",
    toolCallId: update.toolCallId || "",
  };
}

export function recordItems(records, events, toolCalls) {
  const indexes = buildIndexes(events, toolCalls);
  const items = [];
  for (const record of records) {
    if (record.record_kind === "unmapped") {
      const value = unmappedItem(record);
      if (value.chunk) appendChunk(items, value.chunk, record, value.text);
      else items.push(value);
    } else {
      items.push(eventItem(record, indexes));
    }
  }
  return items;
}
