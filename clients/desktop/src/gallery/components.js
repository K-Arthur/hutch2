import { renderCards } from "./components-cards.js";
import { renderChat } from "./components-chat.js";
import { renderControls } from "./components-controls.js";

export function renderComponents(tokens, mode) {
  return [
    renderControls(tokens, mode),
    renderChat(tokens, mode),
    renderCards(tokens, mode),
  ].join("");
}
