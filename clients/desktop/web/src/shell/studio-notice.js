// The router replaces <main> with a fresh clone on every refresh, so the `main`
// a binding captured is detached by the time an action finishes. Write the
// confirmation into whichever view is live.
export function setStudioNotice(main, text, tone = "", doc = globalThis.document) {
  const scope = main?.isConnected ? main : doc;
  const notice = scope?.querySelector?.("[data-studio-notice]");
  if (!notice) return;
  notice.textContent = text;
  notice.dataset.tone = tone;
}

// Notices name a post the way the queue does, not by its internal id.
export function itemLabel(item) {
  const copy = item?.copy || {};
  return String(copy.title || copy.text || "").trim() || "this post";
}
