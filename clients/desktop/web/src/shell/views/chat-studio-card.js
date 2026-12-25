import { renderApproved, renderFailed, renderNote, renderPlan, renderWorking } from "./chat-studio.js";
import { renderDelivery, renderDraft } from "./chat-studio-result.js";

const RENDERERS = {
  working: renderWorking,
  plan: renderPlan,
  approved: renderApproved,
  rejected: renderNote,
  stopped: renderNote,
  failed: renderFailed,
  draft: renderDraft,
  delivery: renderDelivery,
};

/**
 * The Studio card for a stage from chat-studio-model.js, as HTML. `ctx` carries
 * the assistant's name, the clip's file name and stem, which draft this is, the
 * person's preferences (`ui`) and any notice from the last thing they did.
 */
export function renderStudioCard(stage, ctx) {
  const render = stage ? RENDERERS[stage.kind] : null;
  return render ? render(stage, { assistant: "Studio", fileName: "your clip", stem: "Draft", draftNumber: 1, notice: "", ui: {}, ...ctx }) : "";
}
