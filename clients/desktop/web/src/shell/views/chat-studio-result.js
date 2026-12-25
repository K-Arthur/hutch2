import { escapeHtml as e, icon } from "../util.js";
import { jobKind, planCuts } from "../chat-studio-model.js";
import { button, cardShell } from "./chat-studio.js";
import { clock } from "./creator-plan-model.js";
import { metricTile } from "./creator-qc.js";

// The result cards: "Is this the one?" for a draft (Figma `N2`) and the
// delivery check for a final or a draft with a blocking finding (`Desktop / 29b`).

const SUGGESTIONS = ["Make it shorter", "A different hook", "No captions", "Also make a Reels version"];

function chip(text, glyph, tone = "") {
  return `<li class="sc-chip"${tone ? ` data-tone="${tone}"` : ""}>${glyph ? icon(glyph, "xs") : ""}<span>${e(text)}</span></li>`;
}

function metricOf(stage, id) {
  return stage.qc?.metrics?.find((metric) => metric.id === id) || null;
}

function sentences(stage) {
  const { dropped, removedUs } = planCuts(stage.plan);
  const lines = [
    dropped
      ? `Took out ${dropped} ${dropped === 1 ? "section" : "sections"}, ${clock(removedUs)} shorter.`
      : "Kept every take as it was.",
    `Kept ${stage.stats.takesKept} of ${stage.stats.takesTotal} takes.`,
  ];
  const zone = metricOf(stage, "safe_zone");
  if (zone?.state === "pass") lines.push("Captions sit inside the safe zone.");
  if (!stage.checked) lines.push("Not checked for sound and sync yet.");
  return lines.map((line, index) => {
    const glyph = index === lines.length - 1 && !stage.checked ? "clock" : "check";
    return `<li>${icon(glyph, "xs")}<span>${e(line)}</span></li>`;
  }).join("");
}

function checkChips(stage) {
  if (!stage.checked) return `<ul class="sc-chips"><li class="sc-chip" data-tone="warn">${icon("clock", "xs")}<span>Not checked yet</span></li></ul>`;
  const chips = [];
  const sync = metricOf(stage, "sync");
  const loud = metricOf(stage, "loudness");
  if (sync) chips.push(chip(sync.state === "pass" ? "In sync" : `Sync ${sync.value}`, sync.state === "pass" ? "check" : "alert", sync.state === "fail" ? "error" : ""));
  if (loud) chips.push(chip(`Sound ${loud.value}`, loud.state === "pass" ? "check" : "alert", loud.state === "fail" ? "error" : ""));
  if (stage.synthetic) chips.push(chip("AI clip, labelled", "sparkle"));
  return `<ul class="sc-chips" aria-label="Checks">${chips.join("")}</ul>`;
}

function firstLook(stage) {
  const row = stage.findings.find((finding) => finding.tone !== "dismissed");
  if (!row) return "";
  const text = `${row.label} at ${row.at}`;
  return `<div class="sc-look" data-tone="${row.tone === "block" ? "error" : "warn"}">${icon("alert", "xs")}<span>${e(text)}</span>
    ${button("Show me", "show-finding", { extra: ` data-finding-id="${e(row.id)}"` })}</div>`;
}

function poster(stage, ctx) {
  const total = Number(stage.job?.verification?.duration_us || stage.job?.total_us || 0);
  if (ctx.preview) {
    return `<div class="sc-poster" data-studio-poster data-playing="true"><video class="sc-video" src="${e(ctx.preview)}" controls autoplay preload="metadata" aria-label="480p draft of ${e(ctx.fileName)}"></video></div>`;
  }
  return `<div class="sc-poster" data-studio-poster>
    <button type="button" class="sc-play" data-studio-action="play" aria-label="Play the draft">${icon("play", "lg")}</button>
    <span class="sc-badge">480p draft${total ? ` · ${clock(total)}` : ""}</span>
    <span class="sc-poster-name">${e(ctx.fileName)}</span>
  </div>`;
}

function suggestions() {
  return `<div class="sc-say" role="group" aria-label="Or just say"><span>Or just say:</span>${SUGGESTIONS
    .map((text) => `<button type="button" class="sc-say-chip" data-studio-action="say" data-say="${e(text)}">${e(text)}</button>`)
    .join("")}</div>`;
}

