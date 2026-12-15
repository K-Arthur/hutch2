import { setTheme } from "./theme.js";
import { renderFileResults } from "./views/files.js";
import { searchBody } from "./views/search.js";
import { runView } from "./run-view.js";
import { bindSpend } from "./spend-bindings.js";
import { bindOnboarding } from "./onboarding-bindings.js";

const ENGINE_DOWN = new Set(["stopped", "crashed", "unreachable"]);

function debounce(callback, wait) {
  let timer = 0;
  return (...args) => {
    window.clearTimeout(timer);
    timer = window.setTimeout(() => callback(...args), wait);
  };
}

function bindChat(main, ctx) {
  const composer = main.querySelector("hutch-composer");
  const chat = ctx.data.chat;
  const needsSetup =
    !ctx.state.info?.selftest_active && ctx.state.info?.onboarding?.connected !== true;
  runView.bind({
    api: ctx.api,
    chat,
    assistant: chat.assistant,
    onUpdate: (html, active) => {
      const slot = main.querySelector("[data-run-slot]");
      if (slot) slot.innerHTML = html;
      if (!composer) return;
      const down = ENGINE_DOWN.has(ctx.data.daemon.state);
      if (active || down || needsSetup) composer.setAttribute("disabled", "");
      else composer.removeAttribute("disabled");
    },
  });
  if (needsSetup && composer) {
    composer.setAttribute("disabled", "");
    composer.setAttribute("placeholder", "Finish setup to connect a provider");
  }
  composer?.addEventListener("hutch-composer-send", async (event) => {
    if (needsSetup) {
      ctx.showError(new Error("Setup is not finished. Connect a provider or choose a local model first."));
      return;
    }
    try {
      const run = await ctx.api.createRun(chat.assistant.id, event.detail.text);
      await runView.begin(run, event.detail.text);
    } catch (error) {
      ctx.showError(error);
    }
  });
  main.addEventListener("click", (event) => {
    const node = event.composedPath().find((item) => item?.dataset?.action === "stop-run");
    if (node) runView.cancel();
  });
}

function bindFiles(main, ctx) {
  const results = main.querySelector("[data-file-results]");
  if (!results) return;
  const search = main.querySelector("[data-file-search]");
  let filter = "all";
  let query = "";
  const refresh = async () => {
    try {
      const files = await ctx.api.files(filter, query);
      results.innerHTML = renderFileResults(files, ctx.state.assistants);
    } catch (error) {
      ctx.showError(error);
    }
  };
  const debounced = debounce(refresh, 150);
  main.querySelectorAll("[data-file-filter]").forEach((button) => {
    button.addEventListener("click", () => {
      filter = button.dataset.fileFilter;
      main.querySelectorAll("[data-file-filter]").forEach((item) => {
        item.setAttribute("aria-pressed", String(item === button));
      });
      refresh();
    });
  });
  search?.addEventListener("input", () => {
    query = search.value.trim();
    debounced();
  });
}

function bindSearch(main, ctx) {
  const input = main.querySelector("[data-search-input]");
  if (!input) return;
  const refresh = debounce(async () => {
    const query = input.value.trim();
    try {
      const response = await ctx.api.search(query);
      const heading = main.querySelector("[data-search-heading]");
      const emptyNote = main.querySelector("[data-search-empty-note]");
      const label = main.querySelector("[data-search-query]");
      const count = main.querySelector("[data-search-count]");
      if (heading) heading.hidden = !query;
      if (emptyNote) emptyNote.hidden = Boolean(query);
      if (label) label.textContent = query;
      if (count) count.textContent = `${response.total || 0} ${response.total === 1 ? "result" : "results"}`;
      const results = main.querySelector("[data-search-results]");
      if (results) results.innerHTML = searchBody(response, query);
      const target = query ? `#/search?q=${encodeURIComponent(query)}` : "#/search";
      window.history.replaceState(null, "", target);
    } catch (error) {
      ctx.showError(error);
    }
  }, 120);
  input.addEventListener("input", refresh);
  input.focus();
  const end = input.value.length;
  input.setSelectionRange(end, end);
}

