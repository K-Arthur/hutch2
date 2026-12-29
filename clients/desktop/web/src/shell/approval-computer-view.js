// Computer approvals (kind `computer`) in the approvals inbox, detail screen
// and rail. The picture is a redacted data URI; private runs never show one.

import { escapeHtml, icon } from "./util.js";
import {
  expiryLabel,
  outcomeSentence,
  riskLevel,
  riskReason,
  scopeText,
  timeText,
} from "./approval-format.js";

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
  if (cls === "send") return ["Sends as you", "warn", "mail"];
  if (cls === "pay" || cls === "sign" || cls === "delete") return ["Pays · you finish this", "bad", "alert"];
  if (cls === "read") return ["Reads the page", "quiet", "eye"];
  return ["Changes something", "warn", "pencil"];
}

function cleanUrl(value) {
  return String(value || "").replace(/^https?:\/\//, "").replace(/\/$/, "");
}

function targetLine(card) {
  const computer = card.computer || {};
  const target = computer.target || {};
  const role = target.role || "";
  const name = target.name || "";
  const element = role && name ? `${role} “${name}”` : role || (name ? `“${name}”` : "");
  const url = cleanUrl(target.url || card.target_value || "");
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

function browserFrame(card) {
  const computer = card.computer || {};
  const shot = computer.screenshot?.data_uri || "";
  const privateRun = card.private === true;
  const url = cleanUrl(computer.target?.url || card.target_value || "the page");
  const chrome = `<div class="approval-computer-bar"><span class="approval-computer-dots" aria-hidden="true"><i></i><i></i><i></i></span><span class="approval-computer-url">${icon("lock", "xs")}<span>${escapeHtml(
    url,
  )}</span></span></div>`;
  if (!privateRun && shot) {
    return `<div class="approval-computer-browser">${chrome}<div class="approval-computer-shot"><img src="${escapeHtml(
      shot,
    )}" alt="${escapeHtml(shotAlt(card))}"></div></div>`;
  }
  const none = privateRun ? "Private run · no image kept" : "No picture was kept for this step.";
  return `<div class="approval-computer-browser">${chrome}<div class="approval-computer-shot none" data-computer-no-picture><span>${escapeHtml(
    none,
  )}</span></div></div>`;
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
  if (["pay", "sign", "delete"].includes(cls)) {
    return `<hutch-button kind="secondary" size="sm" disabled>Take over</hutch-button><hutch-button kind="secondary" size="sm" data-decision="deny">Stop here</hutch-button>`;
  }
  const title = card.computer?.sentence || card.what?.title || "this browser step";
  return computerOptions(card)
    .map((option) => {
      const kind = option.decision === "approve_once" ? "primary" : "secondary";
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

function copyHtml(card, notice) {
  const computer = card.computer || {};
  const sentence = computer.sentence || "A browser step is waiting";
  const target = targetLine(card);
  const intent = computer.intent || "";
  return `<div class="approval-computer-copy">
    <p class="approval-computer-sentence" data-computer-sentence>${escapeHtml(sentence)}</p>
    ${target ? `<p class="approval-computer-target" data-computer-target>${escapeHtml(target)}</p>` : ""}
    ${intent ? `<p class="approval-computer-intent" data-computer-intent>From your message: “${escapeHtml(intent)}”</p>` : ""}
    ${refusalText(card)}
    ${noticeText(notice)}
    <div class="approval-actions">${computerActionButtons(card)}</div>
  </div>`;
}

export function computerInboxCard(card, notice = "", focused = false, practice = false) {
  const computer = card.computer || {};
  const cls = String(card.action_class || computer.class || "");
  const [tag, tone, tagIcon] = computerTag(cls);
  const actor = computer.actor || (card.bot_id && card.bot_id !== "default" ? card.bot_id : "Hutch");
  const practiceTag = practice
    ? '<span class="approval-practice-tag" data-practice-tag>Practice — not real work</span>'
    : "";
  return `<article class="approval-item approval-item-computer${focused ? " approval-focused" : ""}" data-approval-card="${escapeHtml(
    card.id,
  )}" data-approval-id="${escapeHtml(card.id)}" data-approval-state="${escapeHtml(card.state || "pending")}" data-batching="interrupts" data-low-risk="false" data-risk="${escapeHtml(
    riskLevel(card),
  )}" data-kind="computer" tabindex="-1"${focused ? ' data-focused="true"' : ""}>
    <div class="approval-computer-head">
      <hutch-avatar resident="drop" state="waiting" size="sm" compact label="${escapeHtml(actor)}"></hutch-avatar>
      <h3 class="approval-computer-title">${escapeHtml(actor)} wants to ${escapeHtml(computerVerb(card.action_tool))}</h3>
      <span class="approval-computer-tag ${escapeHtml(tone)}">${icon(tagIcon, "xs")}<span>${escapeHtml(tag)}</span></span>
      <span class="approval-computer-since" title="${escapeHtml(expiryLabel(card))}">Waiting since ${escapeHtml(
        timeText(card.requested_at),
      )}</span>
    </div>
    <div class="approval-computer-body">
      ${browserFrame(card)}
      ${copyHtml(card, notice)}
    </div>
    ${practiceTag}
  </article>`;
}

export function computerUsePanel(grants) {
  const list = Array.isArray(grants) ? grants : [];
  const rows = list.map((grant) => `<div class="approval-grant-row" data-computer-grant="${escapeHtml(grant.run_id)}">
      <div class="approval-grant-copy"><strong>${escapeHtml(grant.bot_id)} · ${escapeHtml(grant.domain)}</strong>
        <span>Click and type until this run finishes</span></div>
      <hutch-button kind="secondary" size="sm" data-grant-end="${escapeHtml(grant.run_id)}" aria-label="End ${escapeHtml(grant.domain)} for this run">End</hutch-button>
    </div>`).join("");
  return `<section class="approval-rail-card approval-computer-use" data-computer-grants aria-label="Allowed for a run">
    <div class="approval-rail-head"><h2>Allowed for a run</h2><span>${list.length === 1 ? "1 active" : `${list.length} active`}</span></div>
    ${rows || '<p>No site is allowed for a run.</p>'}
  </section>`;
}

export function computerNeverPanel() {
  return `<section class="approval-rail-card approval-computer-never" data-computer-never aria-label="Never allowed">
    <div class="approval-rail-head"><h2>Never allowed</h2></div>
    <div class="approval-never-row"><span class="approval-never-icon">${icon("lock", "sm")}</span>
      <div><strong>Pay, sign, delete</strong><span>Take over finishes them in the assistant’s browser; taking over is not in this version.</span></div></div>
    <div class="approval-never-row"><span class="approval-never-icon">${icon("eye", "sm")}</span>
      <div><strong>Password fields</strong><span>Agents never read or type them, and screenshots black them out.</span></div></div>
  </section>`;
}

export function computerDetailMain(card) {
  const computer = card.computer || {};
  const cls = String(card.action_class || computer.class || "");
  const risk = riskLevel(card);
  const why = card.why || {};
  const consequence = card.consequence || {};
  const recommendation = card.recommendation || {};
  const whySource = why.source_record
    ? `${why.source_record.type || "record"} · reason ${why.reason_code || "not recorded"}`
    : why.reason_code || "not recorded";
  const after =
    card.state === "pending"
      ? consequence.text || "Not recorded in the store."
      : outcomeSentence(card);
  const rec =
    card.state === "pending" && recommendation.reason
      ? `<p class="approval-recommendation">${escapeHtml(
          recommendation.text || `Hutch recommends ${recommendation.label || "no decision"}`,
        )}</p>`
      : "";
  return `<section class="approval-panel approval-computer-detail-card" aria-label="What will happen">
    <h2>What will happen</h2>
    <p class="approval-risk-line"><span class="approval-shape${risk === "High" ? " is-high" : ""}" aria-hidden="true"></span><strong>${escapeHtml(
      risk,
    )} risk</strong></p>
    <div class="approval-computer-detail">
      ${browserFrame(card)}
      ${copyHtml(card, "")}
    </div>
    <div class="approval-computer-sections">
      <div class="approval-computer-section">
        <h3>Why it parked</h3>
        <p>${escapeHtml(why.text || "Not recorded in the store.")}</p>
        <p class="approval-mono-meta">Source: ${escapeHtml(whySource)} · requested ${escapeHtml(
          timeText(card.requested_at),
        )}</p>
      </div>
      <div class="approval-computer-section">
        <h3>After you decide</h3>
        <p>${escapeHtml(after)}</p>
        ${rec}
        <p class="approval-mono-meta">Hutch browser · class ${escapeHtml(cls || "network")} · ${escapeHtml(
          riskReason(card),
        )}</p>
      </div>
    </div>
  </section>`;
}

export function computerDetailRail(card) {
  const cost = card.cost?.text || "Not recorded";
  const facts = [
    ["Scope", scopeText(card)],
    ["Tool", `${card.action_tool || "not recorded"} · ${card.action_class || "other"}`],
    ["Cost so far", cost],
    ["Request", card.id],
    ["Run", card.run_id],
    ["Policy reason", card.policy_reason || "not recorded"],
    ["Requested", `${timeText(card.requested_at)} · ${expiryLabel(card)}`],
  ];
  return `<section class="approval-rail-card" aria-label="Risk, scope and request details">
    <div class="approval-rail-head"><h2>Details</h2></div>
    <p class="approval-risk-line"><span class="approval-shape${riskLevel(card) === "High" ? " is-high" : ""}" aria-hidden="true"></span><strong>${escapeHtml(
      riskLevel(card),
    )} risk</strong></p>
    <p>${escapeHtml(riskReason(card))}</p>
    <dl class="approval-facts approval-facts-mono">
      ${facts
        .map(([label, value]) => `<div><dt>${escapeHtml(label)}</dt><dd>${escapeHtml(value)}</dd></div>`)
        .join("")}
    </dl>
    <div class="approval-computer-run-note">
      <h3>For this run only</h3>
      <p><strong>Allow once</strong> applies to this request only; nothing is remembered.</p>
      <p><strong>Allow on this site for this run</strong> is one site for this run, until the run ends; it never becomes a standing rule. Pay, sign and delete stay refused.</p>
    </div>
  </section>`;
}

export function computerRememberText() {
  return "Allow on this site for this run is a run-only grant: one site for this run, ended when the run ends. It never becomes a standing rule. Pay, sign and delete stay refused.";
}
