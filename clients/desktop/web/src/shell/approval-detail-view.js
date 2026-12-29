import { escapeHtml } from "./util.js";
import {
  actorName,
  canRemember,
  expiryLabel,
  metaLine,
  outcomeSentence,
  permissionLine,
  previewFull,
  previewMore,
  previewText,
  riskLevel,
  riskReason,
  scopeText,
  sensitiveCount,
  sensitiveNote,
  settledLine,
  stateMark,
  stateWord,
  timeText,
  waitingLabel,
} from "./approval-format.js";
import {
  computerActionButtons,
  computerDetailMain,
  computerDetailRail,
  computerRememberText,
  isComputer,
} from "./approval-computer-view.js";

function actions(card) {
  if (card.state !== "pending") return "";
  if (isComputer(card)) return computerActionButtons(card);
  const title = card.what?.title || "approval";
  const danger = ["delete", "pay", "sign"].includes(card.action_class);
  const remember = canRemember(card)
    ? `<hutch-button kind="secondary" size="sm" data-decision="approve_class" aria-label="Always allow for ${escapeHtml(title)}">Always allow…</hutch-button>`
    : "";
  return `<hutch-button kind="${danger ? "danger" : "primary"}" size="sm" data-decision="approve_once" aria-label="Approve once: ${escapeHtml(title)}">Approve once</hutch-button>${remember}<hutch-button kind="ghost" size="sm" data-decision="deny" aria-label="Deny: ${escapeHtml(title)}">Deny</hutch-button>`;
}

function head(card, notice) {
  const title = card.what?.title || "Approval requested";
  const meta =
    card.state === "pending"
      ? `Requested by ${escapeHtml(actorName(card))} at ${escapeHtml(timeText(card.requested_at))} · ${escapeHtml(waitingLabel(card))} · ${escapeHtml(expiryLabel(card))}`
      : `${escapeHtml(stateWord(card.state))} · ${escapeHtml(settledLine(card))}`;
  const kindNote = card.state === "pending" && !canRemember(card) ? " · one-time only" : "";
  return `<header class="approval-detail-head">
    <div class="approval-detail-title">
      <h1 class="view-title">${escapeHtml(title)}</h1>
      ${stateMark(card.state || "pending")}
      <p class="view-subtitle">${meta}${kindNote}</p>
    </div>
    <div class="approval-detail-actions">${actions(card)}</div>
  </header>
  ${
    notice
      ? `<p class="approval-notice" role="alert" data-notice>Refused (${escapeHtml(notice.code || "refused")}): ${escapeHtml(
          notice.message || "The decision was refused.",
        )} The approval stays pending.</p>`
      : ""
  }`;
}

function whatPanel(card) {
  const risk = riskLevel(card);
  const sentence = card.what?.text || "Not recorded in the store.";
  const sensitive = sensitiveCount(card);
  const long = previewMore(card) > 0 || sensitive > 0;
  const preview = long
    ? ""
    : `<pre class="approval-code" data-preview>${escapeHtml(previewText(card))}</pre>`;
  return `<section class="approval-panel" aria-label="What will happen">
    <h2>What will happen</h2>
    <p class="approval-risk-line"><span class="approval-shape${risk === "High" ? " is-high" : ""}" aria-hidden="true"></span><strong>${escapeHtml(
      risk,
    )} risk</strong></p>
    <p>${escapeHtml(sentence)}</p>
    ${preview}
    <p class="approval-mono-meta">${escapeHtml(metaLine(card))} · on this computer</p>
  </section>`;
}

function previewBox(card) {
  const more = previewMore(card);
  const full = previewFull(card);
  const preview = previewText(card);
  const toggle =
    more > 0
      ? `<button class="row-action approval-show-full" type="button" data-show-full aria-expanded="false">Show full command</button>
         <pre class="approval-code" data-preview-full hidden>${escapeHtml(full)}</pre>`
      : "";
  return `<pre class="approval-code" data-preview>${escapeHtml(preview)}</pre>
    ${more > 0 ? `<p class="approval-more" data-preview-more>… ${more} more characters in this ${card.action_class === "execute" ? "command" : "request"}</p>` : ""}
    ${toggle}`;
}

function argumentsPanel(card) {
  const sensitive = sensitiveCount(card);
  if (previewMore(card) <= 0 && sensitive <= 0) return "";
  const box =
    sensitive > 0
      ? `<div class="approval-sensitive" data-sensitive-box>
          <strong>Sensitive values hidden · ${sensitive}</strong>
          <p>${escapeHtml(sensitiveNote(card))}</p>
        </div>`
      : "";
  return `<section class="approval-panel" aria-label="Arguments">
    <h2>Arguments${previewMore(card) > 0 ? " · long command" : ""}</h2>
    <p class="approval-mono-meta">${escapeHtml(
      card.action_class === "execute" ? "Shell command · shell" : `Arguments · ${card.action_tool || "tool"}`,
    )}</p>
    ${previewBox(card)}
    ${box}
  </section>`;
}

function whyPanel(card) {
  const why = card.why || {};
  const source = why.source_record
    ? `${why.source_record.type || "record"} · reason ${why.reason_code || "not recorded"}`
    : why.reason_code || "not recorded";
  return `<section class="approval-panel" aria-label="Why it parked">
    <h2>Why it parked</h2>
    <p>${escapeHtml(why.text || "Not recorded in the store.")}</p>
    <p class="approval-mono-meta">Source: ${escapeHtml(source)} · requested ${escapeHtml(
      timeText(card.requested_at),
    )}</p>
  </section>`;
}

