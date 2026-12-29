import { escapeHtml, stateBadge } from "./util.js";
import { approveClassOffered } from "./approval-options.js";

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

function computerVerb(tool) {
  switch (String(tool || "").replace(/^hutch\./, "")) {
    case "computer_click": return "click";
    case "computer_fill": return "type";
    case "computer_press": return "press a key";
    case "computer_back": return "go back";
    case "computer_open": return "open a page";
    case "computer_snapshot": return "read a page";
    default: return "use the browser";
  }
}

function computerTag(cls) {
  if (cls === "send") return ["Sends as you", "warn"];
  if (cls === "pay" || cls === "sign" || cls === "delete") return ["Pays · you finish this", "bad"];
  if (cls === "read") return ["Reads the page", "quiet"];
  return ["Changes something", "warn"];
}

function computerOptions(card, state) {
  if (state !== "pending") return [];
  const raw = Array.isArray(card.options) ? card.options : [];
  const cls = String(card.action_class || card.computer?.class || "");
  const labels = {
    approve_once: cls === "send" ? "Send once" : "Allow once",
    allow_run: "Allow on this site for this run",
    deny: "Deny",
  };
  return raw
    .map((option) => (typeof option === "string" ? option : option?.decision))
    .filter((decision) => labels[decision])
    .map((decision) => ({ decision, label: labels[decision] }));
}

function computerTargetLine(card, computer) {
  const target = computer.target || {};
  const role = target.role || "";
  const name = target.name || "";
  const element = role && name ? `${role} “${name}”` : role || (name ? `“${name}”` : "");
  const url = target.url || card.target_value || "";
  return [element, url].filter(Boolean).join(" · ");
}

function computerCardHtml(card, notice, focused, practice, privateRun) {
  const computer = card.computer || {};
  const state = card.state || "pending";
  const cls = String(card.action_class || computer.class || "");
  const [tag, tone] = computerTag(cls);
  const actor = computer.actor || (card.bot_id && card.bot_id !== "default" ? card.bot_id : "Hutch");
  const target = computer.target || {};
  const page = target.url || card.target_value || "";
  const alt = target.name || target.role
    ? `Screenshot of ${page} with the ${target.name || ""} ${target.role || "element"} outlined`
    : `Screenshot of ${page || "the page"}`;
  const shot = computer.screenshot?.data_uri || "";
  const noPicture = card.private || privateRun
    ? "Private run · no image kept"
    : "No picture was kept for this step.";
  const expired = card.expires_at ? `Expired at ${timeText(card.expires_at)} · nothing was clicked` : "Expired · nothing was clicked";
  const since = state === "pending"
    ? `Waiting since ${timeText(card.requested_at)}`
    : stateWord(state);
  return `<div class="approval-card-wrap approval-computer${focused ? " approval-focused" : ""}" data-approval-card="${escapeHtml(
    card.id,
  )}" data-approval-state="${escapeHtml(state)}" data-kind="computer" tabindex="-1"${
    focused ? ' data-focused="true"' : ""
  }>
    <hutch-computer-approval-card
      approval-id="${escapeHtml(card.id)}"
      state="${escapeHtml(state)}"
      decision="${escapeHtml(card.decision || "")}"
      actor="${escapeHtml(actor)}"
      verb="${escapeHtml(computerVerb(card.action_tool))}"
      tag-text="${escapeHtml(tag)}"
      tag-tone="${escapeHtml(tone)}"
      sentence="${escapeHtml(computer.sentence || "A browser step is waiting")}"
      target-line="${escapeHtml(computerTargetLine(card, computer))}"
      intent="${escapeHtml(computer.intent || "")}"
      screenshot-src="${escapeHtml(shot)}"
      screenshot-alt="${escapeHtml(alt)}"
      no-picture="${escapeHtml(noPicture)}"
      options="${escapeHtml(JSON.stringify(computerOptions(card, state)))}"
      notice="${escapeHtml(notice || "")}"
      since="${escapeHtml(since)}"
      expired-text="${escapeHtml(expired)}"
      class-name="${escapeHtml(cls)}"${practice ? " practice" : ""}
    ></hutch-computer-approval-card>
  </div>`;
}

export function approvalCardHtml(card, notice = "", focused = false, practice = false, privateRun = false) {
  if (card?.kind === "computer" && card.computer) {
    return computerCardHtml(card, notice, focused, practice, privateRun);
  }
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
  const flagged = why.reason_code === "park_intent_mismatch" || card.flagged === true;
  const flaggedReason = "The checker flagged this action. Nothing sends until you decide.";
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
      details="expanded"${approveClassOffered(card) ? " class-offered" : ""}${practice ? " practice" : ""}${privateRun || card.private ? " private-chat" : ""}${flagged ? ` flagged flagged-reason="${escapeHtml(flaggedReason)}"` : ""}${notice ? ` notice="${escapeHtml(notice)}"` : ""}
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
