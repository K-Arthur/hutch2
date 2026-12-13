import { escapeHtml, icon, stateBadge } from "../util.js";
import { moneyText, short, stateLabel, usd } from "../run-receipts.js";

const STATUS_BADGE = {
  completed: ["finished", "Finished"],
  cancelled: ["finished", "Cancelled"],
  interrupted: ["failed", "Interrupted"],
  failed: ["failed", "Failed"],
  waiting_approval: ["waiting", "Waiting on you"],
  running: ["running", "Running"],
  starting: ["running", "Starting"],
};

export function stateBadgeFor(state) {
  const [badge, label] = STATUS_BADGE[state] || ["idle", stateLabel(state)];
  return stateBadge(badge, label);
}

function statusIcon(status) {
  if (status === "done") return icon("check", "xs");
  if (status === "denied") return icon("x", "xs");
  if (status === "failed" || status === "unknown") return icon("alert", "xs");
  if (status === "waiting") return icon("clock", "xs");
  return icon("info", "xs");
}

function seqLabel(item) {
  if (item.seqs.length === 1) return `#${item.seq}`;
  return `#${item.seqs[0]}–${item.seqs[item.seqs.length - 1]}`;
}

export function timeText(value) {
  if (!value) return "Not recorded";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString([], {
    weekday: "short",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

export function durationText(ms) {
  if (ms === null || ms === undefined) return "Not recorded";
  if (ms < 1000) return `${ms} ms`;
  if (ms < 60000) return `${(ms / 1000).toFixed(1)}s`;
  const minutes = Math.floor(ms / 60000);
  const seconds = Math.round((ms % 60000) / 1000);
  return `${minutes}m ${seconds}s`;
}

export function kv(label, value) {
  return `<div class="receipt-kv"><span>${escapeHtml(label)}</span><span>${escapeHtml(value)}</span></div>`;
}

function jsonText(value) {
  if (typeof value === "string") return value;
  try {
    return JSON.stringify(value ?? {}, null, 2);
  } catch {
    return String(value ?? "");
  }
}

function receiptBadge(receipt) {
  if (receipt.kind === "denial") return `<hutch-badge tone="error" label="Denial receipt"></hutch-badge>`;
  if (receipt.outcome === "failed") return `<hutch-badge tone="error" label="Failed receipt"></hutch-badge>`;
  return `<hutch-badge tone="neutral" label="Execution receipt"></hutch-badge>`;
}

function receiptBody(receipt) {
  const fields = [
    ["Receipt id", receipt.receipt_id],
    ["Kind", receipt.kind],
    ["Outcome", receipt.outcome],
    ["Source form", receipt.source_form],
    ["Tool call", receipt.tool_call_id],
    ["Approval", receipt.approval_id || "None"],
    ["Command", receipt.command || "None"],
    ["Target", receipt.target || "None"],
    ["Recorded", timeText(receipt.recorded_at)],
  ];
  return `<div class="receipt-fields">${fields
    .map(([label, value]) => kv(label, value))
    .join("")}</div>
    ${
      receipt.output
        ? `<pre class="receipt-output">${escapeHtml(short(receipt.output))}</pre>`
        : `<p class="receipt-none">No output recorded.</p>`
    }
    ${
      receipt.output_truncated
        ? `<p class="receipt-note">The store marks this output as shortened.</p>`
        : ""
    }`;
}

function receiptCard(item) {
  if (!item.receipt) {
    return `<div class="receipt-card"><p class="receipt-none">This record carries no receipt.</p></div>`;
  }
  return `<div class="receipt-card" data-receipt-id="${escapeHtml(item.receipt.receipt_id)}">
    <div class="receipt-card-head">${receiptBadge(item.receipt)}<span class="receipt-card-title">${escapeHtml(
      item.title || `Receipt ${item.receipt.receipt_id}`,
    )}</span></div>
    ${receiptBody(item.receipt)}
  </div>`;
}

function approvalCard(item) {
  const request = item.approval?.request || null;
  const decision = item.approval?.decision || null;
  const action = request?.action || {};
  const target = request?.target || {};
  const rows = request
    ? [
        ["Action", [action.class, action.tool].filter(Boolean).join(" · ")],
        ["Target", [target.kind, target.value].filter(Boolean).join(" · ")],
        ["Command", request.command || "None"],
        ["Summary", request.summary || "None"],
        ["Cost so far", moneyText(request.cost_so_far)],
        ["Options", (request.options || []).join(", ") || "None"],
        ["Expires", timeText(request.expires_at)],
      ]
    : [["Approval", decision?.approval_id || "Not in this run"]];
  const decided = decision
    ? `<div class="receipt-decision" data-decision="${escapeHtml(decision.decision || "")}">
        <span>${escapeHtml(decision.decision === "deny" ? "Denied" : "Allowed")}</span>
        <span>${escapeHtml(decision.option_id || "")} · ${escapeHtml(decision.decided_by || "unknown")}</span>
        <span>${escapeHtml(timeText(decision.decided_at))}</span>
      </div>`
    : `<p class="receipt-none">No decision recorded in this run.</p>`;
  return `<div class="receipt-card">
    <div class="receipt-card-head">${
      decision?.decision === "deny"
        ? `<hutch-badge tone="error" label="Denied"></hutch-badge>`
        : decision
          ? `<hutch-badge tone="success" label="Allowed"></hutch-badge>`
          : `<hutch-badge state="waiting" label="No decision"></hutch-badge>`
    }<span class="receipt-card-title">${escapeHtml(item.title)}</span></div>
    <div class="receipt-fields">${rows.map(([label, value]) => kv(label, value)).join("")}</div>
    ${decided}
  </div>`;
}

function policyCard(item) {
  const policy = item.policy;
  if (!policy) {
    return `<div class="receipt-card"><p class="receipt-none">${escapeHtml(item.text || "Policy record")}</p></div>`;
  }
  const rule = policy.matched_rule
    ? [policy.matched_rule.kind, policy.matched_rule.id].filter(Boolean).join(" · ")
    : "None";
  const rows = [
    ["Decision", policy.decision],
    ["Reason", policy.reason_code],
    ["Rule", rule],
    [
      "Approval",
      policy.approval?.required ? `Required · ${(policy.approval.options || []).join(", ")}` : "Not required",
    ],
    ["Profile", policy.effective_profile ? `${policy.effective_profile.tier} · narrows only` : "None"],
    [
      "Decision receipt",
      policy.receipt?.recorded
        ? policy.receipt.event_id
          ? `Recorded · ${policy.receipt.event_id}`
          : "Recorded; event id not stored"
        : "Not recorded",
    ],
  ];
  return `<div class="receipt-card">
    <div class="receipt-card-head"><hutch-badge tone="${
      policy.decision === "deny" ? "error" : policy.decision === "park" ? "warning" : "neutral"
    }" label="Policy ${escapeHtml(policy.decision)}"></hutch-badge><span class="receipt-card-title">${escapeHtml(
      item.text || "Policy decision",
    )}</span></div>
    <div class="receipt-fields">${rows.map(([label, value]) => kv(label, value)).join("")}</div>
  </div>`;
}

function costCard(item) {
  const cost = item.cost || {};
  const known = cost.pricing_available === true && cost.computed_usd !== null;
  const rows = [
    ["Cost", known ? usd(cost.computed_usd) : "Unknown"],
    ["Basis", cost.basis || "unknown"],
    ["Model", cost.model || "Unknown"],
    ["Provider", cost.provider || "Unknown"],
    ["Priced tokens", String(cost.priced_tokens || 0)],
    ["Unpriced tokens", String(cost.unpriced_tokens || 0)],
    ["Reconciliation", cost.reconciliation || "unavailable"],
  ];
  return `<div class="receipt-card${known ? "" : " receipt-unknown"}">
    <div class="receipt-card-head"><hutch-badge tone="${known ? "neutral" : "warning"}" label="${
      known ? "Cost recorded" : "Cost unknown"
    }"></hutch-badge><span class="receipt-card-title">${escapeHtml(item.title)}</span></div>
    <div class="receipt-fields">${rows.map(([label, value]) => kv(label, value)).join("")}</div>
    <p class="receipt-note">${
      known
        ? "This is the store's computed figure for this record."
        : "Unknown is not zero. The store could not price these tokens."
    }</p>
  </div>`;
}

function endedCard(item, summary) {
  const terminal = summary.terminalCost;
  const rows = [
    ["Terminal state", summary.label],
    ["Store state", summary.state],
    ["Stop reason", item.stopReason || summary.stopReason || "Not recorded"],
    ["Ended", timeText(item.endedAt || summary.endedAt)],
  ];
  if (terminal) {
    rows.push(["Ended total", terminal.pricing_available ? usd(terminal.run_total_usd) : "Unknown"]);
    rows.push(["Ended unpriced tokens", String(terminal.unpriced_tokens || 0)]);
  }
  const content =
    !summary.hasMessages && item.content
      ? `<div class="receipt-final"><h3>Final content</h3><p>${escapeHtml(short(item.content))}</p></div>`
      : "";
  return `<div class="receipt-card${
    summary.state === "failed" || summary.state === "interrupted" ? " receipt-unknown" : ""
  }">
    <div class="receipt-card-head">${stateBadgeFor(summary.state)}<span class="receipt-card-title">${escapeHtml(
      item.title,
    )}</span></div>
    <div class="receipt-fields">${rows.map(([label, value]) => kv(label, value)).join("")}</div>
    ${
      item.contentMatches === false
        ? `<p class="receipt-note receipt-mismatch">The streamed text and the final transcript disagree. The store keeps the check result; the transcript is authoritative.</p>`
        : ""
    }
    ${content}
  </div>`;
}

function toolCard(item) {
  const status =
    item.status === "denied"
      ? "denied"
      : item.status === "failed"
        ? "failed"
        : item.status === "waiting"
          ? "waiting"
          : item.status === "done"
            ? "executed"
            : "proposed";
  const approval = item.approval
    ? item.approval.decision?.decision
      ? `Decision: ${item.approval.decision.decision}`
      : "Waiting on you. The approvals inbox records the decision."
    : "";
  const receipt = item.receiptRef
    ? `<p class="receipt-note">Receipt ${escapeHtml(item.receiptRef.receipt_id)} recorded at sequence ${item.receiptRef.run_seq}.</p>`
    : `<p class="receipt-missing">No receipt recorded for this action.</p>`;
  return `<hutch-tool-card tool="${escapeHtml(item.title)}" status="${escapeHtml(status)}" command="${escapeHtml(
    short(item.text, 400),
  )}" args="${escapeHtml(short(jsonText(item.args), 2000))}" output="${escapeHtml(
    short(item.content || "", 2000),
  )}" approval="${escapeHtml(approval)}"></hutch-tool-card>${receipt}`;
}

function messageCard(item, summary) {
  if (item.kind === "thought") {
    return `<div class="receipt-thought"><span>${escapeHtml(item.title)}</span><p>${escapeHtml(
      short(item.text),
    )}</p></div>`;
  }
  return `<hutch-bubble kind="assistant" author="${escapeHtml(summary.botId || "Hutch")}" resident="capsule" state="idle"><span class="bubble-text">${escapeHtml(
    item.text,
  )}</span></hutch-bubble>`;
}

function recordCard(item) {
  return `<div class="receipt-record"><div class="receipt-record-head"><hutch-badge tone="neutral" label="Record"></hutch-badge><span>${escapeHtml(
    item.title,
  )}</span></div>${item.text ? `<p>${escapeHtml(item.text)}</p>` : ""}</div>`;
}

function itemBody(item, summary) {
  if (item.kind === "tool-proposed") return toolCard(item);
  if (item.kind === "tool-executed" || item.kind === "receipt") return receiptCard(item);
  if (item.kind === "approval-requested" || item.kind === "approval-decided") return approvalCard(item);
  if (item.kind === "policy") return policyCard(item);
  if (item.kind === "budget-tick") return costCard(item);
  if (item.kind === "run-ended") return endedCard(item, summary);
  if (item.kind === "message" || item.kind === "thought") return messageCard(item, summary);
  if (item.kind === "start") {
    return `<div class="receipt-record"><div class="receipt-record-head"><hutch-badge tone="neutral" label="Start"></hutch-badge><span>${escapeHtml(
      item.title,
    )}</span></div><p>${escapeHtml(item.meta || item.text || "The run began.")}</p></div>`;
  }
  return recordCard(item);
}

export function renderItem(item, summary) {
  return `<li class="receipt-step" data-receipt-item data-seqs="${item.seqs.join(",")}" data-kind="${escapeHtml(
    item.kind,
  )}" data-status="${escapeHtml(item.status)}" aria-label="Sequence ${item.seq}: ${escapeHtml(item.title)}">
    <div class="receipt-step-seq">${escapeHtml(seqLabel(item))}</div>
    <div class="receipt-step-icon" data-status="${escapeHtml(item.status)}">${statusIcon(item.status)}</div>
    <div class="receipt-step-body">${itemBody(item, summary)}</div>
  </li>`;
}
