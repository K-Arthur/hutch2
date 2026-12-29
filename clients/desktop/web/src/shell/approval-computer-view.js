// Computer approvals (kind `computer`) in the approvals inbox, detail screen
//! and rail. The picture is a redacted data URI; private runs never show one.

import { escapeHtml } from "./util.js";
import { expiryLabel, riskLevel, riskReason, stateMark } from "./approval-format.js";

export function isComputer(card) {
  return card?.kind === "computer" && card?.computer;
}

function computerVerb(tool) {
  switch (String(tool || "").replace(/^hutch\./, "")) {
    case "computer_open": return "open a page";
    case "computer_click": return "click";
    case "computer_fill": return "type";
    case "computer_press": return "press a key";
    case "computer_back": return "go back";
    case "computer_forward": return "go forward";
    case "computer_reload": return "reload the page";
    case "computer_scroll": return "scroll the page";
    case "computer_select": return "choose an option";
    case "computer_wait": return "wait for the page";
    case "computer_tabs": return "manage tabs";
    case "computer_upload": return "upload a file";
    case "computer_download": return "download a file";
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

function targetLine(card) {
  const computer = card.computer || {};
  const target = computer.target || {};
  const role = target.role || "";
  const name = target.name || "";
  const element = role && name ? `${role} “${name}”` : role || (name ? `“${name}”` : "");
  const url = target.url || card.target_value || "";
  return [element, url].filter(Boolean).join(" · ");
}

function shotAlt(card) {
  const computer = card.computer || {};
  const target = computer.target || {};
  const page = target.url || card.target_value || "the page";
  if (target.name || target.role) {
    return `Screenshot of ${page} with the ${target.name || ""} ${target.role || "element"} outlined`;
  }
  return `Screenshot of ${page}`;
}

function pictureHtml(card, extraClass = "") {
  const computer = card.computer || {};
  const shot = computer.screenshot?.data_uri || "";
  const privateRun = card.private === true;
  if (!privateRun && shot) {
    return `<div class="approval-computer-picture ${extraClass}"><img src="${escapeHtml(shot)}" alt="${escapeHtml(
      shotAlt(card),
    )}"></div>`;
  }
  const none = privateRun ? "Private run · no image kept" : "No picture was kept for this step.";
  return `<div class="approval-computer-picture none ${extraClass}" data-computer-no-picture><span>${escapeHtml(none)}</span></div>`;
}

export function computerOptions(card) {
  const raw = Array.isArray(card.options) ? card.options : ["approve_once", "deny"];
  const cls = String(card.action_class || card.computer?.class || "");
  const labels = {
    approve_once: cls === "send" ? "Send once" : "Allow once",
    allow_run: "Allow on this site for this run",
    deny: ["pay", "sign", "delete"].includes(cls) ? "Stop here" : "Deny",
  };
  return raw
    .map((option) => (typeof option === "string" ? option : option?.decision))
    .filter((decision) => labels[decision] && decision !== "approve_class")
    .map((decision) => ({ decision, label: labels[decision] }));
}

export function computerActionButtons(card) {
  if (card.state !== "pending") return "";
  const cls = String(card.action_class || card.computer?.class || "");
  let options = computerOptions(card);
  if (["pay", "sign", "delete"].includes(cls)) {
    options = options.filter((option) => option.decision === "deny");
    if (!options.length) options = [{ decision: "deny", label: "Stop here" }];
  }
  const title = card.computer?.sentence || card.what?.title || "this browser step";
  return options
    .map((option) => {
      const kind = option.decision === "approve_once"
        ? (["pay", "sign", "delete"].includes(cls) ? "danger" : "primary")
        : option.decision === "deny" ? "ghost" : "secondary";
      return `<hutch-button kind="${kind}" size="sm" data-decision="${escapeHtml(
        option.decision,
      )}" aria-label="${escapeHtml(`${option.label}: ${title}`)}">${escapeHtml(option.label)}</hutch-button>`;
    })
    .join("");
}

function noticeText(notice) {
  if (!notice) return "";
  return `<p class="approval-notice" role="alert" data-notice>Refused (${escapeHtml(
    notice.code || "refused",
  )}): ${escapeHtml(notice.message || "The decision was refused.")} The approval stays pending.</p>`;
}

function refusalText(card) {
  const cls = String(card.action_class || card.computer?.class || "");
  if (!["pay", "sign", "delete"].includes(cls)) return "";
  return `<p class="approval-computer-refuse">Paying is a step you finish yourself, even with a rule. Taking over the assistant’s browser is not in this version; stop here instead.</p>`;
}

export function computerInboxCard(card, notice = "", focused = false, practice = false) {
  const computer = card.computer || {};
  const cls = String(card.action_class || computer.class || "");
  const [tag, tone] = computerTag(cls);
  const actor = computer.actor || (card.bot_id && card.bot_id !== "default" ? card.bot_id : "Hutch");
  const sentence = computer.sentence || "A browser step is waiting";
  const target = targetLine(card);
  const intent = computer.intent || "";
  const practiceTag = practice
    ? '<span class="approval-practice-tag" data-practice-tag>Practice — not real work</span>'
    : "";
  return `<article class="approval-item approval-item-computer${focused ? " approval-focused" : ""}" data-approval-card="${escapeHtml(
    card.id,
  )}" data-approval-id="${escapeHtml(card.id)}" data-approval-state="${escapeHtml(card.state || "pending")}" data-batching="interrupts" data-low-risk="false" data-risk="${escapeHtml(
    riskLevel(card),
  )}" data-kind="computer" tabindex="-1"${focused ? ' data-focused="true"' : ""}>
    <div class="approval-item-head">
      ${stateMark(card.state || "pending")}
      <span class="approval-expiry">${escapeHtml(expiryLabel(card))}</span>
    </div>
    <h3 class="approval-item-title">${escapeHtml(actor)} wants to ${escapeHtml(computerVerb(card.action_tool))}</h3>
    <div class="approval-computer-body">
      ${pictureHtml(card)}
      <div class="approval-computer-copy">
        <p class="approval-item-sentence" data-computer-sentence>${escapeHtml(sentence)}</p>
        ${target ? `<p class="approval-item-meta" data-computer-target>${escapeHtml(target)}</p>` : ""}
        ${intent ? `<p class="approval-item-perm" data-computer-intent>From your message: “${escapeHtml(intent)}”</p>` : ""}
        <p><span class="approval-computer-tag ${escapeHtml(tone)}">${escapeHtml(tag)}</span></p>
        ${refusalText(card)}
        ${noticeText(notice)}
        <div class="approval-actions">${computerActionButtons(card)}<span class="approval-actions-spacer"></span><a class="approval-review" href="#/approvals?approval=${encodeURIComponent(
          card.id,
        )}">Review</a></div>
      </div>
    </div>
    ${practiceTag}
  </article>`;
}

export function computerWhatPanel(card) {
  const computer = card.computer || {};
  const cls = String(card.action_class || computer.class || "");
  const sentence = computer.sentence || "A browser step is waiting";
  const target = targetLine(card);
  const intent = computer.intent || "";
  const risk = riskLevel(card);
  return `<section class="approval-panel approval-computer-panel" aria-label="What will happen">
    <h2>What will happen</h2>
    <p class="approval-risk-line"><span class="approval-shape${risk === "High" ? " is-high" : ""}" aria-hidden="true"></span><strong>${escapeHtml(
      risk,
    )} risk</strong></p>
    <div class="approval-computer-detail">
      ${pictureHtml(card)}
      <div class="approval-computer-copy">
        <p class="approval-item-sentence" data-computer-sentence>${escapeHtml(sentence)}</p>
        ${target ? `<p class="approval-item-meta" data-computer-target>${escapeHtml(target)}</p>` : ""}
        ${intent ? `<p class="approval-item-perm" data-computer-intent>From your message: “${escapeHtml(intent)}”</p>` : ""}
        ${refusalText(card)}
        <p class="approval-mono-meta">Hutch browser · class ${escapeHtml(cls || "network")} · ${escapeHtml(
          riskReason(card),
        )}</p>
      </div>
    </div>
  </section>`;
}

export function computerRememberText() {
  return "Allow on this site for this run is a run-only grant: one site for this run, ended when the run ends. It never becomes a standing rule. Pay, sign and delete stay refused.";
}
