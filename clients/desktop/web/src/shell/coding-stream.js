// Subscribes the current coding run through the existing Tauri run stream and
// re-renders the session from real transcript records with a short throttle.

export function codingStream(ctx, runId, after = 0) {
  let disposed = false;
  let timer = 0;
  let lastRefresh = 0;
  let unlistenRecord = null;
  let unlistenState = null;
  const schedule = () => {
    if (disposed || timer) return;
    const wait = Math.max(0, 550 - (Date.now() - lastRefresh));
    timer = window.setTimeout(async () => {
      timer = 0;
      if (disposed) return;
      lastRefresh = Date.now();
      await ctx.refreshRoute();
    }, wait);
  };
  ctx.api.subscribeRun(runId, after).catch(() => {});
  ctx.api
    .onRunRecord((record) => {
      if (disposed || record?.run_id !== runId) return;
      schedule();
    })
    .then((fn) => {
      if (disposed) fn();
      else unlistenRecord = fn;
    })
    .catch(() => {});
  ctx.api
    .onRunState((state) => {
      if (disposed || state?.run_id !== runId) return;
      schedule();
    })
    .then((fn) => {
      if (disposed) fn();
      else unlistenState = fn;
    })
    .catch(() => {});
  return () => {
    disposed = true;
    if (timer) window.clearTimeout(timer);
    unlistenRecord?.();
    unlistenState?.();
    ctx.api.unsubscribeRun?.().catch(() => {});
  };
}
