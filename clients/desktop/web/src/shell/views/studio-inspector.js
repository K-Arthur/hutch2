import { escapeHtml } from "../util.js";
import { PLATFORM_LABELS, STATE_LABELS, titleOf } from "./studio-model.js";
import { platformFields } from "./studio-fields.js";
import { failingCount, isBlocked, preflightHtml } from "./studio-preflight.js";
import { settingsGroup } from "./studio-settings-model.js";

const e = escapeHtml;

function copyOf(item) {
  return item?.copy && typeof item.copy === "object" ? item.copy : {};
}

function bodyOf(item) {
  const copy = copyOf(item);
  return copy.description || copy.text || (Array.isArray(copy.thread) ? copy.thread.join(" / ") : "") || "";
}

function toDatetimeLocal(iso) {
  if (!iso) return "";
  const raw = String(iso);
  if (/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}/.test(raw)) return raw.slice(0, 16);
  const d = new Date(raw);
  return Number.isNaN(d.getTime()) ? "" : d.toISOString().slice(0, 16);
}

function ratio(media) {
  const w = Number(media.width || 0);
  const h = Number(media.height || 0);
  if (!w || !h) return "";
  const r = w / h;
  if (Math.abs(r - 9 / 16) < 0.02) return "9:16";
  if (Math.abs(r - 16 / 9) < 0.02) return "16:9";
  if (Math.abs(r - 4 / 5) < 0.02) return "4:5";
  return `${w}×${h}`;
}

