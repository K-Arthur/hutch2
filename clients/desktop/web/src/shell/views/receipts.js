import { escapeHtml } from "../util.js";
import { emptyState, pageHeader } from "../rows.js";
import { moneyText, usd } from "../run-receipts.js";
import { durationText, kv, renderItem, stateBadgeFor, timeText } from "./receipt-cards.js";

function replayBar() {
  return `<div class="receipt-replay" data-replay>
    <button class="row-action" type="button" data-action="replay-start">Replay</button>
    <button class="row-action" type="button" data-action="replay-back" disabled>Back</button>
    <button class="row-action" type="button" data-action="replay-step" disabled>Step</button>
    <button class="row-action" type="button" data-action="replay-all" disabled>Show all</button>
    <span class="receipt-replay-status" data-replay-status aria-live="polite">Showing the whole record.</span>
    <p class="receipt-note">Replay steps through the recorded events at your pace. It does not re-execute anything.</p>
  </div>`;
}

function accessRows(items) {
  const counts = new Map();
  for (const item of items.filter((entry) => entry.kind === "tool-proposed")) {
    const current = counts.get(item.title) || { actions: 0, receipts: 0 };
    current.actions += 1;
    if (item.receiptRef) current.receipts += 1;
    counts.set(item.title, current);
  }
  if (counts.size === 0) return `<p class="receipt-none">No tool actions recorded.</p>`;
  return [...counts.entries()]
    .map(
      ([name, count]) =>
        `<div class="receipt-access"><span>${escapeHtml(name)}</span><span>${count.actions} action${
          count.actions === 1 ? "" : "s"
        } · ${count.receipts} receipt${count.receipts === 1 ? "" : "s"}</span></div>`,
    )
    .join("");
}

function panel(receipts) {
  const summary = receipts.summary;
  const rows = [
    ["Started", timeText(summary.startedAt)],
    ["Working time", durationText(summary.workingMs)],
    ["Records", String(summary.records)],
    ["Actions", String(summary.actions)],
    ["Approvals", String(summary.approvals)],
    ["Receipts", `${summary.receipts} recorded · ${summary.missingReceipts} missing`],
    ["Tokens", `${summary.pricedTokens} priced · ${summary.unpricedTokens} unpriced`],
    ["Total cost", moneyText(summary.total)],
    [
      "Execution",
      summary.executionMode === "persistent"
        ? `Persistent${summary.persistentSteps != null ? ` · ${summary.persistentSteps} step${summary.persistentSteps === 1 ? "" : "s"}` : ""}`
        : "Standard",
    ],
    [
      "Verification",
      summary.verification
        ? `${summary.verification.verified ? "Verified" : "Not verified"} · ${summary.verification.basis || "unknown"} · ${summary.verification.attempts ?? 0} attempt${summary.verification.attempts === 1 ? "" : "s"}`
        : "Not required",
    ],
    [
      "Terminal summary",
      summary.terminalCost
        ? summary.terminalCost.pricing_available
          ? usd(summary.terminalCost.run_total_usd)
          : "Unknown"
        : "Not recorded",
    ],
  ];
  return `<aside class="receipts-panel" aria-label="Run receipts">
    <div class="receipts-panel-head"><h2>Receipts</h2><span>${escapeHtml(receipts.run?.id || "")}</span></div>
    <div class="receipts-panel-status">${stateBadgeFor(summary.state)}<span>${escapeHtml(
      summary.label,
    )} · ${escapeHtml(timeText(summary.endedAt))}</span></div>
    <div class="receipt-fields">${rows.map(([label, value]) => kv(label, value)).join("")}</div>
    <p class="receipt-cost-note${summary.total.known === true ? "" : " unknown"}" data-total-note>${escapeHtml(
      summary.totalNote,
    )}</p>
    <div class="receipts-panel-section"><h3>Where it ran</h3><p>${escapeHtml(
      [summary.model, summary.provider, summary.backend].filter(Boolean).join(" · ") || "Not recorded",
    )}</p><p class="receipt-note">Bot ${escapeHtml(summary.botId || "unknown")}${
      summary.sessionId ? ` · session ${escapeHtml(summary.sessionId)}` : ""
    }</p></div>
    <div class="receipts-panel-section"><h3>Access used</h3>${accessRows(receipts.items)}</div>
    <p class="receipts-panel-foot">Every step has a receipt. Replay runs the same steps against the record, not the world.</p>
  </aside>`;
}

export function renderReceipts(receipts) {
  const summary = receipts.summary;
  const items = receipts.items.length
    ? receipts.items.map((item) => renderItem(item, summary)).join("")
    : `<li class="receipt-step"><div class="receipt-step-body">${emptyState(
        "No records in this run",
        "The store has no mapped or unmapped records for this run yet.",
      )}</div></li>`;
  return `<section class="receipts-view" data-receipts-view data-run-id="${escapeHtml(
    receipts.run?.id || "",
  )}" data-run-state="${escapeHtml(summary.state)}">
    <header class="receipts-head">
      <div class="receipts-head-main">
        <p class="receipts-eyebrow">Receipts · ${escapeHtml(receipts.run?.id || "")}</p>
        <h1 class="view-title" tabindex="-1">${escapeHtml(receipts.prompt || "A finished run")}</h1>
        <div class="receipts-head-meta">${stateBadgeFor(summary.state)}<span>${escapeHtml(
          summary.label,
        )}</span><span>${escapeHtml(timeText(summary.endedAt))}</span></div>
      </div>
      <div class="receipts-head-actions">
        <a class="row-action" href="#/runs">All receipts</a>
        <a class="row-action" href="#/activity">Activity</a>
      </div>
    </header>
    <div class="receipts-layout">
      <div class="receipts-thread">
        <div class="receipts-prompt"><hutch-bubble kind="user"><span class="bubble-text">${escapeHtml(
          receipts.prompt,
        )}</span></hutch-bubble></div>
        ${replayBar()}
        <ol class="receipt-steps" data-receipt-steps>${items}</ol>
      </div>
      ${panel(receipts)}
    </div>
  </section>`;
}

export function renderRunList(runs, error = "") {
  if (error) {
    return `<div class="view-narrow">${pageHeader(
      "Receipts",
      "Finished runs, read from the transcript store.",
    )}${emptyState("Receipts could not be read", error)}</div>`;
  }
  const rows = (runs || []).map((run) => {
    const cost = run.cost?.known === true ? moneyText(run.cost) : "Cost unknown";
    return `<a class="receipt-run" href="#/runs/${encodeURIComponent(run.id)}" data-run-id="${escapeHtml(
      run.id,
    )}">
      ${stateBadgeFor(run.state)}
      <span class="receipt-run-main">
        <span class="receipt-run-title">${escapeHtml(run.prompt || "Untitled run")}</span>
        <span class="receipt-run-meta">${escapeHtml(run.model || "model unknown")} · ${escapeHtml(
          timeText(run.ended_at || run.created_at),
        )} · ${escapeHtml(run.id)}</span>
      </span>
      <span class="receipt-run-cost${run.cost?.known === true ? "" : " unknown"}">${escapeHtml(cost)}</span>
      <span class="row-action">Open</span>
    </a>`;
  });
  return `<div class="view-narrow">${pageHeader(
    "Receipts",
    "Finished runs, read from the transcript store. Every action, its receipt and its cost.",
  )}${
    rows.length
      ? `<div class="receipt-run-list" data-run-list>${rows.join("")}</div>`
      : emptyState("No runs yet", "A finished run appears here with its actions, receipts and cost.")
  }</div>`;
}
