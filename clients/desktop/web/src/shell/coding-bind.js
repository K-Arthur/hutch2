// Event wiring for coding routes. Actions live in coding-actions.js; every
// listener is removed when the route changes.

import { codingClient, codingProblemText } from "./coding-api.js";
import { codingStream } from "./coding-stream.js";
import { handleAction, routeHash, sendPrompt, trackCommit, uiState } from "./coding-actions.js";

export function bindCoding(main, ctx) {
  const client = codingClient(ctx.api);
  const data = ctx.data || {};
  const timers = [];
  const cleanups = [];
  const route = ctx.route;
  let busy = false;
  const actions = async (event) => {
    const node = event.composedPath().find((item) => item?.dataset?.action?.startsWith("coding-"));
    if (!node || busy) return;
    event.preventDefault();
    busy = true;
    try {
      await handleAction(ctx, client, node.dataset.action, node, data, main);
    } catch (error) {
      ctx.showError(new Error(codingProblemText(error)));
    } finally {
      busy = false;
    }
  };
  const topbar = document.getElementById("topbar-slot");
  main.addEventListener("click", actions);
  topbar?.addEventListener("click", actions);
  cleanups.push(() => main.removeEventListener("click", actions));
  cleanups.push(() => topbar?.removeEventListener("click", actions));

  const onChange = async (event) => {
    const select = event.target.closest?.("[data-coding-select]");
    if (select) {
      const key = select.dataset.codingSelect;
      const overrides = { [key]: select.value };
      if (key === "engine") Object.assign(overrides, { auth: "", source: "", model: "", effort: "" });
      ctx.navigate(routeHash(route, overrides));
      await ctx.refreshRoute();
      return;
    }
    const field = event.target.closest?.('[data-coding-field="commit-message"]');
    if (field && data.session) uiState(ctx.state).commitDrafts[data.session.session_id] = field.value;
  };
  const onInput = (event) => {
    if (event.target.matches?.("[data-coding-prompt]") && data.session) {
      uiState(ctx.state).drafts[data.session.session_id] = event.target.value;
      ctx.state.codingUi.promptFocused = true;
    }
    if (event.target.matches?.('[data-coding-field="commit-message"]') && data.session) {
      uiState(ctx.state).commitDrafts[data.session.session_id] = event.target.value;
    }
  };
  const onFocusIn = (event) => {
    if (event.target.matches?.("[data-coding-prompt]")) ctx.state.codingUi.promptFocused = true;
  };
  const onFocusOut = (event) => {
    if (event.target.matches?.("[data-coding-prompt]")) ctx.state.codingUi.promptFocused = false;
  };
  main.addEventListener("change", onChange);
  main.addEventListener("input", onInput);
  main.addEventListener("focusin", onFocusIn);
  main.addEventListener("focusout", onFocusOut);
  cleanups.push(() => main.removeEventListener("change", onChange));
  cleanups.push(() => main.removeEventListener("input", onInput));
  cleanups.push(() => main.removeEventListener("focusin", onFocusIn));
  cleanups.push(() => main.removeEventListener("focusout", onFocusOut));

  for (const button of main.querySelectorAll("[data-coding-engine]")) {
    button.addEventListener("click", async () => {
      ctx.navigate(routeHash(route, { engine: button.dataset.codingEngine, auth: "", source: "", model: "", effort: "" }));
      await ctx.refreshRoute();
    });
  }
  const composer = main.querySelector("[data-coding-composer]");
  const onSubmit = async (event) => {
    event.preventDefault();
    const prompt = composer.querySelector("[data-coding-prompt]")?.value || "";
    try {
      await sendPrompt(ctx, client, data, prompt);
    } catch (error) {
      ctx.showError(new Error(codingProblemText(error)));
    }
  };
  composer?.addEventListener("submit", onSubmit);
  cleanups.push(() => composer?.removeEventListener("submit", onSubmit));

  if (ctx.state.codingUi?.promptFocused) {
    const prompt = main.querySelector("[data-coding-prompt]");
    if (prompt) {
      prompt.focus();
      prompt.setSelectionRange(prompt.value.length, prompt.value.length);
    }
  }
  if (route.name === "code-session" && data.session) {
    const sessionId = data.session.session_id;
    const queued = uiState(ctx.state).queue[sessionId];
    if (queued && !data.active && !data.checksRunActive) {
      delete uiState(ctx.state).queue[sessionId];
      const timer = window.setTimeout(async () => {
        try {
          await sendPrompt(ctx, client, data, queued);
        } catch (error) {
          ctx.showError(new Error(codingProblemText(error)));
        }
      }, 0);
      timers.push(timer);
    }
    const pending = ctx.state.codingUi.pendingCommit;
    if (pending?.sessionId === sessionId) trackCommit(ctx, ctx.api, sessionId, pending.runId, timers);
    if (data.runDetail?.run?.id && (data.active || data.checksRunActive)) {
      cleanups.push(codingStream(ctx, data.runDetail.run.id, data.runDetail.run.event_cursor || 0));
    }
  }
  return () => {
    for (const timer of timers) window.clearTimeout(timer);
    for (const cleanup of cleanups) cleanup();
  };
}