function clock(us) {
  const secs = Math.round(Number(us || 0) / 1_000_000);
  return `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;
}

function mediaTile(item) {
  const media = item?.media || {};
  if (!media.path) {
    return `<div class="studio-inspector-media"><span class="studio-overline">NO MEDIA</span><span class="studio-note">Copy-only post</span></div>`;
  }
  const isVideo = /\.(mp4|mov|webm|mkv)$/i.test(String(media.path));
  const kind = ratio(media);
  const size = [media.width && media.height ? `${media.width}×${media.height}` : "", media.duration_us ? clock(media.duration_us) : ""]
    .filter(Boolean)
    .join(" · ");
  const frame = isVideo
    ? `<div class="studio-phone"><video class="studio-inspector-video" data-studio-video playsinline preload="metadata"></video></div>`
    : `<div class="studio-phone"><span class="studio-mono">${e(String(media.path).split("/").pop())}</span></div>`;
  return `<div class="studio-inspector-media" data-inspector-media="${e(media.path)}">
    ${frame}
    <span class="studio-inspector-kind">${e(kind ? `${kind} ${isVideo ? "VIDEO" : "IMAGE"}` : isVideo ? "VIDEO" : "IMAGE")}</span>
    <span class="studio-approval-hash">${e(String(media.path).split("/").pop())}</span>
    ${size ? `<span class="studio-approval-hash">${e(size)}</span>` : ""}
    ${isVideo ? `<button type="button" class="creator-link-btn" data-studio-action="load-preview" data-media-path="${e(media.path)}">Load preview</button>` : ""}
  </div>`;
}

function fieldsPanel(item, ids) {
  const fields = platformFields(item);
  if (!fields) return "";
  const rows = fields.rows.map((r) => `<div class="studio-field-row"><dt>${e(r.label)}</dt><dd>${e(r.value)}</dd></div>`).join("");
  const link = settingsGroup(item.platform)
    ? `<button type="button" class="creator-link-btn" data-studio-action="open-settings" ${ids}>Platform settings</button>`
    : "";
  return `<div class="studio-fields-panel" data-platform-fields="${e(fields.group)}">
    <div class="studio-fields-head"><span class="studio-overline">PLATFORM FIELDS · ${e(fields.title)}</span>${link}</div>
    <dl class="studio-fields">${rows}</dl>
  </div>`;
}

function syntheticBadge(item) {
  const synthetic = copyOf(item).altered_or_synthetic_content === true || item?.media?.altered_or_synthetic_content === true;
  return synthetic ? `<span class="studio-synth-badge">AI / Synthetic disclosure required</span>` : "";
}

function stateTone(item, warning) {
  if (item.state === "published") return "success";
  if (item.state === "failed") return "error";
  return warning ? "warning" : "primary";
}

function actionsHtml(item, ids, { blocked, approved }) {
  const canApprove = ["idea", "draft", "review", "scheduled", "missed", "failed"].includes(item.state || "draft");
  const publishNow = item.state === "scheduled" && approved;
  const primary = publishNow ? "publish-item" : "approve-schedule";
  const label = publishNow ? "Publish now" : "Approve & Schedule";
  const cancelAction = item.state === "scheduled" ? "deny-item" : "cancel-draft";
  const cancelLabel = item.state === "scheduled" ? "Cancel slot" : "Cancel draft";
  const btn = (kind, action, text, extra = "") =>
    `<hutch-button kind="${kind}" size="sm" data-studio-action="${action}" ${ids}${extra}>${text}</hutch-button>`;
  return [
    canApprove ? btn("primary", primary, label, blocked && !publishNow ? " disabled" : "") : "",
    canApprove && item.platform === "tiktok_video" ? btn("secondary", "send-tiktok-drafts", "Send to TikTok Drafts", blocked ? " disabled" : "") : "",
    btn("secondary", "dry-run-item", "Dry Run"),
    btn("secondary", "reschedule-item", "Reschedule"),
    btn("secondary", "export-item", "Export Bundle"),
    canApprove ? btn("danger", cancelAction, cancelLabel) : "",
  ].join("");
}

/**
 * Post Inspector & Approval Card (Figma Desktop / 26d): media, copy, the
 * platform's own fields, and the daemon's pre-flight checks side by side, then
 * the schedule slot and actions. `pre` is `{report}` or `{error}` from the
 * pre-flight route; Approve is disabled while any check fails.
 */
export function renderPostInspector(plan, item, pre) {
  if (!item) {
    return `<section class="studio-panel studio-approval-empty">
      <span class="studio-overline">POST INSPECTOR</span>
      <p class="studio-note">Select a post from the calendar or queue to inspect copy, media, platform fields, pre-flight checks, and approval controls.</p>
    </section>`;
  }
  const approved = item.approval?.state === "approved";
  const warning = (item.state === "scheduled" || item.state === "review") && !approved;
  const blocked = isBlocked(pre);
  const ids = `data-plan-id="${e(plan.plan_id)}" data-item-id="${e(item.item_id)}"`;
  const hash = item.content_hash ? String(item.content_hash).slice(0, 23) : "pending schedule";
  const tags = Array.isArray(copyOf(item).hashtags) && copyOf(item).hashtags.length
    ? `<p class="studio-approval-hash">${e(copyOf(item).hashtags.join(" "))}</p>`
    : "";
  const stateLabel = STATE_LABELS[item.state] || item.state || "";
  const note = blocked
    ? `<span class="studio-blocked-note" role="status">Approve blocked · ${failingCount(pre)} failing pre-flight check${failingCount(pre) === 1 ? "" : "s"}</span>`
    : "";

  return `<section class="studio-panel studio-approval${warning ? " needs-approval" : ""}" data-approval-item="${e(item.item_id)}" data-preflight-blocked="${blocked}">
    <div class="creator-player-head">
      <span class="studio-overline" data-tone="${warning ? "warning" : "primary"}">${
        warning ? "POST INSPECTOR · NEEDS APPROVAL" : `POST INSPECTOR · ${e(stateLabel.toUpperCase())}`
      }</span>
      <div class="creator-player-badges">
        <hutch-badge tone="neutral" label="${e(PLATFORM_LABELS[item.platform] || item.platform || "")}"></hutch-badge>
        <hutch-badge tone="${stateTone(item, warning)}" label="${e(stateLabel)}"></hutch-badge>
      </div>
    </div>
    <div class="studio-inspector-grid">
      ${mediaTile(item)}
      <div class="studio-insp-mid">
        <div class="studio-copy-box">
          <strong>${e(titleOf(item))}</strong>
          <p>${e(bodyOf(item) || "No copy yet")}</p>
          ${tags}
          ${syntheticBadge(item)}
        </div>
        ${fieldsPanel(item, ids)}
      </div>
      ${preflightHtml(pre)}
    </div>
    <div class="studio-slot-row">
      <label class="studio-picker-row">
        <span>Schedule slot (UTC)</span>
        <input type="datetime-local" value="${e(toDatetimeLocal(item.scheduled_for))}" data-studio-schedule-input aria-label="Schedule slot in UTC">
      </label>
      ${note}
    </div>
    <p class="studio-approval-hash">content_hash ${e(hash)} · approval ${e(item.approval?.state || "pending")} · Any edit resets approval and reverts to draft.</p>
    <div class="studio-approval-actions">${actionsHtml(item, ids, { blocked, approved })}</div>
  </section>`;
}
