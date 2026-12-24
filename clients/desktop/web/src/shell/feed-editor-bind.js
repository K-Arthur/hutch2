import { navigate } from "./router.js";
import { gutterText, lineDiffSummary } from "./feed-editor-model.js";

// Keeps the line-number gutter, its scroll position and the diff footer in step
// with what is typed. `savedContent` is the stored document the diff is against.
export function bindFeedEditorText(editor, savedContent) {
  const area = editor.querySelector("[data-feed-editor-text]");
  const gutter = editor.querySelector("[data-feed-gutter]");
  const diff = editor.querySelector("[data-feed-diff]");
  if (!area) return;
  const sync = () => {
    if (gutter) gutter.textContent = gutterText(area.value);
    if (diff) diff.textContent = lineDiffSummary(savedContent, area.value).text;
  };
  area.addEventListener("input", sync);
  area.addEventListener("scroll", () => {
    if (gutter) gutter.scrollTop = area.scrollTop;
  });
}

// Used by the topbar Save (the button lives outside #shell-main).
export async function saveFeedInstructions({ api, main, showError }) {
  const area = main?.querySelector("[data-feed-editor-text]");
  if (!area) return;
  try {
    await api.feedInstructionsSave(area.value, "Updated in desktop editor");
    navigate("#/feed");
  } catch (error) {
    showError(error);
  }
}

async function saveFirstInstructions(root, ctx) {
  const text = root.querySelector("[data-feed-first-text]")?.value?.trim() || "";
  if (!text) return false;
  await ctx.api.feedInstructionsSave(text, "Initial feed setup");
  return true;
}

export function bindFeedFirstRun(root, ctx) {
  const input = root.querySelector("[data-feed-first-text]");
  input?.addEventListener("keydown", async (event) => {
    if (event.key !== "Enter" || event.shiftKey || event.isComposing) return;
    event.preventDefault();
    try {
      if (await saveFirstInstructions(root, ctx)) await ctx.refreshRoute();
    } catch (error) { ctx.showError(error); }
  });
  root.addEventListener("click", async (event) => {
    const path = event.composedPath();
    const starter = path.find((node) => node?.dataset?.feedStarter);
    if (starter && input) {
      input.value = starter.dataset.feedStarter;
      input.focus();
      return;
    }
    const action = path.find((node) => node?.dataset?.action)?.dataset.action;
    try {
      if (action === "feed-first-save") {
        if (await saveFirstInstructions(root, ctx)) await ctx.refreshRoute();
        else input?.focus();
      } else if (action === "feed-first-write") {
        await saveFirstInstructions(root, ctx);
        navigate("#/feed/instructions");
      }
    } catch (error) { ctx.showError(error); }
  });
}
