import { escapeHtml } from "./util.js";
import { parseHash } from "./router.js";
import { releaseVideoElement } from "./creator-video-controller.js";
import { closeSettingsDrawer, openSettingsDrawer } from "./studio-settings-drawer.js";
import { approveAndSchedule, dryRunMessage, sendToTikTokDrafts } from "./studio-item-actions.js";
import { itemLabel, setStudioNotice as setNotice } from "./studio-notice.js";

const NEEDS_CLEAR_PREFLIGHT = new Set(["approve-schedule", "send-tiktok-drafts"]);

const PLATFORMS = [
  "youtube_short",
  "instagram_reel",
  "tiktok_video",
  "x_post",
  "linkedin_post",
  "bluesky_post",
  "youtube_long",
  "instagram_carousel",
  "instagram_image",
  "tiktok_carousel",
];

function studioUi(ctx) {
  ctx.state.studioUi ||= {};
  return ctx.state.studioUi;
}

function isoAfter(seconds) {
  return new Date(Date.now() + seconds * 1000).toISOString().replace(/\.\d{3}Z$/, "Z");
}

function pickedSlotIso(view) {
  const raw = String(view.querySelector("[data-studio-schedule-input]")?.value || "").trim();
  if (!raw) return isoAfter(300);
  if (/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}$/.test(raw)) return `${raw}:00Z`;
  if (/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/.test(raw)) return raw;
  const d = new Date(raw);
  return Number.isNaN(d.getTime()) ? isoAfter(300) : d.toISOString().replace(/\.\d{3}Z$/, "Z");
}

function closeModal() {
  document.querySelector("[data-studio-modal]")?.remove();
}

function openModal(title, bodyHtml, onSubmit) {
  closeModal();
  const host = document.createElement("div");
  host.className = "modal-backdrop";
  host.dataset.studioModal = "true";
  host.innerHTML = `<div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-label="${escapeHtml(title)}">
    <div class="modal-head">
      <h2 class="modal-title">${escapeHtml(title)}</h2>
      <button type="button" class="modal-close" data-studio-close aria-label="Close">×</button>
    </div>
    <form class="modal-body" data-studio-form>
      ${bodyHtml}
      <p class="modal-error" data-studio-error hidden></p>
      <div class="modal-foot">
        <hutch-button kind="ghost" size="sm" type="button" data-studio-close>Cancel</hutch-button>
        <hutch-button kind="primary" size="sm" type="submit">Save</hutch-button>
      </div>
    </form>
  </div>`;
  document.body.appendChild(host);
  host.addEventListener("keydown", (event) => {
    if (event.key === "Escape") { event.preventDefault(); closeModal(); }
  });
  host.addEventListener("click", (event) => {
    if (event.target === host || event.target.closest?.("[data-studio-close]")) closeModal();
  });
  host.querySelector("[data-studio-form]")?.addEventListener("submit", async (event) => {
    event.preventDefault();
    const errorEl = host.querySelector("[data-studio-error]");
    try {
      await onSubmit(new FormData(event.target));
      closeModal();
    } catch (error) {
      if (errorEl) { errorEl.hidden = false; errorEl.textContent = error?.message || String(error); }
    }
  });
}

function options(values, selected, labels = {}) {
  return values.map((v) => `<option value="${escapeHtml(v)}"${v === selected ? " selected" : ""}>${escapeHtml(labels[v] || v)}</option>`).join("");
}

function openNewPost(main, ctx) {
  const plans = ctx.data?.studio?.plans || [];
  const planField = plans.length
    ? `<label class="modal-field"><span>Plan</span><select name="plan_id">${plans.map((p) => `<option value="${escapeHtml(p.plan_id)}">${escapeHtml(p.campaign?.name || p.plan_id)}</option>`).join("")}</select></label>`
    : `<label class="modal-field"><span>New plan name</span><input type="text" name="campaign" required placeholder="Product launch"></label>`;
  const body = `${planField}
    <label class="modal-field"><span>Platform</span><select name="platform">${options(PLATFORMS, "youtube_short")}</select></label>
    <label class="modal-field"><span>Title</span><input type="text" name="title" required placeholder="Launch cut"></label>
    <label class="modal-field"><span>Caption or text</span><textarea name="description" rows="3" placeholder="Copy for this platform"></textarea></label>
    <label class="modal-field"><span>Media path (optional)</span><input type="text" name="media_path" placeholder="renders/launch-short.mp4"></label>
    <label class="modal-field"><span>Scheduled slot (UTC, optional)</span><input type="text" name="scheduled_for" placeholder="${isoAfter(3600)}"></label>
    <label class="modal-field"><span>Publish mode</span><select name="publish_mode">${options(["dry_run", "export", "direct", "inbox"], "dry_run", { dry_run: "Dry run", export: "Export Bundle", direct: "Direct (connected account)", inbox: "TikTok Inbox draft" })}</select></label>`;
  openModal("New post", body, async (data) => {
    let planId = String(data.get("plan_id") || "");
    if (!planId) {
      const plan = await ctx.api.studioPlanCreate({ campaign: { name: String(data.get("campaign") || "Content plan").trim() } });
      planId = plan.plan_id;
    }
    const payload = {
      platform: String(data.get("platform") || "youtube_short"),
      publish_mode: String(data.get("publish_mode") || "dry_run"),
      copy: { title: String(data.get("title") || "").trim(), description: String(data.get("description") || "").trim() },
    };
    const mediaPath = String(data.get("media_path") || "").trim();
    if (mediaPath) payload.media = { path: mediaPath };
    const slot = String(data.get("scheduled_for") || "").trim();
    if (slot) payload.scheduled_for = slot;
    await ctx.api.studioItemAdd(planId, payload);
    studioUi(ctx).planId = planId;
    studioUi(ctx).selectedItemId = null;
    await ctx.refreshRoute();
    setNotice(main, "Post added as a draft.");
  });
}

