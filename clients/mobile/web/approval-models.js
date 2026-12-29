/* Pure approval view-model helpers. No DOM or Tauri access. */
(function (root) {
  "use strict";

  function decisionLabel(decision) {
    if (decision === "approve_once") return "Allowed once";
    if (decision === "approve_class") return "Allowed for this class";
    if (decision === "deny") return "Denied";
    return String(decision || "Decision");
  }

  function optionLabel(decision, fallback) {
    if (fallback) return String(fallback);
    if (decision === "approve_once") return "Approve once";
    if (decision === "approve_class") return "Always allow this class";
    if (decision === "allow_run") return "Allow on this site for this run";
    if (decision === "deny") return "Deny";
    return String(decision || "Choose");
  }

  function isComputer(approval) {
    return Boolean(approval) && (approval.kind === "computer" || Boolean(approval.computer));
  }

  function computerVerb(approval) {
    if (!approval) return "do a step";
    const cls = String((approval.action && approval.action.class) || approval.computer?.class || "");
    if (cls === "send") return "send";
    if (cls === "pay") return "make a payment";
    const tool = String((approval.action && approval.action.tool) || "").replace(/^hutch\./, "");
    switch (tool) {
      case "computer_click": return "click";
      case "computer_fill": return "type";
      case "computer_press": return "press a key";
      case "computer_back": return "go back";
      case "computer_open": return "open a page";
      case "computer_snapshot": return "read a page";
      default: return "use the browser";
    }
  }

  function computerAlt(approval) {
    const computer = approval?.computer || {};
    const target = computer.target || {};
    const page = target.url || approval?.target?.value || "";
    if (!target.name && !target.role) return `Screenshot of ${page || "the page"}`;
    return `Screenshot of ${page} with the ${target.name || ""} ${target.role || "element"} outlined`;
  }

  function optionOffered(approval, decision) {
    const options = approval && Array.isArray(approval.options) ? approval.options : [];
    return options.some((option) => option && option.decision === decision);
  }

  /**
   * Lay out the daemon's own option list without inventing a fixed pair.
   * Two options sit side by side; three or more put the primary first.
   */
  function optionLayout(approval) {
    const all = (approval && Array.isArray(approval.options) ? approval.options : [])
      .filter((option) => option && typeof option.decision === "string")
      .map((option) => ({
        decision: option.decision,
        label: optionLabel(option.decision, option.label),
      }));
    const options = all.filter((option) => option.decision !== "allow_run");
    if (!options.length) return { primary: null, pair: [] };
    if (all.length === 1) return { primary: options[0], pair: [] };
    if (all.length === 2) return { primary: null, pair: options };
    const primaryIndex = Math.max(0, options.findIndex((option) => option.decision === "approve_once"));
    const primary = options[primaryIndex];
    const pair = options.filter((_, index) => index !== primaryIndex);
    return { primary: primary, pair: pair };
  }

  function isPractice(approval) {
    if (!approval) return false;
    return (approval.action && approval.action.tool) === "push.proof" ||
      approval.policy_reason === "push_proof";
  }

  function isPrivateApproval(approval) {
    return Boolean(approval) && (String(approval.id || "").startsWith("private-approval-") ||
      String(approval.run_id || "").startsWith("private-"));
  }

  function humanize(value) {
    const text = String(value || "").replace(/[._-]+/g, " ").trim();
    return text ? text.charAt(0).toUpperCase() + text.slice(1) : "";
  }

  function actionPhrase(approval) {
    if (!approval) return "do a step";
    if (isPractice(approval)) return "add a reminder";
    const action = approval.action || {};
    const cls = String(action.class || "");
    const tool = String(action.tool || "").toLowerCase();
    switch (cls) {
      case "send": return tool.includes("email") ? "send an email" : "send a message";
      case "write": return "change a file";
      case "delete": return "delete something";
      case "execute": return "run a command";
      case "network": return "make a network request";
      case "read": return "read something";
      case "pay": return "make a payment";
      case "sign": return "approve a document";
      case "install": return "install something";
      case "configure": return "change a setting";
      default: return tool ? "use " + humanize(tool) : "do a step";
    }
  }

  function approvalTitle(approval, botName) {
    const name = botName || "Hutch";
    if (isPractice(approval)) return `${name} wants to add a reminder`;
    if (isComputer(approval)) {
      const actor = approval.computer?.actor || name;
      return `${actor} wants to ${computerVerb(approval)}`;
    }
    return `${name} wants to ${actionPhrase(approval)}`;
  }

  function minutesSince(iso, nowMs) {
    const start = Date.parse(iso || "");
    if (Number.isNaN(start)) return null;
    const now = typeof nowMs === "number" ? nowMs : Date.now();
    return Math.max(0, Math.floor((now - start) / 60000));
  }

  function waitingLabel(iso, nowMs) {
    const minutes = minutesSince(iso, nowMs);
    if (minutes === null) return "";
    if (minutes < 1) return "waiting under a minute";
    if (minutes < 60) return `waiting ${minutes} min`;
    const hours = Math.floor(minutes / 60);
    return hours < 24 ? `waiting ${hours} h` : `waiting ${Math.floor(hours / 24)} d`;
  }

  function expiryLabel(iso, nowMs) {
    const start = Date.parse(iso || "");
    if (Number.isNaN(start)) return "";
    const now = typeof nowMs === "number" ? nowMs : Date.now();
    const minutes = Math.ceil((start - now) / 60000);
    if (minutes <= 0) return "expired";
    if (minutes < 60) return `expires in ${minutes} min`;
    return `expires in ${Math.ceil(minutes / 60)} h`;
  }

  function approvalSubtitle(approval, run, nowMs) {
    if (!approval) return "";
    if (isPractice(approval)) return "Practice · nothing will happen";
    const computerPage = isComputer(approval)
      ? String(approval.computer?.target?.url || approval.target?.value || "")
      : "";
    const context = run && run.prompt ? String(run.prompt) : computerPage;
    const waiting = waitingLabel(approval.requested_at, nowMs);
    return [context ? truncate(context, 42) : "Your computer", waiting].filter(Boolean).join(" · ");
  }

  function truncate(text, max) {
    const clean = String(text || "").replace(/\s+/g, " ").trim();
    return clean.length <= max ? clean : clean.slice(0, Math.max(0, max - 1)).trimEnd() + "…";
  }

  function formatUsd(amount) {
    const value = Number(amount);
    if (!Number.isFinite(value)) return "unknown";
    if (value === 0) return "$0.00";
    return value < 0.01 ? "$" + value.toFixed(4) : "$" + value.toFixed(2);
  }

  function costText(cost) {
    if (!cost || cost.known !== true || cost.amount_usd == null) return "Cost unknown";
    return Number(cost.amount_usd) === 0 ? "No cost"
      : `${formatUsd(cost.amount_usd)} spent on this run so far`;
  }

  function consequence(approval) {
    if (isPractice(approval)) return "No run will change";
    const cls = approval && approval.action ? approval.action.class : "";
    switch (cls) {
      case "send": return "Can't be undone once sent";
      case "delete": return "Can't be undone once deleted";
      case "pay": return "Spends money from your account";
      case "write": return "Changes files on your computer";
      case "execute": return "Runs on your computer";
      case "network": return "Sends data over the network";
      case "read": return "Reads this on your computer";
      case "sign": return "Cannot be undone once done";
      case "install": return "Changes what is installed on your computer";
      case "configure": return "Changes a setting on your computer";
      default: return "Waits for your decision before it continues";
    }
  }

  function originText(approval) {
    if (!approval) return "Runs on your computer";
    if (isPractice(approval)) return "Nothing will happen";
    const cls = approval.action ? approval.action.class : "";
    const tool = approval.action && approval.action.tool;
    if (cls === "send" && tool) {
      if (tool.toLowerCase().includes("email")) return "Leaves this computer as email";
      if (tool.toLowerCase().includes("message")) return "Leaves this computer as a message";
      return "Leaves this computer";
    }
    if (cls === "network") return "Leaves this computer over the network";
    return "Runs on your computer";
  }

  function policyReasonText(code) {
    switch (code) {
      case "park_new_consequential_action":
        return "This step can leave, spend or change something, so Hutch is asking first.";
      case "park_outside_standing_scope":
        return "No standing rule covers this step, so Hutch is asking first.";
      case "park_scope_mismatch":
        return "This step does not match your standing rule, so Hutch is asking first.";
      case "park_cost_unknown":
        return "The cost is unknown, so Hutch is asking first.";
      case "park_intent_mismatch":
        return "The checker flagged this step, so Hutch is asking first.";
      case "park_requires_user_choice":
        return "Hutch needs your choice for this step.";
      case "park_policy_unavailable":
        return "The policy check was unavailable, so Hutch stopped and asked you.";
      case "push_proof":
        return "Practice only. Nothing will happen.";
      default:
        return "Hutch is waiting for your decision before it continues.";
    }
  }

  function policyNotes(approval) {
    if (!approval || isPractice(approval)) return [];
    const notes = [];
    if (approval.policy_reason) {
      notes.push({ tone: "neutral", text: policyReasonText(approval.policy_reason) });
    }
    if (approval.intent_flag) {
      const reason = String(approval.intent_flag).trim();
      notes.push({
        tone: "warning",
        text: `The checker flagged this step: ${reason}. If you allow it, Hutch records that you chose to override the flag.`,
      });
    }
    return notes;
  }

  function confirmationRequired(mode, actionClass) {
    if (actionClass === "send" || actionClass === "pay") return true;
    return mode !== "sending_payments";
  }

  function modeLabel(mode) {
    return mode === "sending_payments" ? "Only sending and payments" : "Every approval";
  }

  function isQueued(result) {
    return Boolean(result && result.state === "queued");
  }

  function receiptTitle(result) {
    if (!result) return "Recorded";
    if (isQueued(result)) return "Waiting to send";
    if (result.state === "denied" || result.decision === "deny") return "Denied";
    if (result.decision === "approve_class") return "Allowed for this class";
    if (result.decision === "approve_once") return "Allowed once";
    return "Recorded";
  }

  function receiptOrigin(result) {
    if (!result) return "";
    if (isQueued(result)) return "Decided on this phone";
    if (result.decided_by === "phone") return "Decided on this phone";
    if (result.decided_by === "client") return "Decided on another device";
    return "";
  }

  function receiptNote(approval, result) {
    if (isPractice(approval) || isPractice(result)) return "Practice complete. No run was changed.";
    if (isQueued(result)) {
      return "Your computer is unreachable right now. This decision is saved on your phone and will be sent once when the connection is back.";
    }
    if (result && result.standing_rule_id) {
      return "Always allow is now on for this class. You can change it on your computer.";
    }
    if (result && result.decision === "deny") return "The run was told no and continues from there.";
    return "The run can continue on your computer.";
  }

  root.HutchApprovalModels = {
    decisionLabel,
    optionLabel,
    optionOffered,
    optionLayout,
    isComputer,
    computerVerb,
    computerAlt,
    isPractice,
    isPrivateApproval,
    humanize,
    actionPhrase,
    approvalTitle,
    waitingLabel,
    expiryLabel,
    approvalSubtitle,
    truncate,
    formatUsd,
    costText,
    consequence,
    originText,
    policyReasonText,
    policyNotes,
    confirmationRequired,
    modeLabel,
    isQueued,
    receiptTitle,
    receiptOrigin,
    receiptNote,
  };

  if (typeof module !== "undefined" && module.exports) {
    module.exports = root.HutchApprovalModels;
  }
})(typeof window !== "undefined" ? window : globalThis);
