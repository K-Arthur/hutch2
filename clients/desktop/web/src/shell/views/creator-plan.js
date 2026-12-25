import { escapeHtml as e } from "../util.js";
import { clock, planPhase, planStats } from "./creator-plan-model.js";

const SOURCE_LABELS = { generated: "Generated", library: "Library", none: "None" };

function money(value) {
  return `$${Number(value).toFixed(2)}`;
}

function stat(value, label, sub = "") {
  return `<div class="plan-stat"><dt>${e(label)}</dt><dd><strong>${e(value)}</strong>${sub ? `<span>${e(sub)}</span>` : ""}</dd></div>`;
}

function statRow(stats) {
  const cost = stats.generatedUsd === null ? "—" : money(stats.generatedUsd);
  const costSub = stats.generatedUsd === null ? "Estimate unavailable" : stats.brollSlots ? "generated B-roll" : "no generated B-roll";
  return `<dl class="plan-stats">
    ${stat(`${stats.takesKept} of ${stats.takesTotal}`, "Takes", "kept")}
    ${stat(String(stats.cuts), "Cuts", `${clock(stats.outUs)} out`)}
    ${stat(String(stats.shorts), "Shorts", "9:16")}
    ${stat(String(stats.chapters), "Chapters")}
    ${stat(String(stats.brollSlots), "B-roll slots")}
    ${stat(cost, "Estimate", costSub)}
  </dl>`;
}

function cutRows(plan) {
  const rows = (plan.cut_list || []).slice(0, 5).map((cut) => {
    const drop = cut.action === "drop" || cut.action === "cut";
    return `<li><span class="plan-time">${e(clock(cut.timeline_in_us))}–${e(clock(cut.timeline_out_us))}</span>
      <span class="plan-tag" data-tone="${drop ? "drop" : "keep"}">${drop ? "Drop" : "Keep"}</span>
      <span class="plan-reason">${e(String(cut.reason || "").replace(/_/g, " "))}</span></li>`;
  });
  return rows.join("") || `<li class="plan-none">No cuts proposed.</li>`;
}

function brollRows(plan) {
  const rows = (plan.b_roll_slots || []).slice(0, 4).map((slot) => {
    const cost = slot.source === "generated" && Number.isFinite(Number(slot.estimated_cost_usd)) ? money(slot.estimated_cost_usd) : "";
    return `<li><span class="plan-time">${e(clock(slot.at_us))}</span>
      <span class="plan-reason">${e(slot.label || "B-roll")}</span>
      <span class="plan-tag" data-tone="${e(slot.source || "none")}">${e(SOURCE_LABELS[slot.source] || "None")}</span>${cost ? `<span class="plan-cost">${e(cost)}</span>` : ""}</li>`;
  });
  return rows.join("") || `<li class="plan-none">No B-roll slots.</li>`;
}

function shortRows(plan) {
  const rows = (plan.proposed_shorts || []).slice(0, 3).map((short) => {
    const length = Math.round((Number(short.end_us) - Number(short.start_us)) / 1_000_000);
    const off = short.enabled === false;
    return `<li${off ? ' class="is-off"' : ""}><span class="plan-reason">${e(short.hook_text || short.short_id)}</span>
      <span class="plan-time">${length}s · ${e(short.aspect || "9:16")}${off ? " · off" : ""}</span></li>`;
  });
  return rows.join("") || `<li class="plan-none">No Shorts proposed.</li>`;
}

function chapterLine(plan) {
  const items = (plan.chapter_markers || []).map((m) => `${clock(m.at_us)} ${e(m.label)}`);
  return items.length ? `<p class="plan-chapters">${items.join(" · ")}</p>` : "";
}

function miniCard(title, body) {
  return `<section class="plan-mini"><h3>${e(title)}</h3>${body}</section>`;
}

function details(plan, open) {
  return `<div class="plan-details" id="plan-details-${e(plan.edit_plan_id)}"${open ? "" : " hidden"}>
    ${miniCard("Cuts", `<ul>${cutRows(plan)}</ul>`)}
    ${miniCard("B-roll", `<ul>${brollRows(plan)}</ul>`)}
    ${miniCard("Shorts and chapters", `<ul>${shortRows(plan)}</ul>${chapterLine(plan)}`)}
  </div>`;
}