function openWorkflow(main, ctx) {
  const workflows = ctx.data?.studio?.workflows || [];
  const templates = workflows.map((item) => item.id);
  const selected = templates[0] || "launch_pipeline";
  const labels = Object.fromEntries(workflows.map((item) => [item.id, item.name]));
  const defaults = new Set(workflows[0]?.default_platforms || ["x_post", "linkedin_post", "bluesky_post"]);
  const boxes = PLATFORMS.map((p) => `<label class="studio-check"><input type="checkbox" name="platform" value="${escapeHtml(p)}"${defaults.has(p) ? " checked" : ""}> ${escapeHtml(p)}</label>`).join("");
  const body = `<label class="modal-field"><span>Template</span><select name="template">${options(templates, selected, labels)}</select></label>
    <label class="modal-field"><span>Campaign name</span><input type="text" name="campaign" value="Creator plan" required></label>
    <div class="modal-field"><span>Platforms</span><div class="studio-check-grid">${boxes}</div></div>
    <label class="modal-field"><span>First slot (UTC)</span><input type="text" name="start" value="${isoAfter(60)}" required></label>
    <label class="modal-field"><span>Interval (seconds)</span><input type="number" name="interval_seconds" value="300" min="1" max="86400"></label>`;
  openModal("Run workflow", body, async (data) => {
    const platforms = data.getAll("platform");
    const run = await ctx.api.studioWorkflowRun({
      template: String(data.get("template") || "launch_pipeline"),
      campaign: { name: String(data.get("campaign") || "Creator plan").trim() },
      base_copy: { title: String(data.get("campaign") || "Creator plan").trim(), description: "" },
      platforms: platforms.length ? platforms : ["x_post"],
      schedule: { start: String(data.get("start") || isoAfter(60)).trim(), interval_seconds: Number(data.get("interval_seconds") || 300), timezone: "UTC" },
    });
    studioUi(ctx).planId = run.plan_id;
    studioUi(ctx).selectedItemId = null;
    await ctx.refreshRoute();
    setNotice(main, `Workflow created ${(run.items || []).length} items.`);
  });
}

function findItem(ctx, planId, itemId) {
  const plan = (ctx.data?.studio?.plans || []).find((p) => p.plan_id === planId);
  return plan?.items?.find((i) => i.item_id === itemId);
}

function blockedMessage(view) {
  const blocked = view.querySelector("[data-preflight-blocked='true']");
  if (!blocked) return "";
  const fails = view.querySelectorAll(".pf-row[data-status='fail']").length;
  return `Approve is blocked: ${fails || "a"} pre-flight check${fails === 1 ? "" : "s"} failing. Fix the post or its platform settings first.`;
}

async function runItemAction(main, view, ctx, action, node) {
  const planId = node.dataset.planId || studioUi(ctx).planId;
  const itemId = node.dataset.itemId || studioUi(ctx).selectedItemId;
  if (!planId || !itemId) return;
  const slot = pickedSlotIso(view);
  const done = async (text) => {
    await ctx.refreshRoute();
    setNotice(main, text);
  };
  try {
    const item = findItem(ctx, planId, itemId) || { item_id: itemId };
    const label = itemLabel(item);
    const blocked = NEEDS_CLEAR_PREFLIGHT.has(action) ? blockedMessage(view) : "";
    if (blocked) {
      setNotice(main, blocked, "error");
    } else if (action === "approve-schedule") {
      await approveAndSchedule(ctx.api, planId, item, slot);
      await done(`Approved & scheduled “${label}” for ${slot}.`);
    } else if (action === "send-tiktok-drafts") {
      await sendToTikTokDrafts(ctx.api, planId, item, slot);
      await done(`Sent “${label}” to your TikTok drafts. Finish posting in the TikTok app.`);
    } else if (action === "dry-run-item") {
      const res = await ctx.api.studioItemAction(planId, itemId, "validate", {});
      setNotice(main, dryRunMessage(`“${label}”`, res));
    } else if (action === "reschedule-item") {
      await ctx.api.studioItemAction(planId, itemId, "reschedule", { scheduled_for: slot, timezone: "UTC" });
      await done(`Rescheduled “${label}” to ${slot}. Approval reset.`);
    } else if (action === "cancel-draft") {
      await ctx.api.studioItemDelete(planId, itemId);
      studioUi(ctx).selectedItemId = null;
      await done(`Cancelled draft “${label}”.`);
    } else if (action === "deny-item") {
      await ctx.api.studioItemAction(planId, itemId, "approve", { approved: false, decided_by: "desktop" });
      await done(`Released the schedule slot for “${label}”.`);
    } else if (action === "publish-item") {
      await ctx.api.studioItemAction(planId, itemId, "publish", {});
      await done(`Publish dispatched for “${label}”.`);
    } else if (action === "export-item") {
      const res = await ctx.api.studioItemAction(planId, itemId, "export", {});
      setNotice(main, `Export Bundle written to ${res?.bundle_dir || "exports folder"}.`);
    }
  } catch (error) {
    setNotice(main, error?.message || String(error), "error");
    ctx.showError?.(error);
  }
}

