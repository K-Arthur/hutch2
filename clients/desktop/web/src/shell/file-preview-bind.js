import { parseHash } from "./router.js";
import { createPreviewController } from "./file-preview-controller.js";

export function bindFilePreview(main, ctx) {
  const root = main.querySelector("[data-file-preview]");
  if (!root) return () => {};
  const fileId = root.dataset.previewFileId || ctx.data?.file?.file?.id || "";
  const controller = createPreviewController(root, fileId, ctx.api);
  let disposed = false;
  const unlisteners = [];

  const onClick = (event) => {
    const target = event.target.closest?.("[data-preview-action], [data-preview-mode]");
    if (!target || !root.contains(target)) return;
    if (target.dataset.previewMode) controller.mode(target.dataset.previewMode);
    else if (target.dataset.previewAction) controller.action(target.dataset.previewAction);
  };
  const onMessage = (event) => controller.handleMessage(event);
  const cleanup = () => {
    if (disposed) return;
    disposed = true;
    root.removeEventListener("click", onClick);
    window.removeEventListener("message", onMessage);
    window.removeEventListener("hashchange", onHashChange);
    window.removeEventListener("pagehide", cleanup);
    window.removeEventListener("beforeunload", cleanup);
    unlisteners.splice(0).forEach((unlisten) => {
      try {
        unlisten();
      } catch {
        // Listener teardown after a closed window is harmless.
      }
    });
    controller.dispose();
  };
  const onHashChange = () => {
    const route = parseHash();
    if (route.name !== "file" || route.id !== fileId) cleanup();
  };

  root.addEventListener("click", onClick);
  window.addEventListener("message", onMessage);
  window.addEventListener("hashchange", onHashChange);
  window.addEventListener("pagehide", cleanup);
  window.addEventListener("beforeunload", cleanup);
  if (ctx.api.onPreviewChanged) {
    Promise.resolve(ctx.api.onPreviewChanged((payload) => controller.handlePreviewChanged(payload)))
      .then((unlisten) => {
        if (typeof unlisten !== "function") return;
        if (disposed) unlisten();
        else unlisteners.push(unlisten);
      })
      .catch(() => {});
  }
  controller.start();
  return cleanup;
}
