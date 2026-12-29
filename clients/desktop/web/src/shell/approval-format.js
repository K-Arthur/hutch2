import { escapeHtml } from "./util.js";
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

export function stateMark(state, word = stateWord(state)) {
  const kind =
    state === "pending"
      ? "waiting"
      : state === "approved"
        ? "ok"
        : state === "denied" || state === "expired"
          ? "fail"
          : state === "withdrawn"
            ? "off"
            : "idle";
  return `<span class="approval-state" data-state-kind="${kind}"><span class="approval-shape" aria-hidden="true"></span><span>${escapeHtml(
    word,
  )}</span></span>`;
}

export function timeText(value) {
  if (!value) return "an unrecorded time";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return String(value);
  return date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

export function actorName(card) {
  const bot = String(card?.bot_id || "").trim();
  if (!bot || bot === "default") return "Hutch";
  return bot.charAt(0).toUpperCase() + bot.slice(1);
}

export function expiryLabel(card) {
  if (card.state && card.state !== "pending") return stateWord(card.state);
  if (!card.expires_at) return "Expiry not recorded";
  const date = new Date(card.expires_at);
  if (Number.isNaN(date.getTime())) return `Expires ${card.expires_at}`;
  const minutes = Math.ceil((date.getTime() - Date.now()) / 60000);
  if (minutes <= 0) return "Expired";
  return `Expires in ${minutes} min`;
}

export function waitingLabel(card) {
  const requested = new Date(card.requested_at || 0).getTime();
  if (!requested || Number.isNaN(requested)) return "waiting";
  const minutes = Math.max(0, Math.floor((Date.now() - requested) / 60000));
  if (minutes < 1) return "waiting under a minute";
  return `waiting ${minutes} min`;
}

export function riskLevel(card) {
  return card?.risk?.level || deriveRisk(card?.action_class);
}

export function deriveRisk(actionClass) {
  if (actionClass === "read") return "Low";
  if (["write", "execute", "network", "install", "configure"].includes(actionClass)) return "Medium";
  return "High";
}

export function riskReason(card) {
  if (card?.risk?.reason) return card.risk.reason;
  const level = riskLevel(card);
  if (level === "Low") return "Reads only; nothing changes.";
  if (level === "Medium") return "Changes something on this computer.";
  return "Review this action carefully.";
}

export function scopeText(card) {
  const scope = card?.scope || card?.target_value || card?.what?.target_value || "";
  if (scope) return String(scope);
  return "Target not recorded";
}

export function metaLine(card) {
  const tool = card.action_tool || card.what?.tool || "unknown tool";
  const actionClass = card.action_class || "other";
  return `Tool ${tool} · class ${actionClass} · ${scopeText(card)}`;
}

export function canRemember(card) {
  if (card?.kind === "computer") return false;
  return approveClassOffered(card);
}

export function permissionLine(card) {
  const level = riskLevel(card);
  if (canRemember(card)) {
    return `${level} risk · can be remembered for 7 days`;
  }
  if (["delete", "pay", "sign"].includes(card.action_class)) {
    return `${level} risk · one-time only — ${card.action_class} is never remembered`;
  }
  if (card.action_class === "send") {
    return `${level} risk · one-time only — new sends are never remembered`;
  }
  if (card.kind === "computer" && Array.isArray(card.options) && card.options.includes("allow_run")) {
    return `${level} risk · this site for this run only`;
  }
  return `${level} risk · one-time only`;
}

export function sensitiveCount(card) {
  return Number(card?.sensitive?.hidden ?? card?.what?.sensitive?.hidden ?? 0) || 0;
}

export function sensitiveNote(card) {
  return (
    card?.sensitive?.note ||
    card?.what?.sensitive?.note ||
    "Hutch hides values that look like passwords, tokens or keys."
  );
}

export function previewText(card) {
  return card.what?.preview || card.command || card.summary || "No command or arguments recorded.";
}

export function previewFull(card) {
  return card.what?.preview_full || previewText(card);
}

export function previewMore(card) {
  return Number(card.what?.preview_more_chars || 0) || 0;
}

export function decisionLabel(decision) {
  if (decision === "approve_once") return "Approved once";
  if (decision === "approve_class") return "Allowed for 7 days";
  if (decision === "allow_run") return "Allowed on this site for this run";
  if (decision === "deny") return "Denied";
  return "";
}

export function decidedByLabel(card, decisionWord) {
  const by = card.decided_by;
  if (!by) return decisionWord;
  if (by === "phone") return `${decisionWord} on your phone`;
  if (by === "telegram") return `${decisionWord} on Telegram`;
  return `${decisionWord} on this computer`;
}

export function settledLine(card) {
  const when = timeText(card.decided_at || card.expires_at || card.requested_at);
  const decision = card.decision;
  if (card.state === "approved" && decision === "allow_run") {
    return `${decidedByLabel(card, "Allowed on this site for this run")} at ${when} · grant ended with the run`;
  }
  if (card.state === "approved") {
    return `${decidedByLabel(card, decisionLabel(decision) || "Approved")} at ${when} · executed once`;
  }
  if (card.state === "denied") {
    return `${decidedByLabel(card, "Denied")} at ${when} · nothing was run`;
  }
  if (card.state === "expired") {
    return `Expired at ${when} before a decision · nothing ran`;
  }
  if (card.state === "withdrawn") {
    return `Withdrawn at ${when} because the run ended · nothing was written`;
  }
  return stateWord(card.state);
}

export function outcomeSentence(card) {
  if (card.state === "approved" && card.decision === "approve_class") {
    return `Allowed for 7 days. A standing rule${card.standing_rule_id ? ` (${card.standing_rule_id})` : ""} was created.`;
  }
  if (card.state === "approved" && card.decision === "allow_run") {
    return "Allowed on this site for this run. The grant ended when the run ended and no standing rule was created.";
  }
  if (card.state === "approved") return "Approved once. Hutch ran it once and recorded a receipt.";
  if (card.state === "denied") return "Denied. Nothing ran and a denial receipt is recorded.";
  if (card.state === "expired") return "Expired before a decision. Nothing ran.";
  if (card.state === "withdrawn") return "Withdrawn when the run ended. Nothing ran.";
  return "Waiting for a decision.";
}

export function permissionScope(card) {
  const cls = card.action_class || "";
  const kind = card.target_kind || "";
  const value = String(card.target_value || "").trim();
  if (["write", "read"].includes(cls) && kind === "path" && value) {
    return { kind: "path", value, label: value };
  }
  if (kind === "domain" && value) {
    return { kind: "domain", value, label: value };
  }
  if (kind === "app" && value) {
    return { kind: "app", value, label: value };
  }
  if (kind === "url" && value) {
    try {
      const host = new URL(value).hostname;
      if (host) return { kind: "domain", value: host, label: host };
    } catch {
      // A malformed URL falls back to the class-wide scope the daemon accepts.
    }
  }
  return {
    kind: "action_class",
    value: cls,
    label: cls ? `any ${cls} action` : "any action",
  };
}

export function standingRuleFor(card, now = Date.now()) {
  if (!card?.action_class) return null;
  const scope = permissionScope(card);
  if (!scope.value) return null;
  return {
    action_class: card.action_class,
    scope_kind: scope.kind,
    scope_value: scope.value,
    expires_at: new Date(now + 7 * 24 * 3600 * 1000).toISOString(),
    max_uses: 100,
  };
}

export function permissionSummary(card) {
  const scope = permissionScope(card);
  return [
    ["Action class", card.action_class || "not recorded"],
    ["Scope", scope.label],
    ["Maximum uses", "100"],
    ["Expires", "7 days from approval"],
  ];
}
