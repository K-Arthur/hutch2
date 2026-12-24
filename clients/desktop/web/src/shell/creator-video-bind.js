import { parseHash } from "./router.js";
import { createCreatorVideoController } from "./creator-video-controller.js";

export function bindCreatorVideo(main, ctx) {
  const root = main.querySelector("[data-creator-view]");
  if (!root) return () => {};
  const controller = createCreatorVideoController(root, ctx);
  const video = root.querySelector("[data-creator-video]");
  const unlisteners = [];
  let disposed = false;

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
    const actionBtn = path.find((node) => node?.dataset?.creatorAction !== undefined);
    if (actionBtn) {
      await controller.runAction(actionBtn.dataset.creatorAction);
    }
  };

  const onChange = async (event) => {
    const projSel = event.target?.closest?.("[data-creator-project-select]");
    if (projSel) {
      ctx.state.creatorUi = { ...(ctx.state.creatorUi || {}), selectedProjectId: projSel.value };
      controller.releaseMedia();
      await ctx.refreshRoute();
      return;
    }
    const zoneSel = event.target?.closest?.("[data-creator-safezone]");
    if (zoneSel) {
      ctx.state.creatorUi = { ...(ctx.state.creatorUi || {}), safeZone: zoneSel.value };
      const overlay = root.querySelector("[data-creator-safe-overlay]");
      if (overlay) {
        overlay.hidden = zoneSel.value === "none";
        overlay.dataset.zone = zoneSel.value;
        const span = overlay.querySelector("span");
        if (span) span.textContent = zoneSel.value.replace(/_/g, " ");
      }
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
    controller.dispose();
  };

  root.addEventListener("click", onClick);
  root.addEventListener("change", onChange);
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