function afterPanel(card) {
  const consequence = card.consequence || {};
  const recommendation = card.recommendation || {};
  const body =
    card.state === "pending"
      ? consequence.text || "Not recorded in the store."
      : outcomeSentence(card);
  const rec =
    card.state === "pending" && recommendation.reason
      ? `<p class="approval-recommendation">${escapeHtml(recommendation.text || `Hutch recommends ${recommendation.label || "no decision"}`)}</p>`
      : "";
  return `<section class="approval-panel" aria-label="After you decide">
    <h2>After you decide</h2>
    <p>${escapeHtml(body)}</p>
    ${rec}
  </section>`;
}

function riskRail(card) {
  const cost = card.cost?.text || "Not recorded";
  return `<section class="approval-rail-card" aria-label="Risk and scope">
    <div class="approval-rail-head"><h2>Risk and scope</h2></div>
    <p class="approval-risk-line"><span class="approval-shape${riskLevel(card) === "High" ? " is-high" : ""}" aria-hidden="true"></span><strong>${escapeHtml(
      riskLevel(card),
    )} risk</strong></p>
    <p>${escapeHtml(riskReason(card))}</p>
    <dl class="approval-facts">
      <div><dt>Scope</dt><dd>${escapeHtml(scopeText(card))}</dd></div>
      <div><dt>Tool</dt><dd>${escapeHtml(card.action_tool || "not recorded")} · ${escapeHtml(card.action_class || "other")}</dd></div>
      <div><dt>Cost so far</dt><dd>${escapeHtml(cost)}</dd></div>
    </dl>
  </section>`;
}

function rememberRail(card) {
  if (isComputer(card)) {
    return `<section class="approval-rail-card" aria-label="One time or remembered">
      <div class="approval-rail-head"><h2>For this run only</h2></div>
      <p><strong>Allow once</strong><br>Applies to this request only. Nothing is remembered and no standing rule is saved.</p>
      <p><strong>Allow on this site for this run</strong><br>${escapeHtml(computerRememberText())}</p>
      <p class="approval-mono-meta">${escapeHtml(permissionLine(card))}</p>
    </section>`;
  }
  const rememberText = canRemember(card)
    ? `Opens a scope dialog for ${card.action_class} actions on ${scopeText(card)}: up to 100 uses, 7 days; editable and revocable in Settings · Rules.`
    : ["delete", "pay", "sign"].includes(card.action_class)
      ? `Always allow is not offered for ${card.action_class} actions. Only a one-time decision or denial is available.`
      : "Always allow is not offered for this action. Only a one-time decision or denial is available.";
  return `<section class="approval-rail-card" aria-label="One time or remembered">
    <div class="approval-rail-head"><h2>One time or remembered</h2></div>
    <p><strong>Approve once</strong><br>Applies to this request only. Nothing is remembered and no standing rule is saved.</p>
    <p><strong>Always allow…</strong><br>${escapeHtml(rememberText)}</p>
    <p class="approval-mono-meta">${escapeHtml(permissionLine(card))}</p>
  </section>`;
}

function requestRail(card) {
  return `<section class="approval-rail-card" aria-label="Request details">
    <div class="approval-rail-head"><h2>Request details</h2></div>
    <dl class="approval-facts approval-facts-mono">
      <div><dt>Request</dt><dd>${escapeHtml(card.id)}</dd></div>
      <div><dt>Run</dt><dd>${escapeHtml(card.run_id)}</dd></div>
      <div><dt>Policy reason</dt><dd>${escapeHtml(card.policy_reason || "not recorded")}</dd></div>
      <div><dt>Requested</dt><dd>${escapeHtml(timeText(card.requested_at))} · expires ${escapeHtml(expiryLabel(card))}</dd></div>
      <div><dt>Decision id</dt><dd>${escapeHtml(card.decision_id || "recorded when you decide")}</dd></div>
    </dl>
  </section>`;
}

export function detailView(card, notice = "", practice = false) {
  const footer = isComputer(card)
    ? "Nothing runs until a decision is recorded in the transcript store."
    : canRemember(card)
      ? "Nothing runs until a decision is recorded in the transcript store."
      : `Always allow is not offered for ${card.action_class || "this"} actions. Only a one-time decision or denial is available.`;
  const computer = isComputer(card);
  const mainPanels = computer
    ? computerDetailMain(card)
    : `${whatPanel(card)}${argumentsPanel(card)}${whyPanel(card)}${afterPanel(card)}`;
  const railPanels = computer
    ? computerDetailRail(card)
    : `${riskRail(card)}${rememberRail(card)}${requestRail(card)}`;
  return `<div class="approval-detail${computer ? " approval-detail-computer" : ""}" data-approval-card="${escapeHtml(card.id)}" data-approval-id="${escapeHtml(card.id)}" data-approval-state="${escapeHtml(
    card.state || "pending",
  )}" data-focused="true"${practice ? ' data-practice="true"' : ""}>
    <a class="approval-back" href="#/approvals">← All approvals</a>
    ${head(card, notice)}
    <div class="approval-detail-grid">
      <div class="approval-detail-main">${mainPanels}</div>
      <aside class="approval-detail-rail" aria-label="Risk, permission and request details">${railPanels}</aside>
    </div>
    <footer class="approval-detail-foot">${escapeHtml(footer)}</footer>
  </div>`;
}