/** Figma N2: a 480p draft is ready. Looks good makes the final; Change goes back to chat. */
export function renderDraft(stage, ctx) {
  const id = "sc-title-draft";
  const total = Number(stage.job?.verification?.duration_us || stage.job?.total_us || 0);
  const title = `${ctx.stem}, draft ${ctx.draftNumber}`;
  const check = stage.checked ? "" : button("Check now", "check-now", { kind: "secondary" });
  return `${cardShell("draft", "ok", id, `
    <div class="sc-draft">
      ${poster(stage, ctx)}
      <div class="sc-draft-body">
        <h2 class="sc-title" id="${id}">${e(title)}</h2>
        <p class="sc-meta">From ${e(ctx.fileName)}${total ? ` · ${e(clock(total))}` : ""}</p>
        <ul class="sc-lines">${sentences(stage)}</ul>
        ${checkChips(stage)}
        ${firstLook(stage)}
        <div class="sc-actions">
          ${button("Looks good, make the final", "looks-good", { kind: "primary" })}
          ${button("Change…", "change")}
          ${button("Stop", "stop", { kind: "ghost" })}
          ${check}
        </div>
        <div class="sc-foot"><p class="sc-note">Nothing posts without you.</p>${button("Open in Video studio", "open-studio", { kind: "ghost" })}</div>
        ${ctx.notice ? `<p class="sc-status" role="status">${e(ctx.notice)}</p>` : ""}
      </div>
    </div>`)}${suggestions()}`;
}

function findingRow(row) {
  const label = row.tone === "block" ? "Blocks delivery" : row.tone === "dismissed" ? "Dismissed" : "Warning";
  return `<li class="sc-finding" data-tone="${row.tone}">
    <span class="sc-finding-text"><strong>${e(row.label)} at ${e(row.at)}</strong><small>${e(row.detail)}</small></span>
    <span class="sc-finding-tone">${e(label)}</span>
    ${button("Inspect", "show-finding", { kind: "ghost", extra: ` data-finding-id="${e(row.id)}"` })}</li>`;
}

function verdict(qc) {
  if (!qc) return { tone: "warn", text: "Not checked yet" };
  if (qc.ready) return { tone: "ok", text: "Ready for delivery" };
  return qc.blocking
    ? { tone: "error", text: `${qc.blocking} blocks delivery` }
    : { tone: "warn", text: "Needs a look" };
}

/** Figma 29b: the delivery check for a render. */
export function renderDelivery(stage, ctx) {
  const id = "sc-title-delivery";
  const { tone, text } = verdict(stage.qc);
  const rows = stage.findings || [];
  const blocking = rows.find((row) => row.tone === "block");
  const where = stage.job?.output ? stage.job.output.split("/").pop() : ctx.fileName;
  const kind = jobKind(stage.job) === "draft" ? "rendered at 480p" : "final render";
  const metrics = stage.qc ? `<dl class="qc-metrics sc-metrics">${stage.qc.metrics.map(metricTile).join("")}</dl>` : "";
  const synthetic = stage.synthetic ? chip("Synthetic media disclosed", "sparkle") : "";
  return cardShell("delivery", tone === "error" ? "error" : tone === "ok" ? "ok" : "warning", id, `
    <header class="sc-head">
      <span class="sc-shield" data-tone="${tone}" aria-hidden="true">${icon("shield", "sm")}</span>
      <div class="sc-head-text"><h2 class="sc-title" id="${id}">Delivery check · ${e(where)}</h2>
        <p class="sc-meta">${stage.checked ? `${stage.checks} checks run · ` : ""}${e(kind)}</p></div>
      <span class="sc-verdict" data-tone="${tone}">${e(text)}</span>
    </header>
    ${metrics}
    ${rows.length ? `<ul class="sc-findings" aria-label="Findings">${rows.map(findingRow).join("")}</ul>` : ""}
    <ul class="sc-chips">${synthetic}${chip("Drafts only. Nothing posts without you", "lock")}</ul>
    <footer class="sc-actions">
      ${button("Open delivery check", "open-check", { kind: "primary" })}
      ${blocking ? button(`Inspect ${blocking.label.toLowerCase()}`, "show-finding", { extra: ` data-finding-id="${e(blocking.id)}"` }) : ""}
      ${button(stage.checked ? "Check again" : "Check now", "check-now", { kind: "ghost" })}
    </footer>
    ${ctx.notice ? `<p class="sc-status" role="status">${e(ctx.notice)}</p>` : ""}`);
}
