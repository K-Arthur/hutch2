import { escapeHtml } from "./util.js";
import { emptyState } from "./rows.js";

const ENGINE_DOWN = new Set([
  "connecting",
  "disconnected",
  "error",
  "stopped",
  "crashed",
  "unreachable",
]);

function daemonDown(daemon) {
  if (daemon?.connection && daemon.connection !== "connected") return true;
  return ENGINE_DOWN.has(daemon?.state);
}

function sourceHref(source, fallback) {
  const href = source?.href;
  if (typeof href === "string" && href.startsWith("#/")) return href;
  return fallback;
}

function sourceControl(line) {
  const source = line.source || {};
  const kind = source.kind || "";
  if (kind === "approval") {
    const id = source.id || "";
    const href = sourceHref(source, `#/approvals?approval=${encodeURIComponent(id)}`);
    return `<a class="row-action" href="${escapeHtml(href)}" data-brief-source="approval" data-brief-link="${escapeHtml(
      id,
    )}">Open approval</a>`;
  }
  if (kind === "run") {
    const id = source.id || "";
    const href = sourceHref(source, `#/runs/${encodeURIComponent(id)}`);
    return `<a class="row-action" href="${escapeHtml(href)}" data-brief-source="run" data-brief-run="${escapeHtml(
      id,
    )}">Open run</a>`;
  }
  const target = `#/source?line=${encodeURIComponent(line.line_id || "")}`;
  if (["mail", "folder", "calendar"].includes(kind)) {
    const removed = source.change === "removed";
    return `<a class="row-action" href="${escapeHtml(target)}" data-brief-source="${escapeHtml(
      kind,
    )}" data-brief-source-change="${escapeHtml(source.change || "")}" data-brief-link="${escapeHtml(
      source.id || "",
    )}">${removed ? "View removed record" : "View record"}</a>`;
  }
  return `<a class="row-action" href="${escapeHtml(target)}" data-brief-source="${escapeHtml(
    kind || "record",
  )}" data-brief-link="${escapeHtml(source.id || "")}">View record</a>`;
}

function lineHtml(line) {
  return `<li class="brief-line" data-brief-line="${escapeHtml(line.line_id || "")}" data-brief-kind="${escapeHtml(
    line.kind || "",
  )}">
    <span class="brief-line-text">${escapeHtml(line.text || "")}</span>
    ${sourceControl(line)}
  </li>`;
}

function sectionHtml(key, title, lines) {
  const items = (lines || []).map(lineHtml).join("");
  return `<section class="brief-section" data-brief-section="${key}" data-brief-empty="${
    (lines || []).length === 0
  }" aria-label="${escapeHtml(title)}">
    <h3 class="brief-section-title">${escapeHtml(title)}</h3>
    <ul class="brief-lines">${items}</ul>
  </section>`;
}

export function renderMorningBrief(brief) {
  const audit = brief.standing_rules || {};
  const sections = [
    sectionHtml("priorities", "Priorities", brief.priorities),
    sectionHtml("overnight-changes", "Overnight changes", brief.overnight_changes),
    sectionHtml("waiting-approvals", "Waiting approvals", brief.waiting_approvals),
  ].join("");
  const auditLine = lineHtml(audit);
  return `<section class="brief-view" data-morning-brief data-brief-state="ready" data-brief-id="${escapeHtml(
    brief.brief_id || "",
  )}" aria-label="Morning brief">
    <header class="brief-head">
      <span class="brief-title">Morning brief</span>
      <span class="brief-prepared" data-brief-prepared>Prepared ${escapeHtml(brief.prepared_at || "")}</span>
      <span class="brief-schedule" data-brief-scheduled>${escapeHtml(
        brief.scheduled_for_local || brief.scheduled_for || "",
      )}${brief.timezone ? ` · ${escapeHtml(brief.timezone)}` : ""}</span>
    </header>
    <p class="brief-summary" data-brief-summary>${escapeHtml(brief.summary || "")}</p>
    <div class="brief-sections">
      ${sections}
      <section class="brief-section" data-brief-section="standing-rules" aria-label="Standing rules audit">
        <h3 class="brief-section-title">Standing rules audit</h3>
        <ul class="brief-lines brief-audit-line">${auditLine}</ul>
      </section>
    </div>
  </section>`;
}

export function renderBriefSlot(brief, daemon) {
  if (daemonDown(daemon)) return "";
  if (brief?.status === "unavailable") {
    return `<section class="brief-slot" data-brief-state="unavailable">${emptyState(
      "The morning brief could not be read",
      brief?.error?.message || "The engine service did not answer.",
    )}</section>`;
  }
  if (brief?.status === "ready" && brief.brief) return renderMorningBrief(brief.brief);
  if (brief?.status === "not_ready") {
    return `<section class="brief-slot" data-brief-state="not-ready">${emptyState(
      "No brief yet",
      "Hutch prepares the morning brief from your local records. When the first one is produced, it appears here.",
    )}</section>`;
  }
  return "";
}
