import { escapeHtml } from "../util.js";

const PLATFORM_LABELS = {
  youtube_long: "YouTube · 16:9",
  youtube_short: "YouTube Short · 9:16",
  instagram_reel: "Instagram · Reel",
  instagram_carousel: "Instagram · Carousel",
  tiktok_video: "TikTok · Video",
  tiktok_carousel: "TikTok · Carousel",
  x_post: "X · Thread",
  linkedin_post: "LinkedIn · Post",
  bluesky_post: "Bluesky · Post",
};

const STATE_LABELS = {
  idea: "Idea",
  draft: "Draft",
  review: "In review",
  scheduled: "Scheduled",
  publishing: "Publishing",
  published: "Published",
  drafted_in_app: "Inbox draft",
  failed: "Failed",
  missed: "Missed",
};

const COPY_LIMITS = {
  x_post: 280,
  bluesky_post: 300,
  linkedin_post: 3000,
  instagram_reel: 2200,
  instagram_carousel: 2200,
  tiktok_video: 2200,
  tiktok_carousel: 2200,
  youtube_short: 5000,
  youtube_long: 5000,
};

function copyOf(item) {
  return item?.copy && typeof item.copy === "object" ? item.copy : {};
}

function titleOf(item) {
  const copy = copyOf(item);
  return copy.title || copy.text || copy.description || "Untitled post";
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
  if (Number.isNaN(d.getTime())) return "";
  return d.toISOString().slice(0, 16);
}

function validationBadges(item) {
  const badges = [];
  const platform = String(item.platform || "");
  const needsMedia = /^(youtube|instagram|tiktok)/.test(platform);
  const media = item?.media || {};
  const hasMedia = Boolean(media.path || (Array.isArray(media.slides) && media.slides.length));
  badges.push(
    needsMedia
      ? [hasMedia ? "success" : "warning", hasMedia ? "Media attached ✓" : "Media missing"]
      : ["neutral", hasMedia ? "Media attached ✓" : "Copy-only OK"],
  );
  if (media.width && media.height) {
    const vertical = Number(media.height) > Number(media.width);
    const wantsVertical = /short|reel|tiktok_video/.test(platform);
    const ok = !wantsVertical || vertical;
    badges.push([ok ? "success" : "warning", `${media.width}×${media.height}${ok ? " ✓" : " (check aspect)"}`]);
  }
  if (Number(media.duration_us || 0) > 0) {
    const secs = Math.round(Number(media.duration_us) / 1_000_000);
    badges.push(["success", `Duration 0:${String(secs).padStart(2, "0")} ✓`]);
  }
  const textLen = `${copyOf(item).title || ""}${bodyOf(item)}`.length;
  const max = COPY_LIMITS[platform] || 2200;
  badges.push([textLen <= max ? "success" : "error", `Copy ${textLen}/${max}${textLen <= max ? " ✓" : " !"}`]);
  const modeOk = item.publish_mode === "dry_run" || item.publish_mode === "export" || Boolean(item.account_id);
  badges.push([modeOk ? "success" : "warning", modeOk ? `Mode: ${item.publish_mode || "dry_run"} ✓` : "Connect account"]);
  return badges
    .map(([tone, label]) => `<hutch-badge tone="${tone}" label="${escapeHtml(label)}"></hutch-badge>`)
    .join("");
}

/**
 * Post Inspector & Approval Card (Figma Desktop / 26b). Shows copy preview,
 * lazily attached media preview, platform validation badges, UTC schedule
 * picker, and Approve & Schedule, Dry Run, Reschedule, Export Bundle, Cancel.
 */
