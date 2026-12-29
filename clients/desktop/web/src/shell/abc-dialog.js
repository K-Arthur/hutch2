// A small modal for the agents, conversations and bots screens, built on the
// shell's .modal-backdrop styles. Escape and Cancel close it; the confirm
// button runs `onConfirm`, which returns false to keep the dialog open.
import { escapeHtml as esc } from "./util.js";

const HOST = "abc-modal-host";

export function closeDialog() {
  document.getElementById(HOST)?.remove();
}

export function openDialog({ title, body, confirm = null, danger = false, alert = false, onConfirm = null }) {
  closeDialog();
  const host = document.createElement("div");
  host.id = HOST;
  host.className = "modal-backdrop";
  const role = alert ? "alertdialog" : "dialog";
  const confirmButton = confirm
    ? `<hutch-button kind="${danger ? "danger" : "primary"}" data-dialog-confirm>${esc(confirm)}</hutch-button>`
    : "";
  host.innerHTML = `<div class="modal-card modal-card--wide" role="${role}" aria-modal="true" aria-labelledby="abc-dialog-title" aria-describedby="abc-dialog-body">
    <div class="modal-head"><h2 class="modal-title" id="abc-dialog-title">${esc(title)}</h2>
    <button type="button" class="modal-close" data-dialog-cancel aria-label="Close">×</button></div>
    <div class="modal-body" id="abc-dialog-body">${body}</div>
    <div class="modal-foot modal-foot--split"><p class="abc-note" data-dialog-status role="status"></p>
    <div class="modal-foot-actions"><hutch-button kind="secondary" data-dialog-cancel>${confirm ? "Cancel" : "Close"}</hutch-button>${confirmButton}</div></div>
  </div>`;
  document.body.appendChild(host);
  const card = host.querySelector(".modal-card");
  const status = host.querySelector("[data-dialog-status]");
  host.addEventListener("keydown", (event) => {
    if (event.key === "Escape") closeDialog();
  });
  host.querySelectorAll("[data-dialog-cancel]").forEach((button) => button.addEventListener("click", closeDialog));
  const confirmEl = host.querySelector("[data-dialog-confirm]");
  confirmEl?.addEventListener("click", async () => {
    if (confirmEl.hasAttribute("disabled")) return;
    confirmEl.setAttribute("disabled", "");
    status.textContent = "Working…";
    try {
      const keep = onConfirm ? await onConfirm(card) : true;
      if (keep === false) {
        confirmEl.removeAttribute("disabled");
        status.textContent = "";
        return;
      }
      closeDialog();
    } catch (error) {
      confirmEl.removeAttribute("disabled");
      status.textContent = error?.userText || error?.message || String(error);
    }
  });
  (host.querySelector("input, select, textarea, [data-dialog-confirm]") || card).focus?.();
  return card;
}
