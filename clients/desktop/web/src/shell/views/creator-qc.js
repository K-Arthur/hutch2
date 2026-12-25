import { escapeHtml as e } from "../util.js";
import { findingRows, qcSummary } from "./creator-plan-model.js";

const TONE_LABELS = { block: "Blocks delivery", warn: "Warning", dismissed: "Dismissed" };
const STATE_MARK = { pass: "✓", fail: "!", unchecked: "–" };

function frameCell(index, row, url) {
  const loaded = Boolean(url);
  const style = loaded ? ` style="background-image:url(&quot;${e(url)}&quot;);background-position:${index * 50}% 0"` : "";
  const stamp = row.frames[index] != null ? `${(row.frames[index] / 1_000_000).toFixed(2)}s` : "";
  return `<figure class="qc-frame"><span class="qc-frame-img" role="img" aria-label="Frame at ${e(stamp)}" data-qc-frame="${index}" data-loaded="${loaded}"${style}></span><figcaption>${e(stamp)}</figcaption></figure>`;
}

function meter(m) {
  if (m.ratio == null) return "";
  return `<span class="qc-meter" aria-hidden="true"><i style="width:${Math.round(m.ratio * 100)}%"></i></span>`;
}

export function metricTile(m) {
  return `<div class="qc-metric" data-qc-metric="${m.id}" data-state="${m.state}">
    <dt>${e(m.label)}</dt>
    <dd><span class="qc-mark" aria-hidden="true">${STATE_MARK[m.state]}</span><strong>${e(m.value)}</strong>${meter(m)}<small>${e(m.limit)}</small></dd>
  </div>`;
}

function flagThumb(url) {
  const style = url ? ` style="background-image:url(&quot;${e(url)}&quot;);background-position:50% 0"` : "";
  return `<span class="qc-flag-thumb" aria-hidden="true" data-loaded="${Boolean(url)}"${style}></span>`;
}

function findingButton(row, ui) {
  const label = row.resolution === "confirmed_defect" ? "Confirmed defect" : TONE_LABELS[row.tone];
  return `<li><button type="button" class="qc-flag" data-qc-finding="${e(row.id)}" data-tone="${row.tone}">
    ${flagThumb(ui.frameUrls?.[row.id])}<span class="qc-flag-text"><strong>${e(row.label)}</strong><small>at ${e(row.at)}</small></span>
    <span class="qc-flag-tone" data-tone="${row.tone}">${label}</span></button></li>`;
}

function verdict(summary) {
  if (summary.ready) return { tone: "success", label: "Ready for delivery" };
  return summary.blocking
    ? { tone: "error", label: `${summary.blocking} blocking` }
    : { tone: "warning", label: "Needs a look" };
}

function queueLine(summary) {
  if (summary.ready) return `<p class="qc-queue-note">Nothing posts without you. Each draft needs your approval in the calendar.</p>`;
  const n = summary.blocking;
  return `<p class="qc-queue-note" data-tone="warning">Resolve ${n} blocking finding${n === 1 ? "" : "s"} to queue drafts</p>`;
}

/** Delivery check card from Figma `Desktop / 27e`. */
export function renderDeliveryCard(report, job, ui = {}) {
  if (!report) return "";
  const summary = qcSummary(report, job);
  const rows = findingRows(report);
  const { tone, label } = verdict(summary);
  const synthetic = summary.synthetic ? `<hutch-badge tone="neutral" label="Synthetic media disclosed"></hutch-badge>` : "";
  const flags = rows.length ? `<ul class="qc-flags" aria-label="Flagged cuts">${rows.map((row) => findingButton(row, ui)).join("")}</ul>` : "";
  return `<section class="qc-card" data-qc-card data-qc-id="${e(report.qc_id)}" role="region" aria-labelledby="qc-title-${e(report.qc_id)}">
    <header class="qc-head"><div><span class="studio-overline">DELIVERY CHECK</span>
      <h2 class="qc-title" id="qc-title-${e(report.qc_id)}">${e(report.path || "Render")}</h2></div>
      <div class="qc-head-side">${synthetic}<hutch-badge tone="${tone}" label="${label}"></hutch-badge></div></header>
    <dl class="qc-metrics">${summary.metrics.map(metricTile).join("")}</dl>
    ${flags}
    <footer class="qc-foot">${queueLine(summary)}
      <div class="qc-foot-actions">
        <hutch-button kind="ghost" size="sm" data-qc-action="recheck">Check again</hutch-button>
        <hutch-button kind="secondary" size="sm" data-qc-action="open-report"${rows.length ? "" : " disabled"}>Open report</hutch-button>
        <hutch-button kind="primary" size="sm" data-plan-action="queue-drafts"${summary.ready ? "" : " disabled"}>Queue drafts</hutch-button>
      </div></footer>
  </section>`;
}

