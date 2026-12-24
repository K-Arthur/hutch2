// Returns focus to the control that opened a custom `.modal-backdrop` when it
// closes. Native <dialog> elements usually restore focus themselves; this
// fallback keeps custom backdrops and native dialogs consistent and never
// moves focus while a modal is open.
export function bindModalFocus(doc = document) {
  if (!doc?.body) return () => {};
  let opener = null;
  let wasOpen = false;

  const focusableOpener = (event) => {
    const active = doc.activeElement;
    if (active && active !== doc.body && typeof active.focus === "function") return active;
    const path = typeof event.composedPath === "function" ? event.composedPath() : [event.target];
    return (
      path.find(
        (node) =>
          node?.focus &&
          ["BUTTON", "A", "INPUT", "SELECT", "TEXTAREA", "SUMMARY"].includes(node.tagName),
      ) || null
    );
  };

  const onClick = (event) => {
    if (doc.querySelector("dialog[open], .modal-backdrop")) return;
    opener = focusableOpener(event);
  };

  const sync = () => {
    const open = Boolean(doc.querySelector("dialog[open], .modal-backdrop"));
    if (open) {
      wasOpen = true;
      return;
    }
    if (!wasOpen) return;
    wasOpen = false;
    const target = opener;
    opener = null;
    if (!target?.isConnected || typeof target.focus !== "function") return;
    queueMicrotask(() => {
      if (doc.querySelector("dialog[open], .modal-backdrop")) return;
      if (doc.activeElement !== target) target.focus({ preventScroll: true });
    });
  };

  doc.addEventListener("click", onClick, true);
  doc.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && !doc.querySelector("dialog[open], .modal-backdrop")) {
      const active = doc.activeElement;
      if (active?.tagName === "BUTTON" || active?.tagName === "SUMMARY") opener = active;
    }
  }, true);
  const observer = new MutationObserver(sync);
  observer.observe(doc.body, {
    childList: true,
    subtree: true,
    attributes: true,
    attributeFilter: ["open"],
  });
  return () => {
    doc.removeEventListener("click", onClick, true);
    observer.disconnect();
  };
}
