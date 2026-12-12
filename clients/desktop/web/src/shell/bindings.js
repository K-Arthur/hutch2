import { setTheme } from "./theme.js";
import { renderFileResults } from "./views/files.js";
import { searchBody } from "./views/search.js";

function debounce(callback, wait) {
  let timer = 0;
  return (...args) => {
    window.clearTimeout(timer);
    timer = window.setTimeout(() => callback(...args), wait);
  };
}

function bindChat(main, ctx) {
  const composer = main.querySelector("hutch-composer");
  composer?.addEventListener("hutch-composer-send", async (event) => {
    try {
      await ctx.api.sendMessage(ctx.data.chat.summary.id, event.detail.text);
      await ctx.refreshAll();
    } catch (error) {
      ctx.showError(error);
    }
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

export function bindScreen(ctx) {
  const main = document.getElementById("shell-main");
  if (!main) return;
  switch (ctx.route.name) {
    case "chat":
      bindChat(main, ctx);
      break;
    case "files":
      bindFiles(main, ctx);
      break;
    case "search":
      bindSearch(main, ctx);
      break;
    case "settings":
      bindSettings(main, ctx);
      break;
    default:
      break;
  }
}
