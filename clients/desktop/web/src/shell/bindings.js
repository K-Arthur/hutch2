import { bindChat } from "./chat-bindings.js";
import { bindFilePreview } from "./file-preview-bind.js";

let activeFilePreviewCleanup = null;
let activeCreatorCleanup = null;
let activeCodingCleanup = null;

function cleanupFilePreview() {
  const cleanup = activeFilePreviewCleanup;
  activeFilePreviewCleanup = null;
  if (cleanup) cleanup();
}

function cleanupCreator() {
  const cleanup = activeCreatorCleanup;
  activeCreatorCleanup = null;
  if (cleanup) cleanup();
}

function cleanupCoding() {
  const cleanup = activeCodingCleanup;
  activeCodingCleanup = null;
  if (cleanup) cleanup();
}

function debounce(callback, wait) {
  let timer = 0;
  return (...args) => {
    window.clearTimeout(timer);
    timer = window.setTimeout(() => callback(...args), wait);
  };
}

function bindFiles(main, ctx) {
  const results = main.querySelector("[data-file-results]");
  if (!results) return;
  const search = main.querySelector("[data-file-search]");
  let filter = "all";
  let query = "";
  const refresh = async () => {
    try {
      const [{ renderFileResults }, files] = await Promise.all([
        import("./views/files.js"),
        ctx.api.files(filter, query),
      ]);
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
  main.querySelector('[data-action="open-hutch-folder"]')?.addEventListener("click", async () => {
    try {
      const result = await ctx.api.openHutchFolder();
      const notice = main.querySelector("[data-files-notice]");
      if (notice) notice.textContent = `Opened the draft folder: ${result.path}`;
    } catch (error) {
      ctx.showError(error);
    }
  });
}

function bindFile(main, ctx) {
  cleanupFilePreview();
  const topbar = document.getElementById("topbar-slot");
  const notice = main.querySelector("[data-file-notice]");
  const show = (text, data = {}) => {
    if (!notice) return;
    notice.textContent = text;
    Object.entries(data).forEach(([key, value]) => {
      notice.dataset[key] = value;
    });
  };
  topbar?.addEventListener("click", async (event) => {
    const node = event.composedPath().find((item) => item?.dataset?.action);
    if (!node) return;
    const fileId = node.dataset.fileId || ctx.data?.file?.file?.id || "";
    try {
      if (node.dataset.action === "export-file") {
        const result = await ctx.api.exportFile(fileId);
        show(`Exported to ${result.path}`, { exportPath: result.path });
      } else if (node.dataset.action === "share-file") {
        show("Share links are not live yet: they need the encrypted relay, which is turned off on this computer.");
      } else if (node.dataset.action === "open-file-folder") {
        const result = await ctx.api.openHutchFolder(fileId);
        show(`Opened ${result.path}`, { folderPath: result.path });
      }
    } catch (error) {
      ctx.showError(error);
    }
  });
  activeFilePreviewCleanup = bindFilePreview(main, ctx);
}

function bindSearch(main, ctx) {
  const input = main.querySelector("[data-search-input]");
  if (!input) return;
  const refresh = debounce(async () => {
    const query = input.value.trim();
    try {
      const [{ searchBody }, response] = await Promise.all([
        import("./views/search.js"),
        ctx.api.search(query),
      ]);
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

function bindBriefSource(main, ctx) {
  const button = main.querySelector('[data-action="open-brief-source"]');
  if (!button) return;
  button.addEventListener("click", async () => {
    try {
      await ctx.api.openBriefSource(button.dataset.briefSourcePath);
    } catch (error) {
      ctx.showError(error);
    }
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

export async function bindScreen(ctx) {
  if (ctx.route.name !== "file") cleanupFilePreview();
  cleanupCreator();
  if (!String(ctx.route.name).startsWith("code")) cleanupCoding();
  const main = document.getElementById("shell-main");
  if (!main) return;
  if (ctx.route.name !== "conversation") {
    (await import("./abc-bind-conversation.js")).stopWatching(ctx.api);
  }
  switch (ctx.route.name) {
    case "code":
    case "code-new":
    case "code-engines":
    case "code-sessions":
    case "code-session":
      cleanupCoding();
      activeCodingCleanup = (await import("./coding-bind.js")).bindCoding(main, ctx) || null;
      break;
    case "agents":
      (await import("./abc-bind-agents.js")).bindAgents(main, ctx);
      break;
    case "agent":
      (await import("./abc-bind-agents.js")).bindAgent(main, ctx);
      break;
    case "conversations":
      (await import("./abc-bind-conversation.js")).bindConversations(main, ctx);
      break;
    case "conversation":
      (await import("./abc-bind-conversation.js")).bindConversation(main, ctx);
      break;
    case "bots":
      (await import("./abc-bind-bots.js")).bindBots(main, ctx);
      break;
    case "chat":
      bindChat(main, ctx);
      break;
    case "private":
      break;
    case "activity":
      (await import("./work-bindings.js")).bindActivity(main, ctx);
      break;
    case "feed":
      (await import("./work-bindings.js")).bindFeed(main, ctx);
      break;
    case "feed-instructions":
      (await import("./work-bindings.js")).bindFeedEditor(main, ctx);
      break;
    case "assistants":
    case "assistant":
      (await import("./work-bindings.js")).bindAssistants(main, ctx);
      break;
    case "addons":
      (await import("./work-bindings.js")).bindAddons(main, ctx);
      break;
    case "routines":
      (await import("./work-bindings.js")).bindRoutines(main, ctx);
      break;
    case "studio":
      activeCreatorCleanup = (await import("./studio-bindings.js")).bindStudio(main, ctx) || null;
      break;
    case "creator":
      activeCreatorCleanup = (await import("./creator-video-bind.js")).bindCreatorVideo(main, ctx) || null;
      break;
    case "memory":
      (await import("./work-bindings.js")).bindMemory(main, ctx);
      break;
    case "approvals":
      bindApprovals(main, ctx);
      break;
    case "source":
      bindBriefSource(main, ctx);
      break;
    case "run":
      bindReceipts(main);
      break;
    case "files":
      bindFiles(main, ctx);
      break;
    case "file":
      bindFile(main, ctx);
      break;
    case "search":
      bindSearch(main, ctx);
      break;
    case "spend":
      (await import("./spend-bindings.js")).bindSpend(main, ctx);
      break;
    case "settings":
      (await import("./settings-bindings.js")).bindSettings(main, ctx);
      break;
    case "onboarding":
      (await import("./onboarding-bindings.js")).bindOnboarding(main, ctx);
      break;
    default:
      break;
  }
}
