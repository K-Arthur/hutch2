// Loads the Studio card for a chat only when its run used the video tools, so a
// chat that never touched them costs nothing and the warm start path never
// reaches Creator code. The card code is a lazy import.

const STUDIO_TOOL = /^hutch\.(media_|edit_plan_|cut_and_render|delivery_check|video_tool_|style_)/;

/** The records of every run in this chat, with the live run's records in place of its stored ones. */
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

function currentRun(chat, runView) {
  if (runView.run && runView.chatId === chat.summary.id) return runView.run;
  const stored = Array.isArray(chat.task?.runs) ? chat.task.runs : [];
  return stored.length ? stored[stored.length - 1]?.run || null : null;
}

export function createCardHook(main, ctx, { chat, runView }) {
  ctx.state.cardDispose?.();
  const host = {
    getRecords: () => chatRecords(chat, runView),
    getRun: () => currentRun(chat, runView),
    assistantName: () => chat.assistant?.name || "Studio",
    cancel: () => runView.cancel(),
  };
  let controller = null;
  let loading = false;
  let disposed = false;
  const wants = () =>
    host.getRecords().some(
      (record) => (record?.type === "tool.executed" || record?.type === "tool.proposed") && STUDIO_TOOL.test(record.payload?.tool_name || ""),
    );
  function notify() {
    if (disposed) return;
    if (controller) {
      controller.update().catch((error) => ctx.showError(error));
      return;
    }
    if (loading || !wants()) return;
    loading = true;
    import("./chat-studio-bind.js")
      .then((module) => {
        if (!disposed) controller = module.bindStudioCard(main, ctx, host);
      })
      .catch((error) => ctx.showError(error));
  }
  function dispose() {
    disposed = true;
    controller?.dispose();
    controller = null;
  }
  ctx.state.cardDispose = dispose;
  return { notify, dispose };
}
