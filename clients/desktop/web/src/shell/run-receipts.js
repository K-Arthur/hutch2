import { stateLabel } from "./run-receipts-shared.js";
import { bySeq, recordItems } from "./run-receipts-items.js";

export { moneyText, short, stateLabel, usd } from "./run-receipts-shared.js";

function uniqueReceipts(items) {
  const seen = new Set();
  return items.filter((item) => {
    if (!item.receipt?.receipt_id) return false;
    if (seen.has(item.receipt.receipt_id)) return false;
    seen.add(item.receipt.receipt_id);
    return true;
  });
}

function millisBetween(start, end) {
  const left = Date.parse(start);
  const right = Date.parse(end);
  if (Number.isNaN(left) || Number.isNaN(right) || right < left) return null;
  return right - left;
}

function summarize(items, detail) {
  const run = detail.run || {};
  const events = detail.events || [];
  const ended = events.find((event) => event.type === "run.ended")?.payload || {};
  const ticks = items.filter((item) => item.kind === "budget-tick");
  const unknownTicks = ticks.filter(
    (item) => item.cost?.pricing_available !== true || item.cost?.computed_usd === null,
  );
  const actions = items.filter((item) => item.kind === "tool-proposed");
  const receipts = uniqueReceipts(items);
  const missing = actions.filter((item) => !item.receiptRef);
  const startedAt =
    events.find((event) => event.type === "run.started")?.occurred_at || run.created_at || "";
  const endedAt = ended.ended_at || run.ended_at || "";
  const total = run.cost || { known: false, amount_usd: null, basis: "unknown" };
  let costNote = "The store reports the total as unknown.";
  if (total.known === true) {
    costNote = `Computed by the store from ${ticks.length} cost record${ticks.length === 1 ? "" : "s"}.`;
  } else if (ticks.length === 0) {
    costNote = "No cost was recorded for this run.";
  } else if (unknownTicks.length > 0) {
    costNote = `${unknownTicks.length} cost record${unknownTicks.length === 1 ? " could" : "s could"} not be priced. The total is unknown, not zero.`;
  }
  return {
    run,
    prompt: run.prompt || "",
    items,
    summary: {
      state: run.state || "unknown",
      label: stateLabel(run.state),
      terminal: Boolean(run.terminal),
      stopReason: run.stop_reason || null,
      startedAt,
      endedAt,
      workingMs: millisBetween(startedAt, endedAt),
      records: items.reduce((count, item) => count + item.seqs.length, 0),
      actions: actions.length,
      approvals: items.filter((item) => item.kind === "approval-requested").length,
      policyRecords: items.filter((item) => item.kind === "policy").length,
      receipts: receipts.length,
      missingReceipts: missing.length,
      costRecords: ticks.length,
      unknownCostRecords: unknownTicks.length,
      pricedTokens: ticks.reduce((sum, item) => sum + Number(item.cost?.priced_tokens || 0), 0),
      unpricedTokens: ticks.reduce((sum, item) => sum + Number(item.cost?.unpriced_tokens || 0), 0),
      total,
      totalNote: costNote,
      terminalCost: ended.cost_summary || null,
      contentMatches: ended.content_matches,
      finalContent: ended.content || "",
      hasMessages: items.some((item) => item.kind === "message" && item.text.trim()),
      model: run.model || "",
      provider: run.provider || "",
      backend: run.backend || "",
      executionMode: run.execution_mode || "standard",
      verification: ended.verification || run.verification || null,
      persistentSteps: ended.persistent_steps ?? run.persistent_state?.steps ?? null,
      botId: run.bot_id || "",
      sessionId: run.session_id || null,
    },
  };
}

export function buildReceipts(detail) {
  const events = detail?.events || [];
  const unmapped = detail?.unmapped || [];
  const records = [...events, ...unmapped].sort(bySeq);
  const items = recordItems(records, events, detail?.tool_calls || []);
  return summarize(items, detail || {});
}

export function flattenSequences(items) {
  return items.flatMap((item) => item.seqs);
}