function audioLine(audio) {
  if (!audio) return "";
  const db = (v) => `${Number(v).toFixed(1).replace("-", "−")} dB`;
  return `<p class="qc-audio">peak ${db(audio.peak_db)} · RMS ${db(audio.rms_db)} · DC offset ${Number(audio.dc_offset).toFixed(3)} · flat factor ${Number(audio.flat_factor).toFixed(1)}</p>`;
}

function choice(value, label, current) {
  return `<label class="qc-choice"><input type="radio" name="qc-resolution" value="${value}" data-qc-choice${current === value ? " checked" : ""}><span>${label}</span></label>`;
}

/** Frame inspector drawer from Figma `Desktop / 27f`. */
export function renderInspector(report, ui = {}) {
  const rows = findingRows(report);
  if (!rows.length) return "";
  const index = Math.max(0, Math.min(rows.length - 1, Number(ui.qcIndex || 0)));
  const row = rows[index];
  const url = ui.frameUrls?.[row.id];
  return `<aside class="qc-drawer" data-qc-inspector data-qc-finding-id="${e(row.id)}" role="dialog" aria-modal="true" aria-labelledby="qc-insp-title" tabindex="-1">
    <header class="qc-drawer-head"><div><span class="studio-overline">FRAME INSPECTOR</span>
      <h2 id="qc-insp-title" class="qc-title">${e(row.label)} at ${e(row.at)}</h2>
      <p class="studio-note">Finding ${index + 1} of ${rows.length}</p></div>
      <div class="qc-nav"><button type="button" class="row-action" data-qc-action="previous" aria-label="Previous finding"${index === 0 ? " disabled" : ""}>‹ <kbd>[</kbd></button>
        <button type="button" class="row-action" data-qc-action="next" aria-label="Next finding"${index === rows.length - 1 ? " disabled" : ""}><kbd>]</kbd> ›</button>
        <button type="button" class="row-action" data-qc-action="close" aria-label="Close inspector">✕</button></div></header>
    <div class="qc-frames">${[0, 1, 2].map((i) => frameCell(i, row, url)).join("")}</div>
    <section class="qc-found"><h3>What Studio found</h3><p>${e(row.detail)}</p>${audioLine(row.audio)}</section>
    <fieldset class="qc-decision"><legend>Your call</legend>
      ${choice("confirmed_defect", "Confirm it is a defect", row.resolution)}
      ${choice("dismissed_intentional", "Dismiss it. It is intentional", row.resolution)}
      <label class="qc-note"><span>Note (optional)</span><textarea rows="2" data-qc-note placeholder="Why it is fine, or what to fix"></textarea></label>
    </fieldset>
    <footer class="qc-drawer-foot">
      <hutch-button kind="primary" size="sm" data-qc-action="confirm">Confirm defect <kbd>↵</kbd></hutch-button>
      <hutch-button kind="secondary" size="sm" data-qc-action="dismiss">Dismiss <kbd>D</kbd></hutch-button>
      <hutch-button kind="ghost" size="sm" data-qc-action="reset">Reset</hutch-button>
    </footer>
  </aside>`;
}