export function renderPostInspector(plan, item) {
  if (!item) {
    return `<section class="studio-panel studio-approval-empty">
      <span class="studio-overline">POST INSPECTOR</span>
      <p class="studio-note">Select a post from the calendar or queue to inspect copy, media, validation badges, and approval controls.</p>
    </section>`;
  }
  const approved = item.approval?.state === "approved";
  const warning = (item.state === "scheduled" || item.state === "review") && !approved;
  const hash = item.content_hash ? String(item.content_hash).slice(0, 23) : "pending schedule";
  const media = item?.media || {};
  const mediaIsVideo = /\.(mp4|mov|webm|mkv)$/i.test(String(media.path || ""));
  const mediaBox = media.path
    ? `<div class="studio-inspector-media" data-inspector-media="${escapeHtml(media.path)}">
        ${
          mediaIsVideo
            ? `<video class="studio-inspector-video" data-studio-video controls playsinline preload="metadata"></video>`
            : `<span class="studio-mono">${escapeHtml(media.path)}</span>`
        }
        <span class="studio-approval-hash">${escapeHtml(media.path.split("/").pop())}</span>
        ${mediaIsVideo ? `<button type="button" class="creator-link-btn" data-studio-action="load-preview" data-media-path="${escapeHtml(media.path)}">Load preview</button>` : ""}
      </div>`
    : `<div class="studio-inspector-media">
        <span class="studio-overline">NO MEDIA</span>
        <span class="studio-note">Copy-only post</span>
      </div>`;
  const tags = Array.isArray(copyOf(item).hashtags) && copyOf(item).hashtags.length
    ? `<p class="studio-approval-hash">${escapeHtml(copyOf(item).hashtags.join(" "))}</p>`
    : "";
  const canApprove = ["idea", "draft", "review", "scheduled", "missed"].includes(item.state || "draft");
  const approveLabel =
    item.state === "scheduled"
      ? approved
        ? "Publish now"
        : "Approve & Schedule"
      : "Approve & Schedule";
  const primaryAction = item.state === "scheduled" && approved ? "publish-item" : "approve-schedule";
  const cancelLabel = item.state === "scheduled" ? "Cancel slot" : "Cancel draft";
  const cancelAction = item.state === "scheduled" ? "deny-item" : "cancel-draft";
  const slotValue = toDatetimeLocal(item.scheduled_for);

  return `<section class="studio-panel studio-approval${warning ? " needs-approval" : ""}" data-approval-item="${escapeHtml(item.item_id)}">
    <div class="creator-player-head">
      <span class="studio-overline" data-tone="${warning ? "warning" : "primary"}">${
        warning ? "POST INSPECTOR · NEEDS APPROVAL" : `POST INSPECTOR · ${escapeHtml((STATE_LABELS[item.state] || item.state || "").toUpperCase())}`
      }</span>
      <div class="creator-player-badges">
        <hutch-badge tone="neutral" label="${escapeHtml(PLATFORM_LABELS[item.platform] || item.platform || "")}"></hutch-badge>
        <hutch-badge tone="${item.state === "published" ? "success" : item.state === "failed" ? "error" : warning ? "warning" : "primary"}" label="${escapeHtml(STATE_LABELS[item.state] || item.state || "")}"></hutch-badge>
      </div>
    </div>
    <div class="studio-inspector-grid">
      ${mediaBox}
      <div class="studio-main-col">
        <div class="studio-copy-box">
          <strong>${escapeHtml(titleOf(item))}</strong>
          <p>${escapeHtml(bodyOf(item) || "No copy yet")}</p>
          ${tags}
        </div>
        <div class="studio-validation-row" role="list" aria-label="Platform validation checks">${validationBadges(item)}</div>
        <label class="studio-picker-row">
          <span>Schedule slot (UTC)</span>
          <input type="datetime-local" value="${escapeHtml(slotValue)}" data-studio-schedule-input aria-label="Schedule slot in UTC">
        </label>
        <p class="studio-approval-hash">content_hash ${escapeHtml(hash)} · approval ${escapeHtml(item.approval?.state || "pending")} · Any edit resets approval and reverts to draft.</p>
      </div>
    </div>
    <div class="studio-approval-actions">
      ${
        canApprove
          ? `<hutch-button kind="primary" size="sm" data-studio-action="${primaryAction}" data-plan-id="${escapeHtml(plan.plan_id)}" data-item-id="${escapeHtml(item.item_id)}">${approveLabel}</hutch-button>`
          : ""
      }
      <hutch-button kind="secondary" size="sm" data-studio-action="dry-run-item" data-plan-id="${escapeHtml(plan.plan_id)}" data-item-id="${escapeHtml(item.item_id)}">Dry Run</hutch-button>
      <hutch-button kind="secondary" size="sm" data-studio-action="reschedule-item" data-plan-id="${escapeHtml(plan.plan_id)}" data-item-id="${escapeHtml(item.item_id)}">Reschedule</hutch-button>
      <hutch-button kind="secondary" size="sm" data-studio-action="export-item" data-plan-id="${escapeHtml(plan.plan_id)}" data-item-id="${escapeHtml(item.item_id)}">Export Bundle</hutch-button>
      ${
        canApprove
          ? `<hutch-button kind="danger" size="sm" data-studio-action="${cancelAction}" data-plan-id="${escapeHtml(plan.plan_id)}" data-item-id="${escapeHtml(item.item_id)}">${cancelLabel}</hutch-button>`
          : ""
      }
    </div>
  </section>`;
}
