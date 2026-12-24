import { escapeHtml } from "./util.js";

// The box is markup with no user text in it except the escaped assistant name.
// The message being edited is assigned through `textarea.value`, which never
// parses HTML, so a message containing `</textarea><img onerror=...>` stays text.
export function renderEditBox(assistantName) {
  return `<textarea rows="3" aria-label="Edit your last message"></textarea>
      <div class="edit-bubble-foot">
        <span>${escapeHtml(assistantName)} starts again from here · Esc cancels</span>
        <span class="spacer"></span>
        <button class="row-action" type="button" data-edit-cancel>Cancel</button>
        <hutch-button kind="primary" size="sm" data-edit-save>Save and run again</hutch-button>
      </div>`;
}

export function startEditLastMessage({ main, assistantName, onSend }) {
  const bubbles = [...main.querySelectorAll("[data-user-message]")];
  const last = bubbles[bubbles.length - 1];
  if (!last) return;
  const box = document.createElement("div");
  box.className = "edit-bubble-box";
  box.innerHTML = renderEditBox(assistantName);
  const area = box.querySelector("textarea");
  area.value = last.textContent.trim();
  last.replaceWith(box);
  area.focus();
  const restore = () => box.replaceWith(last);
  box.querySelector("[data-edit-cancel]")?.addEventListener("click", restore);
  area.addEventListener("keydown", (event) => {
    if (event.key === "Escape") restore();
  });
  box.querySelector("[data-edit-save]")?.addEventListener("click", async () => {
    const nextText = area.value.trim();
    restore();
    if (nextText) await onSend(nextText);
  });
}
