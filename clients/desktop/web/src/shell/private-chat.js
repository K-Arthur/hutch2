export function createPrivateSession(assistantId = "default") {
  return {
    id: "private",
    assistantId,
    messages: [],
    modelInfo: null,
    modelOverride: null,
    providerOverride: null,
    activeRunId: null,
    running: false,
    error: "",
  };
}

export function clearPrivateSession(state) {
  state.privateSession = null;
}

export function confirmEndPrivateDialog({ onConfirm }) {
  const existing = document.querySelector("[data-private-end-dialog]");
  if (existing) existing.remove();
  const dialog = document.createElement("dialog");
  dialog.className = "confirm-dialog";
  dialog.dataset.privateEndDialog = "true";
  dialog.innerHTML = `<div class="confirm-shell">
    <h2>End this private chat?</h2>
    <p>Everything in it is erased at once. Only its recorded cost stays for your spend caps.</p>
    <footer class="confirm-actions">
      <button class="row-action" type="button" data-private-cancel>Cancel</button>
      <button class="danger-action" type="button" data-private-confirm>End and erase</button>
    </footer>
  </div>`;
  dialog.addEventListener("click", (event) => {
    if (event.target?.closest?.("[data-private-cancel]") || event.target === dialog) {
      dialog.close();
      dialog.remove();
      return;
    }
    if (event.target?.closest?.("[data-private-confirm]")) {
      dialog.close();
      dialog.remove();
      onConfirm();
    }
  });
  document.body.appendChild(dialog);
  dialog.showModal();
}
