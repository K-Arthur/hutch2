import { emptyState } from "../rows.js";

export function renderNotFound() {
  return `<div class="view-narrow">${emptyState(
    "That page is not here",
    "The route did not match a screen. Return to the main chat to keep going.",
  )}<p class="view-note centered"><a class="text-link" href="#/chat/main">Back to the main chat</a></p></div>`;
}
