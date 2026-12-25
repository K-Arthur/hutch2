import { parseHash } from "./router.js";
import { createCreatorVideoController } from "./creator-video-controller.js";

export function bindCreatorVideo(main, ctx) {
  const root = main.querySelector("[data-creator-view]");
  if (!root) return () => {};
  const controller = createCreatorVideoController(root, ctx);
  const video = root.querySelector("[data-creator-video]");
  const unlisteners = [];
  let disposed = false;
  let disposePlan = null;

  const onClick = async (event) => {
    const path = event.composedPath();
    const openBtn = path.find((node) => node?.dataset?.creatorOpenVideo !== undefined);
    if (openBtn) {
      await controller.openPreview(openBtn.dataset.creatorOpenVideo);
      return;
    }
    const previewBtn = path.find((node) => node?.dataset?.creatorPreviewPath !== undefined);
    if (previewBtn) {
      await controller.openPreview(previewBtn.dataset.creatorPreviewPath);
      return;
    }
    const cancelBtn = path.find((node) => node?.dataset?.creatorCancelJob !== undefined);
    if (cancelBtn) {
      await controller.cancelJob(cancelBtn.dataset.creatorCancelJob);
      return;
    }
    const zoneBtn = path.find((node) => node?.dataset?.creatorSafezone !== undefined);
    if (zoneBtn) {
      controller.stage.setZone(zoneBtn.dataset.creatorSafezone);
      return;
    }
    const presetBtn = path.find((node) => node?.dataset?.creatorPreset !== undefined);
    if (presetBtn) {
      controller.stage.setPreset(presetBtn.dataset.creatorPreset);
      return;
    }
    const actionBtn = path.find((node) => node?.dataset?.creatorAction !== undefined);
    if (actionBtn) {
      await controller.runAction(actionBtn.dataset.creatorAction, actionBtn);
      return;
    }
    const vgenAction = path.find((node) => node?.dataset?.vgenAction !== undefined);
    if (vgenAction) {
      await controller.videogen.handleAction(vgenAction.dataset.vgenAction);
      return;
    }
    const vgenMode = path.find((node) => node?.dataset?.vgenMode !== undefined);
    if (vgenMode) {
      await controller.videogen.handleMode(vgenMode.dataset.vgenMode);
      return;
    }
    const vgenPromote = path.find((node) => node?.dataset?.vgenPromoteOpen !== undefined);
    if (vgenPromote) {
      controller.videogen.openPromote(vgenPromote.dataset.vgenPromoteOpen);
      return;
    }
    const vgenCancel = path.find((node) => node?.dataset?.vgenCancel !== undefined);
    if (vgenCancel) {
      await controller.videogen.cancelJob(vgenCancel.dataset.vgenCancel);
      return;
    }
    const vgenInsert = path.find((node) => node?.dataset?.vgenInsert !== undefined);
    if (vgenInsert) {
      await controller.videogen.insertJob(vgenInsert.dataset.vgenInsert);
    }
  };

  const onChange = async (event) => {
    const vgenField = event.target?.closest?.("[data-vgen-field]");
    if (vgenField) {
      controller.videogen.handleField(vgenField.dataset.vgenField, vgenField.value, true);
      return;
    }
    const projSel = event.target?.closest?.("[data-creator-project-select]");
    if (projSel) {
      ctx.state.creatorUi = { ...(ctx.state.creatorUi || {}), selectedProjectId: projSel.value, selectedFile: "" };
      controller.releaseMedia();
      await ctx.refreshRoute();
    }
  };

  const onInput = (event) => {
    const seekBar = event.target?.closest?.("[data-creator-seek]");
    if (seekBar) {
      controller.seekTo(seekBar.value);
      return;
    }
    const vgenField = event.target?.closest?.("[data-vgen-field]");
    if (vgenField) {
      controller.videogen.handleField(vgenField.dataset.vgenField, vgenField.value, false);
    }
  };

  const onTime = () => controller.updateTimecode();
  const onHashChange = () => {
    if (parseHash().name !== "creator") cleanup();
  };

  const cleanup = () => {
    if (disposed) return;
    disposed = true;
    root.removeEventListener("click", onClick);
    root.removeEventListener("change", onChange);
    root.removeEventListener("input", onInput);
    video?.removeEventListener("timeupdate", onTime);
    video?.removeEventListener("loadedmetadata", onTime);
    window.removeEventListener("hashchange", onHashChange);
    window.removeEventListener("pagehide", cleanup);
    window.removeEventListener("beforeunload", cleanup);
    unlisteners.splice(0).forEach((fn) => {
      try {
        fn();
      } catch {
        // Ignore listener teardown failures on closed windows.
      }
    });
    disposePlan?.();
    controller.dispose();
  };

  // The plan, delivery check and start flows load after first paint, only here.
  import("./creator-plan-bind.js")
    .then((module) => {
      if (disposed) return;
      disposePlan = module.bindCreatorPlan(root, ctx, controller);
    })
    .catch((error) => ctx.showError?.(error));

  root.addEventListener("click", onClick);
  root.addEventListener("change", onChange);
  root.addEventListener("input", onInput);
  video?.addEventListener("timeupdate", onTime);
  video?.addEventListener("loadedmetadata", onTime);
  window.addEventListener("hashchange", onHashChange);
  window.addEventListener("pagehide", cleanup);
  window.addEventListener("beforeunload", cleanup);

  if (ctx.api.onMediaEvent) {
    Promise.resolve(ctx.api.onMediaEvent((payload) => controller.handleMediaEvent(payload)))
      .then((unlisten) => {
        if (typeof unlisten !== "function") return;
        if (disposed) unlisten();
        else unlisteners.push(unlisten);
      })
      .catch(() => {});
  }

  controller.startSseIfNeeded();
  if (controller.state.selectedFile) {
    controller.openPreview(controller.state.selectedFile);
  }
  return cleanup;
}