function chip(text, tone = "") {
  return `<li class="plan-chip"${tone ? ` data-tone="${tone}"` : ""}>${e(text)}</li>`;
}

function chips(plan, stats, ui) {
  const audit = plan.hard_no_audit || {};
  const items = [chip(audit.passed === false ? "Hard-no check blocked" : "Hard-no check passed", audit.passed === false ? "error" : "ok")];
  if (ui.draftFirst !== false) items.push(chip("Draft renders at 480p first"));
  items.push(chip("Nothing posts without you"));
  if (stats.generatedUsd) items.push(chip(`Generated B-roll est. ${money(stats.generatedUsd)}`));
  return `<ul class="plan-chips" aria-label="Safeguards">${items.join("")}</ul>`;
}

function violations(plan) {
  const list = plan.hard_no_audit?.violations || [];
  if (plan.hard_no_audit?.passed !== false || !list.length) return "";
  const lines = list.map((v) => `<li>${e(v.detail || v.rule || "Violates a hard-no rule")}</li>`).join("");
  return `<div class="plan-alert" role="alert"><strong>Studio can't approve this yet.</strong><ul>${lines}</ul></div>`;
}

function button(label, action, { kind = "secondary", key = "", disabled = false } = {}) {
  const hint = key ? ` <kbd>${e(key)}</kbd>` : "";
  return `<hutch-button kind="${kind}" size="sm" data-plan-action="${action}"${disabled ? " disabled" : ""}>${e(label)}${hint}</hutch-button>`;
}

function needsYouActions(plan, ui) {
  const blocked = plan.hard_no_audit?.passed === false;
  const draft = ui.draftFirst === false ? "" : button("Approve draft (480p)", "approve-draft", { key: "↵", disabled: blocked });
  return [
    draft,
    button("Approve & render", "approve-render", { kind: "primary", key: "⌘↵", disabled: blocked }),
    button("Reject", "reject", { kind: "danger", key: "esc" }),
    button("Request changes", "request-changes"),
  ].join("");
}

function actions(plan, phase, ui) {
  if (phase === "approved") {
    const draft = ui.draftFirst === false ? "" : button("Render draft (480p)", "render-draft");
    return draft + button("Render final", "render-final", { kind: "primary" });
  }
  if (phase === "rejected") return button("Request changes", "request-changes", { kind: "primary" });
  return needsYouActions(plan, ui);
}

const PHASE_BADGE = {
  needs_you: ["warning", "Needs you"],
  approved: ["success", "Approved"],
  rejected: ["neutral", "Rejected"],
};

function banner(phase) {
  if (phase === "rejected") return `<p class="plan-banner" role="status">You rejected this plan. Nothing was cut.</p>`;
  if (phase === "approved") return `<p class="plan-banner" data-tone="ok" role="status">Approved. Studio will cut exactly what is listed here.</p>`;
  return "";
}

/** Edit plan approval card, built from Figma `Desktop / 27d` (needs you) and `27e` (approved). */
export function renderPlanCard(plan, ui = {}) {
  const phase = planPhase(plan);
  if (phase === "none") return "";
  const stats = planStats(plan);
  const open = ui.planDetailsOpen !== false;
  const [tone, label] = PHASE_BADGE[phase];
  const id = e(plan.edit_plan_id);
  return `<section class="plan-card" data-plan-card data-plan-id="${id}" data-plan-phase="${phase}" role="region" aria-labelledby="plan-title-${id}" tabindex="-1">
    <header class="plan-head">
      <div><span class="studio-overline">EDIT PLAN · REVISION ${e(String(plan.revision ?? 1))}</span>
        <h2 class="plan-title" id="plan-title-${id}">Review the edit plan before Studio cuts anything</h2></div>
      <div class="plan-head-side"><hutch-badge tone="${tone}" label="${label}"></hutch-badge>
        <button type="button" class="plan-toggle" data-plan-action="toggle-details" aria-expanded="${open}" aria-controls="plan-details-${id}">${open ? "Hide details" : "Show details"}</button></div>
    </header>
    ${banner(phase)}
    ${statRow(stats)}
    ${details(plan, open)}
    ${violations(plan)}
    ${chips(plan, stats, ui)}
    <footer class="plan-actions">${actions(plan, phase, ui)}</footer>
  </section>`;
}
