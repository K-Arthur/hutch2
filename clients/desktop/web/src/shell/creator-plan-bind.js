import { createExportController } from "./creator-export-controller.js";
import { createPlanController } from "./creator-plan-controller.js";
import { createQcController } from "./creator-qc-controller.js";
import { createStartController } from "./creator-start-controller.js";
import { stashNotice } from "./creator-notice.js";
import { renderExportToolbar } from "./views/creator-export.js";
import { renderOverlays, renderPlanStack, renderToastRail } from "./views/creator-plan-stack.js";
import { keyIntent } from "./creator-plan-keys.js";
import { planPhase } from "./views/creator-plan-model.js";
import { presetById, defaultPreset } from "./creator-presets.js";

const TOAST_MS = 8000;
const FOCUSABLE = 'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), hutch-button:not([disabled]), [tabindex]:not([tabindex="-1"])';

function at(path, selector) {
  return path.find((node) => node?.matches?.(selector));
}

/**
 * Wires the edit plan, delivery check, export and start flows into the Video
 * studio. Loaded only when the Video studio opens, and torn down with it.
 */
export function bindCreatorPlan(root, ctx, controller) {
  const ui = (ctx.state.creatorUi ||= {});
  const timers = new Set();
  const creator = () => ctx.data?.creator || {};

  function setNotice(text, tone = "") {
    const el = root.querySelector("[data-creator-notice]");
    if (!el) return;
    el.textContent = text;
    el.dataset.tone = tone;
  }

  async function refresh(text, tone = "") {
    stashNotice(ui, text, tone);
    setNotice(text, tone);
    await ctx.refreshRoute();
  }

  function swap(selector, html) {
    const node = root.querySelector(selector);
    if (node) node.outerHTML = html;
  }

  // Redrawing replaces the nodes, so keep focus where it was: inside a dialog stays inside it,
  // and a dialog that has just opened takes focus.
  function repaintOverlays() {
    const before = openOverlay();
    const hadFocus = Boolean(before && before.node.contains(document.activeElement));
    swap("[data-creator-overlays]", renderOverlays(creator(), ui));
    const after = openOverlay();
    if (after && (hadFocus || !before)) after.node.focus();
  }

  function repaintCards() {
    swap("[data-plan-stack]", renderPlanStack(creator(), ui));
    repaintOverlays();
  }

  function repaintToolbar() {
    const project = controller.state.project;
    const label = presetById(ui.exportPreset || defaultPreset(project))?.label;
    swap(".creator-export-bar", renderExportToolbar({ project, presetLabel: label }, ui));
    swap("[data-result-toasts]", renderToastRail(ui));
  }

  function toast(entry) {
    const id = `t${Date.now()}${Math.floor(Math.random() * 1000)}`;
    ui.toasts = [...(ui.toasts || []), { id, ...entry }].slice(-4);
    repaintToolbar();
    if (entry.tone === "error") return;
    const timer = window.setTimeout(() => dismissToast(id), TOAST_MS);
    timers.add(timer);
  }

  function dismissToast(id) {
    ui.toasts = (ui.toasts || []).filter((item) => item.id !== id);
    swap("[data-result-toasts]", renderToastRail(ui));
  }

  const hooks = {
    getPlan: () => creator().plan || null,
    getQc: () => creator().qc || null,
    getProject: () => controller.state.project,
    getJobs: () => controller.state.jobs,
    setNotice,
    refresh,
    toast,
    repaintOverlays,
    repaintCards,
    repaintToolbar,
    trackJob(job) {
      controller.handleMediaEvent({ event: "media.job", data: job });
      controller.startSseIfNeeded();
    },
  };

  const plan = createPlanController(root, ctx, hooks);
  const qc = createQcController(root, ctx, hooks);
  const exporter = createExportController(root, ctx, hooks);
  const start = createStartController(root, ctx, hooks);

  async function guarded(task) {
    try {
      await task();
    } catch (error) {
      setNotice(error?.message || String(error), "error");
    }
  }

  async function onClick(event) {
    const path = event.composedPath();
    const hit = (attr) => path.find((node) => node?.dataset?.[attr] !== undefined);
    const planBtn = hit("planAction");
    if (planBtn?.dataset.planAction === "queue-drafts") return guarded(() => exporter.openQueue());
    if (planBtn) return guarded(() => plan.handle(planBtn.dataset.planAction));
    const qcBtn = hit("qcAction");
    if (qcBtn) return guarded(() => qc.handle(qcBtn.dataset.qcAction));
    const finding = hit("qcFinding");
    if (finding) return guarded(() => qc.openInspector(finding.dataset.qcFinding));
    return onClickMore(path, hit);
  }

  async function onClickMore(path, hit) {
    const creatorBtn = hit("creatorAction");
    const action = creatorBtn?.dataset.creatorAction;
    const map = {
      "start-video": () => start.open(),
      "ask-plan": () => start.askPlan(),
      "cancel-plan": () => start.cancelPlan(),
      "recheck-tools": () => start.recheckTools(),
      "normalize-vfr": () => start.normalizeVfr(),
      "open-nle-menu": () => exporter.toggleMenu(),
      "export-bundle": () => exporter.exportBundle(),
    };
    if (action && map[action]) return guarded(map[action]);
    const nle = hit("nleFormat");
    if (nle) return guarded(() => exporter.exportNle(nle.dataset.nleFormat));
    const queue = hit("queueAction");
    if (queue) return guarded(() => (queue.dataset.queueAction === "confirm" ? exporter.confirmQueue() : exporter.cancelQueue()));
    return onClickRevise(hit) || onClickMisc(hit, path);
  }

  function onClickRevise(hit) {
    const revise = hit("reviseAction");
    if (revise) {
      const kind = revise.dataset.reviseAction;
      const run = { close: () => exporter.closeRevise(), "add-chapter": () => exporter.addChapter(), send: () => plan.sendRevision(false), "send-approve": () => plan.sendRevision(true) };
      return guarded(run[kind]);
    }
    const shift = hit("reviseShift");
    if (shift) return guarded(() => exporter.reviseShift(shift));
    return null;
  }

  function onClickMisc(hit, path) {
    const toastAct = hit("toastAction");
    if (toastAct) return guarded(() => toastAction(toastAct.dataset.toastAction, toastAct.dataset.toastArg));
    const dismiss = hit("toastDismiss");
    if (dismiss) return dismissToast(dismiss.dataset.toastDismiss);
    if (ui.nleMenuOpen && !at(path, ".nle-anchor")) exporter.toggleMenu(false);
    return null;
  }

  async function toastAction(id, arg) {
    if (id === "open-calendar") return ctx.navigate?.("#/studio");
    if (id === "show-nle") return ctx.api.mediaExportFolderOpen(arg);
    if (id === "view-jobs") {
      const queue = root.querySelector("[data-creator-job-list]");
      queue?.scrollIntoView({ block: "center" });
      return queue?.closest("section, aside, div")?.focus?.();
    }
    if (id === "retry-render") {
      const kind = ui.planJobs?.[arg]?.kind === "final" ? "render-final" : "render-draft";
      return plan.handle(kind);
    }
    return undefined;
  }

  function onChange(event) {
    const t = event.target;
    if (t.dataset?.startClip) return guarded(() => start.toggleClip(t.dataset.startClip, t.checked));
    if (t.dataset?.startStyle !== undefined) { (ui.start ||= {}).styleId = t.value; return null; }
    if (t.dataset?.qcChoice !== undefined) return guarded(() => qc.resolve(t.value));
    if (t.dataset?.reviseCut || t.dataset?.reviseShort || t.dataset?.reviseBroll || t.dataset?.reviseEmphasis !== undefined) return exporter.reviseField(t);
    return null;
  }

  function onInput(event) {
    const t = event.target;
    if (t.dataset?.startScript !== undefined) start.setScript(t.value);
    if (t.dataset?.reviseEmphasis !== undefined) exporter.reviseField(t);
  }

  const OVERLAYS = { "[data-qc-inspector]": "qc", "[data-revise-drawer]": "revise", "[data-queue-dialog]": "queue" };

  function openOverlay() {
    for (const selector of Object.keys(OVERLAYS)) {
      const node = root.querySelector(selector);
      if (node) return { node, kind: OVERLAYS[selector] };
    }
    return null;
  }

  function trap(back, overlay) {
    const nodes = [...overlay.querySelectorAll(FOCUSABLE)];
    if (!nodes.length) return false;
    const active = overlay.getRootNode().activeElement;
    const inside = overlay.contains(active);
    const edge = back ? nodes[0] : nodes[nodes.length - 1];
    if (inside && active !== edge) return false;
    (back ? nodes[nodes.length - 1] : nodes[0]).focus();
    return true;
  }

  function runIntent(intent, overlay) {
    if (intent.type === "trap") return trap(intent.back, overlay.node);
    if (intent.type === "close-overlay") {
      if (intent.overlay === "qc") { ui.qcOpen = false; repaintOverlays(); }
      else if (intent.overlay === "revise") exporter.closeRevise();
      else exporter.cancelQueue();
    } else if (intent.type === "menu-close") {
      exporter.toggleMenu(false);
      root.querySelector('[data-creator-action="open-nle-menu"]')?.focus();
    } else if (intent.type === "export") guarded(() => exporter.exportNle(intent.format));
    else if (intent.type === "inspector") guarded(() => qc.handle(intent.action));
    else if (intent.type === "plan") guarded(() => plan.handle(intent.action));
    return true;
  }

  // Listens on the document: after a refresh the focused element is gone and keys land on the page body.
  function onKeydown(event) {
    const overlay = openOverlay();
    const target = event.target;
    const card = target?.closest?.("[data-plan-card]");
    const intent = keyIntent({
      key: event.key,
      shift: event.shiftKey,
      meta: event.metaKey,
      ctrl: event.ctrlKey,
      tag: target?.tagName,
      overlay: overlay?.kind || null,
      menuOpen: Boolean(ui.nleMenuOpen),
      onPlanCard: Boolean(card && root.contains(card)),
      planPhase: card?.dataset.planPhase,
      draftFirst: creator().prefs?.draft_first,
    });
    if (!intent) return;
    if (runIntent(intent, overlay)) event.preventDefault();
  }

  function onPlatformOrStart(event) {
    const btn = event.target.closest?.("[data-start-platform]");
    if (btn) start.setPlatform(btn.dataset.startPlatform);
  }

  root.addEventListener("click", onClick);
  root.addEventListener("click", onPlatformOrStart);
  root.addEventListener("change", onChange);
  root.addEventListener("input", onInput);
  document.addEventListener("keydown", onKeydown);
  const unlisten = ctx.api.onMediaEvent?.((payload) => {
    if (payload?.event === "media.job" && payload.data) guarded(() => qc.onJob(payload.data));
  });
  if (creator().qc) guarded(() => qc.loadFrames());
  openOverlay()?.node.focus();
  const focusTarget = root.querySelector("[data-plan-card]");
  if (focusTarget && planPhase(creator().plan) === "needs_you" && ui.focusPlan) { focusTarget.focus(); ui.focusPlan = false; }

  return function dispose() {
    root.removeEventListener("click", onClick);
    root.removeEventListener("click", onPlatformOrStart);
    root.removeEventListener("change", onChange);
    root.removeEventListener("input", onInput);
    document.removeEventListener("keydown", onKeydown);
    timers.forEach((timer) => window.clearTimeout(timer));
    timers.clear();
    qc.dispose();
    ui.frameUrls = {};
    Promise.resolve(unlisten).then((fn) => typeof fn === "function" && fn()).catch(() => {});
  };
}
