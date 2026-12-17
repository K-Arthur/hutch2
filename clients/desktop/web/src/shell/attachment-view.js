import { escapeHtml } from "./util.js";

export function renderAttachmentChips(attachments) {
  if (!attachments?.length) return "";
  const rows = attachments
    .map(
      (item, index) => `<span class="attachment-chip${item.allowed ? "" : " waiting"}" data-attachment-chip
        data-attachment-path="${escapeHtml(item.path)}" data-attachment-status="${
          item.allowed ? "allowed" : "waiting"
        }">
        <span class="attachment-chip-main">
          <span class="attachment-chip-name">${escapeHtml(item.name)}</span>
          <span class="attachment-chip-meta">${escapeHtml(item.kind)} · ${escapeHtml(item.size)}${
            item.allowed ? "" : " · waiting for you"
          }</span>
        </span>
        <button class="attachment-remove" type="button" data-action="remove-attachment"
          data-attachment-index="${index}" aria-label="Remove ${escapeHtml(item.name)}">×</button>
      </span>`,
    )
    .join("");
  return `<div class="composer-attachments" data-attachment-chips>${rows}</div>`;
}

export function renderAttachmentAsk(attachments, assistantName) {
  const pending = (attachments || [])
    .map((item, index) => ({ item, index }))
    .filter(({ item }) => !item.allowed && item.needs_confirmation);
  if (!pending.length) return "";
  return pending
    .map(
      ({ item, index }) => `<section class="attachment-ask" data-attachment-ask
        data-attachment-index="${index}" data-attachment-path="${escapeHtml(item.path)}">
        <div class="attachment-ask-main">
          <span class="attachment-ask-title">${escapeHtml(item.name)} is outside your Hutch folder</span>
          <p class="attachment-ask-body">Let ${escapeHtml(assistantName)} read this one file from ${escapeHtml(
            item.folder,
          )}? ${escapeHtml(assistantName)} can't open anything else in that folder.</p>
        </div>
        <div class="attachment-ask-actions">
          <button class="row-action attachment-allow" type="button" data-action="allow-attachment"
            data-attachment-index="${index}">Allow this file</button>
          <button class="row-action" type="button" data-action="deny-attachment"
            data-attachment-index="${index}">Not this one</button>
        </div>
      </section>`,
    )
    .join("");
}

export function setupAttachments({ main, composer, chat, api, showError }) {
  const askSlot = main.querySelector("[data-attachment-ask-slot]");
  let attachments = [];
  const render = () => {
    if (askSlot) askSlot.innerHTML = renderAttachmentAsk(attachments, chat.assistant.name);
    if (!composer) return;
    let slot = composer.querySelector("[data-attachment-slot]");
    if (!slot) {
      slot = document.createElement("div");
      slot.dataset.attachmentSlot = "";
      composer.appendChild(slot);
    }
    slot.innerHTML = renderAttachmentChips(attachments);
  };
  const persist = async (item) => {
    try {
      await api.allowAttachment(item.path, chat.summary.id, chat.summary.title);
      return true;
    } catch (error) {
      showError(error);
      return false;
    }
  };
  const addPath = async (path) => {
    try {
      const info = await api.checkAttachment(path);
      const item = {
        path: info.path || path,
        name: info.name || "file",
        kind: info.kind || "File",
        size: info.size || "",
        folder: info.folder || "its folder",
        needs_confirmation: Boolean(info.needs_confirmation),
        allowed: !info.needs_confirmation,
      };
      const existing = attachments.findIndex((entry) => entry.path === item.path);
      if (existing >= 0) attachments.splice(existing, 1);
      attachments.push(item);
      render();
      if (item.allowed) await persist(item);
    } catch (error) {
      showError(error);
    }
  };
  composer?.addEventListener("hutch-composer-attach", async () => {
    try {
      const chosen = await api.chooseAttachment();
      if (chosen?.path) await addPath(chosen.path);
    } catch (error) {
      showError(error);
    }
  });
  main.addEventListener("click", async (event) => {
    const node = event.composedPath().find((item) =>
      ["remove-attachment", "allow-attachment", "deny-attachment"].includes(item?.dataset?.action),
    );
    if (!node) return;
    const index = Number(node.dataset.attachmentIndex);
    if (Number.isNaN(index) || !attachments[index]) return;
    const action = node.dataset.action;
    if (action === "remove-attachment" || action === "deny-attachment") {
      attachments.splice(index, 1);
      render();
      return;
    }
    const item = attachments[index];
    const saved = await persist(item);
    if (saved) {
      item.allowed = true;
      item.needs_confirmation = false;
      render();
    }
  });
  return {
    promptWith(text) {
      const allowed = attachments.filter((item) => item.allowed);
      if (!allowed.length) return text;
      const lines = allowed.map((item) => `- ${item.name}: ${item.path}`).join("\n");
      return `${text}\n\nAttached files:\n${lines}`;
    },
    clear() {
      attachments = [];
      render();
    },
  };
}
