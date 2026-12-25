import { escapeHtml as e, icon } from "../util.js";
import { jobKind, planCuts } from "../chat-studio-model.js";
import { clock } from "./creator-plan-model.js";

// The Studio card a chat shows while a video job runs and when it needs the
// person. Figma `N1` (working), `Desktop / 29` (the plan needs you). The result
// cards are in chat-studio-result.js. Every figure comes from the stage built in
// chat-studio-model.js; nothing here keeps its own copy.

export function button(label, action, { kind = "secondary", key = "", disabled = false, extra = "" } = {}) {
  const hint = key ? ` <kbd>${e(key)}</kbd>` : "";
  return `<hutch-button kind="${kind}" size="sm" data-studio-action="${action}"${extra}${disabled ? " disabled" : ""}>${e(label)}${hint}</hutch-button>`;
}

export function cardShell(kind, tone, labelId, body) {
  return `<section class="sc-card" data-studio-card data-studio-kind="${kind}" data-tone="${tone}" role="region" aria-labelledby="${labelId}" tabindex="-1">${body}</section>`;
}

function chip(text, glyph, tone = "") {
  return `<li class="sc-chip"${tone ? ` data-tone="${tone}"` : ""}>${glyph ? icon(glyph, "xs") : ""}<span>${e(text)}</span></li>`;
}

function stepRow(step) {
  const mark = step.state === "done" ? icon("check", "xs") : `<span class="sc-ring" data-state="${step.state}"></span>`;
  const time = step.state === "active" ? "now" : step.seconds != null ? clock(step.seconds * 1_000_000) : "";
  return `<li class="sc-step" data-state="${step.state}"><span class="sc-mark">${mark}</span><span class="sc-step-label">${e(step.label)}</span><span class="sc-step-time">${e(time)}</span></li>`;
}

function progress(stage) {
  const done = stage.steps.filter((step) => step.state === "done").length;
  const fraction = stage.percent == null ? 0 : Math.max(0, Math.min(100, stage.percent)) / 100;
  const ratio = Math.min(1, (done + fraction) / stage.steps.length);
  return Math.round(ratio * 100);
}

/** Figma N1: the run is working in the background. */
export function renderWorking(stage, ctx) {
  const pct = progress(stage);
  const id = "sc-title-working";
  const rendering = stage.percent != null ? ` · ${Math.round(stage.percent)}%` : "";
  return cardShell("working", "working", id, `
    <header class="sc-head">
      <span class="sc-spinner" aria-hidden="true"></span>
      <h2 class="sc-title" id="${id}">${e(ctx.assistant)} is ${e(stage.title)}</h2>
      <span class="sc-meta">Step ${stage.stepNumber} of ${stage.steps.length}${e(rendering)}</span>
    </header>
    <div class="sc-bar" role="progressbar" aria-label="Progress" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${pct}"><span style="width:${pct}%"></span></div>
    <ol class="sc-steps">${stage.steps.map(stepRow).join("")}</ol>
    <footer class="sc-foot">
      <p class="sc-note">${icon("info", "xs")} You can leave this open or close it. It is here when you come back.</p>
      <div class="sc-actions">${stage.active ? button("Stop", "stop", { kind: "ghost" }) : ""}${button("Open in Video studio", "open-studio", { extra: ' data-icon="list"' })}</div>
    </footer>`);
}

function stat(value, label) {
  return `<div class="sc-stat"><dd>${e(value)}</dd><dt>${e(label)}</dt></div>`;
}

function plural(n, one, many) {
  return `${n} ${n === 1 ? one : many}`;
}

function costLine(stats) {
  if (stats.generatedUsd === null) return "Generated B-roll cost is unavailable. ";
  if (stats.generatedUsd > 0) return `Generated B-roll costs about $${stats.generatedUsd.toFixed(2)}. `;
  return "";
}

function planStatsRow(stats, plan) {
  const { dropped, removedUs } = planCuts(plan);
  return `<dl class="sc-stats">
    ${stat(`${stats.takesKept} of ${stats.takesTotal}`, "clips kept")}
    ${stat(String(dropped), `${dropped === 1 ? "cut" : "cuts"} · ${clock(removedUs)} shorter`)}
    ${stat(String(stats.shorts), stats.shorts === 1 ? "short clip" : "short clips")}
    ${stat(String(stats.chapters), stats.chapters === 1 ? "chapter" : "chapters")}
    ${stat(String(stats.brollSlots), stats.brollSlots === 1 ? "cutaway shot" : "cutaway shots")}
  </dl>`;
}

function violations(plan) {
  const list = plan.hard_no_audit?.violations || [];
  if (plan.hard_no_audit?.passed !== false || !list.length) return "";
  return `<div class="sc-alert" role="alert"><strong>Studio can't approve this yet.</strong><ul>${list
    .map((item) => `<li>${e(item.detail || item.rule || "Breaks a hard-no rule")}</li>`)
    .join("")}</ul></div>`;
}

