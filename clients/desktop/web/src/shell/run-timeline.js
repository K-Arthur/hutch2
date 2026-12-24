const MAX_OUTPUT = 4000;

export function stateOf(run, cancelling) {
  if (!run) return { state: "running", label: "Running", badge: "running" };
  if (cancelling && !run.terminal && run.state !== "cancelled") {
    return { state: "cancelling", label: "Cancelling", badge: "running" };
  }
  switch (run.state) {
    case "starting":
      return { state: "running", label: "Starting", badge: "running" };
    case "running":
      return { state: "running", label: "Running", badge: "running" };
    case "waiting_approval":
      return { state: "waiting", label: "Waiting on you", badge: "waiting" };
    case "interrupted":
      return { state: "interrupted", label: "Interrupted", badge: "failed" };
    case "completed":
      return { state: "finished", label: "Finished", badge: "finished" };
    case "cancelled":
      return { state: "stopped", label: "Stopped by you", badge: "finished" };
    case "failed":
      return { state: "failed", label: "Failed", badge: "failed" };
    default:
      return { state: "running", label: "Running", badge: "running" };
  }
}

export function costLabel(cost) {
  if (!cost || cost.known !== true || cost.amount_usd === null || cost.amount_usd === undefined) {
    return "Cost unknown";
  }
  return `$${Number(cost.amount_usd).toFixed(8)}`;
}

export function short(text, limit = MAX_OUTPUT) {
  const value = String(text ?? "");
  return value.length > limit ? `${value.slice(0, limit)}…` : value;
}

function isTurnCancelled(update) {
  return (
    update?.sessionUpdate === "tool_call" &&
    update?.name === "turn-cancelled" &&
    update?.kind === "think" &&
    String(update?.toolCallId || "").startsWith("turn-cancelled-")
  );
}

function commandOf(input) {
  if (!input || typeof input !== "object") return "";
  return input.command || input.url || input.path || "";
}

function rawToolUpdate(update, items, tools) {
  const id = update.toolCallId || update.tool_call_id || "";
  if (!id) return;
  let tool = tools.get(id);
  if (!tool) {
    tool = {
      kind: "tool",
      id,
      name: update.name || update.title || "tool",
      args: update.rawInput || {},
      command: commandOf(update.rawInput),
      output: "",
      status: "proposed",
      approval: "",
    };
    tools.set(id, tool);
    items.push(tool);
  }
  if (update.name) tool.name = update.name;
  if (update.rawInput) {
    tool.args = update.rawInput;
    tool.command = commandOf(update.rawInput);
  }
  const status = String(update.status || "");
  if (status === "pending") tool.status = "waiting";
  else if (status === "in_progress") tool.status = "running";
  else if (status === "completed") tool.status = "executed";
  else if (status === "failed") tool.status = "failed";
  if (update.rawOutput) tool.output = String(update.rawOutput);
  if (!tool.output && Array.isArray(update.content)) {
    tool.output = update.content
      .map((item) => item?.content?.text || "")
      .filter(Boolean)
      .join("\n");
  }
}

export function buildTimeline({ prompt, records, toolCalls, terminal, waiting, rawOnly = false }) {
  const items = [{ kind: "user", text: prompt || "" }];
  let assistant = null;
  const open = () => {
    if (!assistant) {
      assistant = { kind: "assistant", text: "", streaming: !terminal };
      items.push(assistant);
    }
    return assistant;
  };
  const close = () => {
    assistant = null;
  };
  const tools = new Map();
  let ended = null;
  for (const record of records) {
    const payload = record.payload || {};
    if (record.record_kind === "unmapped") {
      const update = record.raw?.params?.update;
      if (!update) continue;
      if (update.sessionUpdate === "agent_message_chunk") {
        open().text += update.content?.text || "";
      } else if (isTurnCancelled(update)) {
        close();
        items.push({
          kind: "system",
          event: "turn-cancelled",
          text: "Turn cancelled. The engine stopped this turn at your request.",
        });
      } else if (
        rawOnly &&
        (update.sessionUpdate === "tool_call" || update.sessionUpdate === "tool_call_update")
      ) {
        close();
        rawToolUpdate(update, items, tools);
      }
      continue;
    }
    if (record.type === "tool.proposed") {
      close();
      const payload = record.payload || {};
      const tool = {
        kind: "tool",
        id: payload.tool_call_id || "",
        name: payload.tool_name || "tool",
        args: payload.raw_input || {},
        command: commandOf(payload.raw_input),
        output: "",
        status: "proposed",
        approval: "",
      };
      tools.set(tool.id, tool);
      items.push(tool);
    } else if (record.type === "tool.executed" || record.type === "receipt.stored") {
      const payload = record.payload || {};
      const receipt = payload.receipt || {};
      const id = receipt.tool_call_id || payload.tool_call_id || "";
      let tool = tools.get(id);
      if (!tool) {
        tool = {
          kind: "tool",
          id,
          name: payload.tool_name || "tool",
          args: {},
          command: "",
          output: "",
          status: "executed",
          approval: "",
        };
        tools.set(id, tool);
        items.push(tool);
      }
      tool.status =
        receipt.kind === "denial"
          ? "denied"
          : receipt.outcome === "failed"
            ? "failed"
            : "executed";
      tool.output = receipt.output || payload.result?.output || tool.output;
    } else if (record.type === "persistent.step") {
      close();
      items.push({
        kind: "system",
        event: "persistent-step",
        text: `Persistent step ${payload.turn || 0}: ${payload.completed ? "turn complete" : "turn stopped"}`,
      });
    } else if (record.type === "verification.check") {
      close();
      items.push({
        kind: "system",
        event: "verification-check",
        text: `Verification attempt ${payload.attempt || 0}: ${
          payload.passed ? "passed" : "failed"
        } (${payload.basis || "unknown"}) · ${payload.summary || ""}`,
      });
    } else if (record.type === "run.ended") {
      ended = record.payload || {};
    }
  }
  for (const tool of tools.values()) {
    const join = (toolCalls || []).find((call) => call.tool_call_id === tool.id);
    if (!join) continue;
    if (join.receipt) {
      tool.status =
        join.receipt.kind === "denial"
          ? "denied"
          : join.receipt.outcome === "failed"
            ? "failed"
            : "executed";
      tool.output = tool.output || join.receipt.output || "";
    }
    if (join.approval && join.approval.decision === null && waiting) {
      tool.status = "waiting";
      tool.approval = "Waiting on you. Decisions arrive with the approvals inbox.";
    } else if (join.approval?.decision) {
      tool.approval = `Approval: ${join.approval.decision}`;
    }
  }
  const endedText = ended?.content || "";
  if (endedText && !items.some((item) => item.kind === "assistant" && item.text)) {
    open().text = endedText;
  }
  if (endedText && ended?.content_matches === false) {
    items.push({
      kind: "system",
      event: "content-mismatch",
      text: "The streamed text and the final transcript disagree. The difference is kept as a check result; the transcript content is authoritative.",
    });
  }
  if (!terminal && !items.some((item) => item.kind === "assistant")) open();
  for (const item of items) if (item.kind === "assistant") item.streaming = !terminal;
  return items;
}
