// Loads the Mail chat card only when a run actually used mail tools, so chats
// without email stay off the warm-start path.

const MAIL_TOOL = /^hutch\.mail_/;

function chatRecords(chat, runView) {
  const live = runView.run && runView.chatId === chat.summary.id ? runView : null;
  const stored = Array.isArray(chat.task?.runs) ? chat.task.runs : [];
  const records = [];
  for (const detail of stored) {
    const useLive = live && detail?.run?.id === live.run.id;
    records.push(...(useLive ? live.records : detail?.events || []));
  }
  if (live && !stored.some((detail) => detail?.run?.id === live.run.id)) records.push(...live.records);
  return records;
}

export function createMailCardHook(main, ctx, { chat, runView, load = () => import("./mail-card-bind.js") }) {
  ctx.state.mailCardDispose?.();
  const host = {
    getRecords: () => chatRecords(chat, runView),
    getRun: () => (runView.run && runView.chatId === chat.summary.id ? runView.run : null),
  };
  let controller = null;
  let loading = false;
  let disposed = false;
  const wants = () => host.getRecords().some((record) =>
    (record?.type === "tool.executed" || record?.type === "tool.proposed") && MAIL_TOOL.test(record.payload?.tool_name || ""));
  function notify() {
    if (disposed) return;
    if (controller) {
      controller.update().catch((error) => ctx.showError?.(error));
      return;
    }
    if (loading || !wants()) return;
    loading = true;
    load().then((module) => {
      if (!disposed) controller = module.bindMailCard(main, ctx, host);
    }).catch((error) => ctx.showError?.(error));
  }
  function dispose() {
    disposed = true;
    controller?.dispose?.();
    controller = null;
  }
  ctx.state.mailCardDispose = dispose;
  return { notify, dispose };
}
