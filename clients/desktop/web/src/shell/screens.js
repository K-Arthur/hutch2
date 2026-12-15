import { resolvedTheme } from "./theme.js";
import { renderChat } from "./views/chat.js";
import { renderFeed } from "./views/feed.js";
import { renderActivity } from "./views/activity.js";
import { renderReceipts, renderRunList } from "./views/receipts.js";
import { buildReceipts } from "./run-receipts.js";
import { renderAssistants, renderAssistant } from "./views/assistants.js";
import { renderRoutines } from "./views/routines.js";
import { renderFiles, renderFile } from "./views/files.js";
import { renderMemory } from "./views/memory.js";
import { renderSearch } from "./views/search.js";
import { renderSettings } from "./views/settings.js";
import { renderSpend } from "./views/spend.js";
import { renderApprovals } from "./views/approvals.js";
import { renderOnboarding } from "./views/onboarding.js";
import { renderGallery } from "./views/gallery.js";
import { renderNotFound } from "./views/not-found.js";

async function loadApprovals(api, practice = false) {
  try {
    return await api.approvalsView(practice);
  } catch (error) {
    return {
      available: false,
      reason: error?.message || String(error),
      cards: [],
      settings: { batch_low_risk: true },
      regret: null,
    };
  }
}

export async function loadScreen(route, state, api) {
  switch (route.name) {
    case "chat": {
      const requests = [api.getChat(route.id)];
      if (route.id === "main") requests.push(loadApprovals(api));
      const [chat, approvals] = await Promise.all(requests);
      return { data: { chat, chats: state.chats, daemon: state.daemon, approvals }, html: renderChat({ chat, chats: state.chats, daemon: state.daemon, approvals }) };
    }
    case "feed": {
      const [feed, approvals] = await Promise.all([api.feed(), loadApprovals(api)]);
      return { data: { feed, approvals }, html: renderFeed(feed, approvals) };
    }
    case "approvals": {
      const practice = route.query.get("practice") === "1";
      try {
        const approvals = await api.approvalsView(practice);
        return {
          data: { approvals, practice },
          html: renderApprovals(approvals, route, state.approvalNotices || {}, "", practice),
        };
      } catch (error) {
        const message = error?.message || String(error);
        return {
          data: { approvals: null, error: message, practice },
          html: renderApprovals(null, route, state.approvalNotices || {}, message, practice),
        };
      }
    }
    case "activity": {
      const activity = await api.activity();
      return { data: { activity }, html: renderActivity(activity, route) };
    }
    case "runs": {
      try {
        const runs = await api.listRuns();
        return { data: { runs }, html: renderRunList(runs) };
      } catch (error) {
        const message = error?.message || String(error);
        return { data: { runs: [], error: message }, html: renderRunList([], message) };
      }
    }
    case "run": {
      try {
        const detail = await api.runDetail(route.id);
        const receipts = buildReceipts(detail);
        return { data: { detail, receipts }, html: renderReceipts(receipts) };
      } catch (error) {
        const message = error?.message || String(error);
        return { data: { error: message }, html: renderRunList([], message) };
      }
    }
    case "assistants": {
      const list = state.assistants;
      const preview = list.length ? await api.getAssistant(list[0].id) : null;
      return { data: { list, preview }, html: renderAssistants(list, preview) };
    }
    case "assistant": {
      const view = await api.getAssistant(route.id);
      return { data: { assistant: view }, html: renderAssistant(view) };
    }
    case "routines": {
      const routines = await api.routines();
      return { data: { routines }, html: renderRoutines(routines, state.assistants) };
    }
    case "files": {
      const files = await api.files("all", "");
      return { data: { files }, html: renderFiles(files, "all", "", state.assistants) };
    }
    case "file": {
      const view = await api.file(route.id);
      return { data: { file: view }, html: renderFile(view, state.assistants) };
    }
    case "memory": {
      const item = await api.memory(route.id);
      return { data: { memory: item }, html: renderMemory(item) };
    }
    case "search": {
      const query = (route.query.get("q") || "").trim();
      const response = await api.search(query);
      return { data: { search: response, query }, html: renderSearch(response, query) };
    }
    case "spend": {
      try {
        const spend = await api.spendView();
        return { data: { spend }, html: renderSpend(spend) };
      } catch (error) {
        const message = error?.message || String(error);
        return { data: { spend: null, error: message }, html: renderSpend(null, message) };
      }
    }
    case "settings": {
      try {
        const settings = await api.settingsView();
        return {
          data: { settings },
          html: renderSettings(state.info, state.daemon, state.theme, settings, state.settingsUi || {}, ""),
        };
      } catch (error) {
        const message = error?.message || String(error);
        return {
          data: { settings: null, error: message },
          html: renderSettings(state.info, state.daemon, state.theme, null, state.settingsUi || {}, message),
        };
      }
    }
    case "onboarding": {
      const [status, options, practice] = await Promise.all([
        api.onboardingStatus(),
        api.onboardingOptions(),
        api.practiceStatus().catch(() => null),
      ]);
      return {
        data: { status, options, practice },
        html: renderOnboarding(status, options, state.onboardingUi || {}, practice),
      };
    }
    case "gallery":
      return { data: {}, html: renderGallery(resolvedTheme()) };
    default:
      return { data: {}, html: renderNotFound() };
  }
}
