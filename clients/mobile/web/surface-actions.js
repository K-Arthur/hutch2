/* Resolve opaque widget and promoted-notification taps to shipped surfaces. */
(function (root) {
  "use strict";

  const A = root.HutchApi;
  const runtime = root.HutchRuntime;
  const state = runtime.state;
  let busy = false;

  async function takePendingSurface() {
    if (busy || !state.session || state.session.paired === false) return;
    if (state.screen !== "shell" || state.approval) return;
    busy = true;
    try {
      const route = await A.invoke("take_surface_route", {});
      if (!route || !route.kind) return;
      if (route.kind === "approval" && route.approvalId) {
        await root.HutchApprovalActions.openApproval(route.approvalId);
      } else if (route.kind === "run" && route.runId) {
        await root.HutchActions.openJob(route.runId);
      }
    } catch (_) {
      /* Offline or absent bridge: the cached shell view stays with its banner. */
    } finally {
      busy = false;
    }
  }

  root.HutchSurfaceActions = { takePendingSurface };
})(typeof window !== "undefined" ? window : globalThis);
