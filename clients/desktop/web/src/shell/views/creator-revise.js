import { escapeHtml as e } from "../util.js";
import { clock } from "./creator-plan-model.js";

const SOURCES = [["generated", "Generated"], ["library", "Library"], ["none", "None"]];
const SHIFTS = [[-500_000, "−0.5 s"], [500_000, "+0.5 s"]];

function cutRow(cut, form) {
  const current = form.cuts?.[cut.segment_id] || (cut.action === "drop" ? "drop" : "keep");
  const radios = ["keep", "drop"]
    .map((value) => `<label><input type="radio" name="cut-${e(cut.segment_id)}" data-revise-cut="${e(cut.segment_id)}" value="${value}"${current === value ? " checked" : ""}>${value === "keep" ? "Keep" : "Drop"}</label>`)
    .join("");
  return `<li><span class="plan-time">${e(clock(cut.timeline_in_us))}</span><span class="plan-reason">${e(String(cut.reason || "").replace(/_/g, " "))}</span><span class="revise-radios">${radios}</span></li>`;
}

function shortRow(short, form) {
  const on = form.shorts?.[short.short_id] ?? short.enabled !== false;
  return `<li><label class="revise-check"><input type="checkbox" data-revise-short="${e(short.short_id)}"${on ? " checked" : ""}><span>${e(short.hook_text || short.short_id)}</span></label></li>`;
}

function brollRow(slot, form) {
  const current = form.broll?.[slot.slot_id] || slot.source || "none";
  const options = SOURCES.map(([value, label]) => `<option value="${value}"${current === value ? " selected" : ""}>${label}</option>`).join("");
  return `<li><span class="plan-time">${e(clock(slot.at_us))}</span><span class="plan-reason">${e(slot.label || "B-roll")}</span>
    <select data-revise-broll="${e(slot.slot_id)}" aria-label="B-roll source for ${e(slot.label || slot.slot_id)}">${options}</select></li>`;
}

function shiftRow(zoom, form) {
  const current = form.shift?.[zoom.zoom_id] || 0;
  const buttons = SHIFTS.map(([delta, label]) => `<button type="button" class="row-action" data-revise-shift="${e(zoom.zoom_id)}" data-delta="${delta}" aria-pressed="${current === delta}">${label}</button>`).join("");
  return `<li><span class="plan-time">${e(clock(zoom.at_us))}</span><span class="plan-reason">Punch-in ${e(String(zoom.scale || ""))}×</span><span class="revise-radios">${buttons}</span></li>`;
}

function section(title, rows, empty) {
  return `<section class="revise-section"><h3>${e(title)}</h3><ul>${rows.join("") || `<li class="plan-none">${e(empty)}</li>`}</ul></section>`;
}

function chapterAdd(form) {
  const chips = (form.chapters || []).map((c) => `<span class="plan-chip">${e(clock(c.at_us))} ${e(c.label)}</span>`).join("");
  return `<section class="revise-section"><h3>Chapters</h3>
    <div class="revise-add"><input type="text" data-revise-chapter-time placeholder="1:35" aria-label="Chapter time (m:ss)" size="5">
      <input type="text" data-revise-chapter-label placeholder="Chapter name" aria-label="Chapter name">
      <button type="button" class="row-action" data-revise-action="add-chapter">Add</button></div>${chips}</section>`;
}

function emphasis(form) {
  return `<section class="revise-section"><h3>Caption emphasis</h3>
    <label class="qc-note"><span>Words to highlight, separated by commas</span>
    <input type="text" data-revise-emphasis value="${e((form.emphasis || []).join(", "))}" placeholder="ninety days, fifty percent"></label></section>`;
}

/** Request changes drawer from Figma `Desktop / 27g`. Sends only edits the daemon's revise route understands. */
export function renderReviseDrawer(plan, ui = {}) {
  const form = ui.revise || {};
  return `<aside class="qc-drawer revise-drawer" data-revise-drawer role="dialog" aria-modal="true" aria-labelledby="revise-title" tabindex="-1">
    <header class="qc-drawer-head"><div><span class="studio-overline">REQUEST CHANGES</span>
      <h2 id="revise-title" class="qc-title">What should change?</h2>
      <p class="studio-note">Studio re-renders only the segments you touch.</p></div>
      <button type="button" class="row-action" data-revise-action="close" aria-label="Close">✕</button></header>
    <div class="revise-body">
      ${section("Cuts", (plan.cut_list || []).map((c) => cutRow(c, form)), "No cuts to change.")}
      ${section("Shorts", (plan.proposed_shorts || []).map((s) => shortRow(s, form)), "No Shorts proposed.")}
      ${section("B-roll", (plan.b_roll_slots || []).map((s) => brollRow(s, form)), "No B-roll slots.")}
      ${section("Punch-ins", (plan.zooms_and_punch_ins || []).map((z) => shiftRow(z, form)), "No punch-ins.")}
      ${chapterAdd(form)}
      ${emphasis(form)}
    </div>
    <footer class="qc-drawer-foot">
      <hutch-button kind="secondary" size="sm" data-revise-action="send">Send changes</hutch-button>
      <hutch-button kind="primary" size="sm" data-revise-action="send-approve">Send and approve the difference</hutch-button>
    </footer>
  </aside>`;
}