function planChips(plan, stats, ui) {
  const blocked = plan.hard_no_audit?.passed === false;
  const items = [chip(blocked ? "Blocked by your hard-no list" : "Nothing on your hard-no list", "shield", blocked ? "error" : "ok")];
  if (ui.draftFirst !== false) items.push(chip("Draft renders at 480p first", "clock"));
  items.push(chip("Nothing posts without you", "lock"));
  if (stats.generatedUsd) items.push(chip(`Est. $${stats.generatedUsd.toFixed(2)}`, "coins", "warn"));
  return `<ul class="sc-chips" aria-label="Safeguards">${items.join("")}</ul>`;
}

/** Figma 29: the plan needs the person's yes. Approval is only ever their click or key. */
export function renderPlan(stage, ctx) {
  const { plan, stats } = stage;
  const blocked = plan.hard_no_audit?.passed === false;
  const open = ctx.ui.detailsOpen !== false;
  const id = "sc-title-plan";
  const draft = ctx.ui.draftFirst === false ? "" : button("Approve draft (480p)", "approve-draft", { kind: "primary", key: "↵", disabled: blocked });
  return cardShell("plan", "warning", id, `
    <header class="sc-head">
      <span class="sc-dot" aria-hidden="true"></span>
      <h2 class="sc-title" id="${id}">${e(ctx.assistant)} is ready to cut ${e(ctx.fileName)}</h2>
      <button type="button" class="sc-toggle" data-studio-action="toggle-details" aria-expanded="${open}" aria-controls="sc-plan-panel">${open ? "Hide details" : "Show details"}</button>
    </header>
    <div class="sc-panel" id="sc-plan-panel"${open ? "" : " hidden"}>
      <p class="sc-plan-line">The plan · version ${e(String(plan.revision ?? 1))}</p>
      ${planStatsRow(stats, plan)}
      <p class="sc-note">${e(costLine(stats))}${ctx.ui.draftFirst === false ? "" : "You see a 480p draft first."}</p>
    </div>
    ${violations(plan)}
    ${planChips(plan, stats, ctx.ui)}
    <footer class="sc-actions">
      ${draft}
      ${button("Approve & render", "approve-render", { kind: draftFirstKind(ctx.ui), key: "⌘↵", disabled: blocked })}
      ${button("Reject", "reject", { kind: "ghost", key: "esc" })}
      ${button("Open in Video studio", "open-studio")}
    </footer>
    ${ctx.notice ? `<p class="sc-status" role="status">${e(ctx.notice)}</p>` : ""}`);
}

function draftFirstKind(ui) {
  return ui.draftFirst === false ? "primary" : "secondary";
}

/** The plan is approved but nothing has been rendered yet. */
export function renderApproved(stage, ctx) {
  const id = "sc-title-approved";
  const draft = ctx.ui.draftFirst === false ? "" : button("Render draft (480p)", "render-draft", { kind: "primary" });
  return cardShell("approved", "success", id, `
    <header class="sc-head"><span class="sc-dot" data-tone="ok" aria-hidden="true"></span>
      <h2 class="sc-title" id="${id}">You approved the plan for ${e(ctx.fileName)}</h2></header>
    <p class="sc-note">Nothing is rendered yet. ${plural(planCuts(stage.plan).dropped, "cut", "cuts")} ready to make.</p>
    <footer class="sc-actions">${draft}${button("Render final", "render-final", { kind: draft ? "secondary" : "primary" })}${button("Open in Video studio", "open-studio")}</footer>
    ${ctx.notice ? `<p class="sc-status" role="status">${e(ctx.notice)}</p>` : ""}`);
}

/** A one-line record in the thread, for a plan that was rejected or a card the person stopped. */
export function renderNote(stage, ctx) {
  const text = stage.kind === "rejected"
    ? "You rejected the plan. Nothing was cut."
    : `You stopped here. ${ctx.fileName} stays in Video studio.`;
  const open = stage.kind === "stopped" ? button("Open in Video studio", "open-studio", { kind: "ghost" }) : "";
  return `<div class="sc-record" data-studio-card data-studio-kind="${stage.kind}" role="status">${icon("check", "xs")}<span>${e(text)}</span>${open}</div>`;
}

/** The render failed. The reason is the daemon's own. */
export function renderFailed(stage, ctx) {
  const id = "sc-title-failed";
  return cardShell("failed", "error", id, `
    <header class="sc-head"><span class="sc-dot" data-tone="error" aria-hidden="true"></span>
      <h2 class="sc-title" id="${id}">The render did not finish</h2></header>
    <p class="sc-alert" role="alert">${e(stage.message)}</p>
    <footer class="sc-actions">${button("Try again", `render-${jobKind(stage.job)}`, { kind: "primary" })}${button("Open in Video studio", "open-studio")}</footer>
    ${ctx.notice ? `<p class="sc-status" role="status">${e(ctx.notice)}</p>` : ""}`);
}