function bindReceipts(main) {
  const view = main.querySelector("[data-receipts-view]");
  if (!view) return;
  const items = [...view.querySelectorAll("[data-receipt-item]")];
  const status = view.querySelector("[data-replay-status]");
  const back = view.querySelector('[data-action="replay-back"]');
  const step = view.querySelector('[data-action="replay-step"]');
  const all = view.querySelector('[data-action="replay-all"]');
  let active = false;
  let cursor = items.length;
  const apply = () => {
    items.forEach((item, index) => {
      item.hidden = active && index >= cursor;
    });
    if (status) {
      status.textContent = active
        ? cursor === items.length
          ? `Replay: all ${items.length} steps shown.`
          : `Replay: step ${cursor} of ${items.length}. Nothing has been re-executed.`
        : "Showing the whole record.";
    }
    if (back) back.disabled = !active || cursor === 0;
    if (step) step.disabled = !active || cursor >= items.length;
    if (all) all.disabled = !active || cursor >= items.length;
  };
  const start = (value) => {
    active = true;
    cursor = value;
    apply();
    step?.focus();
  };
  view.addEventListener("click", (event) => {
    const button = event.composedPath().find((node) => node?.dataset?.action);
    if (!button) return;
    if (button.dataset.action === "replay-start") start(0);
    else if (button.dataset.action === "replay-back") {
      cursor = Math.max(0, cursor - 1);
      apply();
    } else if (button.dataset.action === "replay-step") {
      cursor = Math.min(items.length, cursor + 1);
      apply();
    } else if (button.dataset.action === "replay-all") {
      cursor = items.length;
      apply();
    }
  });
  view.addEventListener("keydown", (event) => {
    if (!active || (event.key !== "ArrowRight" && event.key !== "ArrowLeft")) return;
    event.preventDefault();
    if (event.key === "ArrowRight") cursor = Math.min(items.length, cursor + 1);
    else cursor = Math.max(0, cursor - 1);
    apply();
  });
  apply();
}

function bindSettings(main, ctx) {
  main.querySelectorAll("[data-theme-choice]").forEach((button) => {
    button.addEventListener("click", () => {
      const choice = button.dataset.themeChoice;
      setTheme(choice);
      ctx.state.theme = choice;
      main.querySelectorAll("[data-theme-choice]").forEach((item) => {
        item.setAttribute("aria-pressed", String(item === button));
      });
    });
  });
}

function bindApprovals(main, ctx) {
  const view = main.querySelector("[data-approvals-view]");
  if (!view) return;
  const practice = ctx.route.query.get("practice") === "1";
  let busy = false;
  view.addEventListener("click", async (event) => {
    const choice = event.composedPath().find((node) => node?.dataset?.batchSetting);
    if (!choice || busy) return;
    busy = true;
    try {
      await ctx.api.setApprovalSettings(choice.dataset.batchSetting === "on");
      ctx.state.approvalNotices = {};
      await ctx.refreshRoute();
    } catch (error) {
      ctx.showError(error);
    } finally {
      busy = false;
    }
  });
  view.addEventListener("hutch-approval", async (event) => {
    const { approvalId, decision } = event.detail || {};
    if (!approvalId || !decision || busy) return;
    busy = true;
    try {
      const result = await ctx.api.decideApprovalResult(approvalId, decision, practice);
      const notices = (ctx.state.approvalNotices ||= {});
      if (result?.ok) {
        delete notices[approvalId];
      } else {
        const error = result?.error || {};
        notices[approvalId] = {
          code: error.code || "refused",
          message: error.message || "The decision was refused.",
        };
      }
      await ctx.refreshRoute();
    } catch (error) {
      ctx.showError(error);
    } finally {
      busy = false;
    }
  });
  const focused = view.querySelector('[data-focused="true"]');
  if (focused) focused.scrollIntoView({ block: "center" });
}

export function bindScreen(ctx) {
  const main = document.getElementById("shell-main");
  if (!main) return;
  switch (ctx.route.name) {
    case "chat":
      bindChat(main, ctx);
      break;
    case "approvals":
      bindApprovals(main, ctx);
      break;
    case "run":
      bindReceipts(main);
      break;
    case "files":
      bindFiles(main, ctx);
      break;
    case "search":
      bindSearch(main, ctx);
      break;
    case "spend":
      bindSpend(main, ctx);
      break;
    case "settings":
      bindSettings(main, ctx);
      break;
    case "onboarding":
      bindOnboarding(main, ctx);
      break;
    default:
      break;
  }
}
