import { DRAFT_PLATFORMS, draftItems, toastsAfter } from "./creator-plan-actions.js";
import { nleFormats } from "./views/creator-plan-model.js";

function slug(text) {
  return String(text || "video").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "video";
}

/** NLE export, publish bundle, queue drafts and the request-changes form. Nothing here posts anything. */
export function createExportController(root, ctx, hooks) {
  const api = ctx.api;
  const ui = (ctx.state.creatorUi ||= {});

  async function exportNle(formatId) {
    const project = hooks.getProject();
    if (!project?.project_id) throw new Error("Open a project first.");
    const known = nleFormats().find((format) => format.id === formatId);
    if (!known) return;
    const body = { output_dir: `exports/nle/${slug(project.name)}` };
    if (formatId !== "all") body.formats = [formatId];
    if (hooks.getPlan()) body.edit_plan_id = hooks.getPlan().edit_plan_id;
    if (ui.qcId) body.qc_id = ui.qcId;
    const result = await api.mediaNleExport(project.project_id, body);
    ui.nleMenuOpen = false;
    ui.nleOutputDir = result.output_dir;
    hooks.toast(toastsAfter("nle", result));
    hooks.repaintToolbar();
  }

  function toggleMenu(open) {
    ui.nleMenuOpen = open ?? !ui.nleMenuOpen;
    hooks.repaintToolbar();
    if (ui.nleMenuOpen) root.querySelector("[data-nle-menu] [role=menuitem]")?.focus();
  }

  // Drafts are queued with the file that passed the delivery check, never with some other render.
  function checkedOutput() {
    const path = hooks.getQc()?.path || "";
    if (!path) throw new Error("Run the delivery check on a render first.");
    return path;
  }

  async function addItems(planName, items) {
    const media = checkedOutput();
    const plan = await api.studioPlanCreate({ campaign: { name: planName } });
    for (const item of items) {
      await api.studioItemAdd(plan.plan_id, {
        platform: item.id,
        publish_mode: item.mode,
        copy: { title: media.split("/").pop() || "Studio cut", description: "" },
        media: { path: media },
      });
    }
    return plan;
  }

  async function exportBundle() {
    const name = `Bundle: ${checkedOutput().split("/").pop() || "Studio cut"}`;
    const plan = await addItems(name, [{ id: "youtube_short", mode: "export_bundle" }]);
    ctx.state.studioUi = { planId: plan.plan_id };
    hooks.toast({ tone: "success", title: "Publish bundle added to Studio", detail: "Open the calendar item to export it", action: { id: "open-calendar", label: "Open" } });
    hooks.repaintToolbar();
  }

  function openQueue() {
    ui.platforms ||= { youtube_short: true, instagram_reel: true, tiktok_video: true };
    ui.queueOpen = true;
    hooks.repaintOverlays();
    root.querySelector("[data-queue-dialog]")?.focus();
  }

  async function confirmQueue() {
    const items = draftItems(ui.platforms).map((item) => ({ id: item.id, mode: item.mode }));
    if (!items.length) throw new Error("Pick at least one destination first.");
    ui.queueBusy = true;
    hooks.repaintOverlays();
    try {
      const plan = await addItems(`Drafts: ${checkedOutput().split("/").pop() || "Studio cut"}`, items);
      ctx.state.studioUi = { planId: plan.plan_id };
      hooks.toast(toastsAfter("queued", { count: items.length }));
    } finally {
      ui.queueOpen = false;
      ui.queueBusy = false;
      hooks.repaintOverlays();
    }
  }

  function cancelQueue() {
    ui.queueOpen = false;
    hooks.repaintOverlays();
  }

  // The revise drawer keeps its form in `ui.revise`; the page is not re-rendered on each change.
  function reviseField(target) {
    const form = (ui.revise ||= {});
    if (target.dataset.reviseCut) form.cuts = { ...form.cuts, [target.dataset.reviseCut]: target.value };
    else if (target.dataset.reviseShort) form.shorts = { ...form.shorts, [target.dataset.reviseShort]: target.checked };
    else if (target.dataset.reviseBroll) form.broll = { ...form.broll, [target.dataset.reviseBroll]: target.value };
    else if (target.dataset.reviseEmphasis !== undefined) {
      form.emphasis = target.value.split(",").map((word) => word.trim()).filter(Boolean);
    }
  }

  function reviseShift(target) {
    const form = (ui.revise ||= {});
    const id = target.dataset.reviseShift;
    const delta = Number(target.dataset.delta);
    form.shift = { ...form.shift, [id]: form.shift?.[id] === delta ? 0 : delta };
    if (!form.shift[id]) delete form.shift[id];
    hooks.repaintOverlays();
  }

  function addChapter() {
    const time = root.querySelector("[data-revise-chapter-time]")?.value?.trim() || "";
    const label = root.querySelector("[data-revise-chapter-label]")?.value?.trim() || "";
    const match = /^(\d+):([0-5]?\d)$/.exec(time);
    if (!match || !label) throw new Error("Give the chapter a time like 1:35 and a name.");
    const at_us = (Number(match[1]) * 60 + Number(match[2])) * 1_000_000;
    const form = (ui.revise ||= {});
    form.chapters = [...(form.chapters || []), { at_us, label }];
    hooks.repaintOverlays();
  }

  function closeRevise() {
    ui.reviseOpen = false;
    hooks.repaintOverlays();
  }

  return {
    exportNle, toggleMenu, exportBundle, openQueue, confirmQueue, cancelQueue,
    reviseField, reviseShift, addChapter, closeRevise, platforms: DRAFT_PLATFORMS,
  };
}
