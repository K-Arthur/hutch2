// Route refreshes re-render the whole Video Studio, so the controller that set a
// status line is thrown away with its DOM. Stash the line on the shared UI state
// before refreshing and let the next controller show it once.

export function stashNotice(ui, text, tone = "") {
  if (!text) return;
  ui.pendingNotice = { text, tone };
}

export function takeNotice(ui) {
  const notice = ui.pendingNotice || null;
  delete ui.pendingNotice;
  return notice;
}