export function bindStudio(main, ctx) {
  const view = main.querySelector("[data-studio-view]");
  if (!view) return () => {};
  const mediaState = { previewId: "", blobUrl: "" };
  const releaseMedia = () => {
    releaseVideoElement(view.querySelector("[data-studio-video]"), mediaState, ctx.api);
  };
  let disposed = false;
  const onHashChange = () => {
    if (parseHash().name !== "studio") {
      // A route refresh re-binds the view and must keep the drawer; leaving studio closes it.
      closeSettingsDrawer();
      cleanup();
    }
  };
  const cleanup = () => {
    if (disposed) return;
    disposed = true;
    releaseMedia();
    window.removeEventListener("hashchange", onHashChange);
    window.removeEventListener("pagehide", cleanup);
    window.removeEventListener("beforeunload", cleanup);
  };
  window.addEventListener("hashchange", onHashChange);
  window.addEventListener("pagehide", cleanup);
  window.addEventListener("beforeunload", cleanup);

  view.addEventListener("change", async (event) => {
    const planSel = event.target?.closest?.("[data-studio-plan]");
    if (planSel) {
      releaseMedia();
      studioUi(ctx).planId = planSel.value;
      studioUi(ctx).selectedItemId = null;
      await ctx.refreshRoute();
    }
  });

  view.addEventListener("click", async (event) => {
    const path = event.composedPath();
    const viewMode = path.find((n) => n?.dataset?.studioViewMode !== undefined);
    if (viewMode) {
      studioUi(ctx).viewMode = viewMode.dataset.studioViewMode;
      await ctx.refreshRoute();
      return;
    }
    const stateBtn = path.find((n) => n?.dataset?.studioStateFilter !== undefined);
    if (stateBtn) {
      releaseMedia();
      studioUi(ctx).stateFilter = stateBtn.dataset.studioStateFilter;
      await ctx.refreshRoute();
      return;
    }
    const platformChip = path.find((n) => n?.dataset?.studioPlatformChip !== undefined);
    if (platformChip) {
      releaseMedia();
      studioUi(ctx).platformFilter = platformChip.dataset.studioPlatformChip;
      await ctx.refreshRoute();
      return;
    }
    const weekBtn = path.find((n) => n?.dataset?.studioWeek !== undefined);
    if (weekBtn) {
      const delta = Number(weekBtn.dataset.studioWeek);
      studioUi(ctx).weekOffset = delta === 0 ? 0 : Number(studioUi(ctx).weekOffset || 0) + delta;
      await ctx.refreshRoute();
      return;
    }
    const selectItem = path.find((n) => n?.dataset?.studioSelectItem !== undefined);
    if (selectItem) {
      releaseMedia();
      studioUi(ctx).planId = selectItem.dataset.planId || studioUi(ctx).planId;
      studioUi(ctx).selectedItemId = selectItem.dataset.studioSelectItem;
      await ctx.refreshRoute();
      return;
    }
    const actionNode = path.find((n) => n?.dataset?.studioAction !== undefined);
    if (!actionNode) return;
    const action = actionNode.dataset.studioAction;
    if (action === "new-post") openNewPost(main, ctx);
    else if (action === "workflow-run") openWorkflow(main, ctx);
    else if (action === "open-settings") {
      const planId = actionNode.dataset.planId || studioUi(ctx).planId;
      const itemId = actionNode.dataset.itemId || studioUi(ctx).selectedItemId;
      openSettingsDrawer(ctx, planId, itemId, { notice: (text, tone) => setNotice(main, text, tone) });
    }
    else if (action === "load-preview") {
      releaseMedia();
      const target = actionNode.dataset.mediaPath;
      const opened = await ctx.api.mediaPreviewOpen(target);
      if (opened?.ok && opened.url && !disposed) {
        mediaState.previewId = opened.preview_id;
        const vid = view.querySelector("[data-studio-video]");
        if (vid) { vid.src = opened.url; vid.load?.(); }
      } else if (opened?.message) {
        setNotice(main, opened.message, "error");
      }
    } else {
      await runItemAction(main, view, ctx, action, actionNode);
    }
  });
  return cleanup;
}
