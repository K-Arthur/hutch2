import { escapeHtml, stateBadge } from "./util.js";

export const STATE_WORDS = {
  pending: "Waiting on you",
  approved: "Approved",
  denied: "Denied",
  expired: "Expired",
  withdrawn: "Withdrawn",
};

export function stateWord(state) {
  return STATE_WORDS[state] || state || "Unknown";
}

function timeText(value) {
  if (!value) return "an unrecorded time";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return String(value);
  return date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

function expiryText(card) {
  if (card.state && card.state !== "pending") return stateWord(card.state);
  if (!card.expires_at) return "Expiry not recorded";
  const date = new Date(card.expires_at);
  if (Number.isNaN(date.getTime())) return `Expires ${card.expires_at}`;
  return `Expires ${date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`;
}

function previewText(card) {
  const preview = card.what?.preview || card.command || card.summary || "No command or arguments recorded.";
  if (card.summary_truncated) {
    return `${preview}\nSummary truncated by the source; the full tail was not recorded.`;
  }
  return preview;
}

export function approvalCardHtml(card, notice = "", focused = false, practice = false) {
  const why = card.why || {};
  const consequence = card.consequence || {};
  const cost = card.cost || {};
  const recommendation = card.recommendation || {};
  const batching = card.batching || {};
  const state = card.state || "pending";
  const whyMissing = why.missing === true || !why.text;
  const consequenceMissing = consequence.missing === true || !consequence.text;
  const whatMissing = card.what?.missing === true;
  const costKnown = cost.status === "known";
  const recommendationValue = recommendation.supported ? recommendation.label : "none";
  const heading = card.what?.title || "Approval requested";
  return `<div class="approval-card-wrap${focused ? " approval-focused" : ""}" data-approval-card="${escapeHtml(
    card.id,
  )}" data-approval-state="${escapeHtml(state)}" data-batching="${batching.batched ? "batched" : "interrupts"}" data-low-risk="${
    batching.low_risk === true
  }" tabindex="-1"${focused ? ' data-focused="true"' : ""}>
    <div class="approval-meta">
      ${stateBadge(state === "pending" ? "waiting" : "finished", stateWord(state))}
      <span class="approval-tag" data-batch-tag>${escapeHtml(batching.text || "Interrupts now")}</span>
    </div>
    <hutch-approval-card
      approval-id="${escapeHtml(card.id)}"
      variant="inbox"
      title="${escapeHtml(heading)}"
      since="${escapeHtml(state === "pending" ? `Waiting since ${timeText(card.requested_at)}` : stateWord(state))}"
      what="${escapeHtml(card.what?.text || "Not recorded in the store")}"${whatMissing ? " what-missing" : ""}
      target="${escapeHtml(card.target_value || card.summary || card.what?.tool || "the target")}"
      preview="${escapeHtml(previewText(card))}"
      why="${escapeHtml(why.text || "Not recorded in the store")}"${whyMissing ? " why-missing" : ""}
      consequence="${escapeHtml(consequence.text || "Not recorded in the store")}"${
        consequenceMissing ? " consequence-missing" : ""
      }
      cost="${escapeHtml(cost.text || "Not recorded in the store")}"
      cost-known="${costKnown ? "true" : "false"}"
      cost-unknown-label="${escapeHtml(cost.text || "Cost unknown")}"${cost.status === "missing" ? " cost-missing" : ""}
      expires="${escapeHtml(expiryText(card))}"
      recommendation="${escapeHtml(recommendationValue)}"
      reason="${escapeHtml(recommendation.reason || "")}"
      state="${escapeHtml(state)}"
      details="expanded"${practice ? " practice" : ""}${notice ? ` notice="${escapeHtml(notice)}"` : ""}
    ></hutch-approval-card>
  </div>`;
}

export function briefCards(view) {
  if (!view?.cards) return [];
  return view.cards.filter((card) => {
    const batched = card?.batching?.batched === true;
    return batched && (card.state === "pending" || card.state === "expired");
  });
}

export function briefApprovalsHtml(view) {
  const cards = briefCards(view);
  if (!cards.length) return "";
  const rows = cards
    .map((card) => {
      const expired = card.state === "expired";
      const word = expired ? "Expired — cannot be decided" : "Waiting in the morning brief";
      const why = card.why?.reason_code || "policy reason not recorded";
      return `<div class="brief-approval-row" data-brief-approval="${escapeHtml(
        card.id,
      )}" data-approval-state="${escapeHtml(card.state)}">
        <div class="brief-approval-main">
          <span class="brief-approval-state" data-state-word>${escapeHtml(word)}</span>
          <span class="brief-approval-title">${escapeHtml(card.what?.title || "Approval requested")}</span>
          <span class="brief-approval-why">${escapeHtml(why)} · cost: ${escapeHtml(
            card.cost?.text || "not recorded",
          )}</span>
        </div>
        <a class="row-action" href="#/approvals?approval=${encodeURIComponent(card.id)}" data-brief-link="${escapeHtml(
          card.id,
        )}">${expired ? "View card" : "Open card"}</a>
      </div>`;
    })
    .join("");
  return `<section class="brief-approvals" data-brief-approvals data-count="${cards.length}" aria-label="Batched approvals in the morning brief">
    <div class="brief-approvals-head">
      <span class="brief-approvals-title">Morning brief · batched approvals</span>
      <span class="needs-count">${cards.length}</span>
    </div>
    <div class="brief-approvals-list">${rows}</div>
  </section>`;
}

export function batchedFeedCards(view) {
  return briefCards(view).map((card) => {
    const expired = card.state === "expired";
    return {
      id: `approval-${card.id}`,
      type: expired ? "facts" : "waiting",
      kind: expired ? "Morning brief · Expired" : "Morning brief · Needs you",
      time: expired ? "Expired" : "Batched",
      title: card.what?.title || "Approval requested",
      body: expired
        ? "This batched low-risk approval expired before the brief. It cannot be decided."
        : "This low-risk approval was batched instead of interrupting. Open its full card to decide.",
      source: "Batched for the morning brief",
      facts: [
        { label: "Why it parked", value: card.why?.reason_code || "Not recorded" },
        { label: "Cost so far", value: card.cost?.text || "Not recorded" },
        { label: "Recommendation", value: card.recommendation?.label || "No recommendation" },
      ],
      actions: [
        {
          label: expired ? "View expired card" : "Open approval card",
          href: `#/approvals?approval=${encodeURIComponent(card.id)}`,
          primary: true,
        },
      ],
    };
  });
}
