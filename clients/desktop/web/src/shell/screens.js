import { resolvedTheme } from "./theme.js";
import { effectiveBindings } from "./shortcuts.js";
import { runView } from "./run-view.js";
import { renderChat } from "./views/chat.js";
import { renderFeed } from "./views/feed.js";
import { renderFeedEditor } from "./views/feed-editor.js";
import { renderActivity } from "./views/activity.js";
import { renderReceipts, renderRunList } from "./views/receipts.js";
import { buildReceipts } from "./run-receipts.js";
import { renderAssistants, renderAssistant } from "./views/assistants.js";
import { renderAddons } from "./views/addons.js";
import { renderRoutines } from "./views/routines.js";
import { renderFiles, renderFile } from "./views/files.js";
import { renderMemory } from "./views/memory.js";
import { renderSearch } from "./views/search.js";
import { renderSettings } from "./views/settings.js";
import { renderSpend } from "./views/spend.js";
import { renderApprovals } from "./views/approvals.js";
import { renderOnboarding } from "./views/onboarding.js";
import { renderBriefSource } from "./views/brief-source.js";
import { renderGallery } from "./views/gallery.js";
import { renderNotFound } from "./views/not-found.js";
import { consumePrivateNotice } from "./private-notice.js";
import "./private-chat.js";

async function loadBrief(api) {
  try {
    return await api.briefView();
  } catch (error) {
    return {
      status: "unavailable",
      error: { code: "unavailable", message: error?.message || String(error) },
    };
  }
}

async function loadApprovals(api, practice = false, scope = "full", focus = null) {
  try {
    return await api.approvalsView(practice, scope, focus);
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
      const chat = await api.getChat(route.id);
      const privateNotice = consumePrivateNotice();
      const needsApprovals = route.id === "main" || Boolean(chat.task);
      const briefRequest = route.id === "main" ? loadBrief(api) : Promise.resolve(null);
      const approvalsRequest = needsApprovals ? loadApprovals(api, false, "pending") : Promise.resolve(null);
      const runId = runView.run?.id || chat.task?.detail?.run?.id || chat.task?.run_id || null;
      const detailReq = state.drawerOpen && runId && !chat.task?.detail
        ? api.runDetail(runId).catch(() => null)
        : Promise.resolve(chat.task?.detail || null);
      const diffReq = runId
        ? api.codingDiffGet(runId).catch(() => null)
        : Promise.resolve(null);
      const capsReq = api.capsView().catch((error) => ({
        available: false,
        unavailable_reason: error?.message || String(error),
        caps: { per_run_usd: null, per_day_usd: null, per_action_class_usd: {} },
      }));
      const [approvals, brief, runDetail, codingDiff, capsView] = await Promise.all([
        approvalsRequest,
        briefRequest,
        detailReq,
        diffReq,
        capsReq,
      ]);
      const notices = state.approvalNotices || {};
      const composerUi = {
        ...(state.composerUi || {}),
        runMode: state.preferences?.models?.run_mode || state.composerUi?.runMode || "hybrid",
        capsView,
      };
      if (state.composerUi) state.composerUi.capsView = capsView;
      return {
        data: {
          chat,
          chats: state.chats,
          daemon: state.daemon,
          approvals,
          approvalNotices: notices,
          brief,
          privateNotice,
          codingDiff,
          runDetail,
          capsView,
        },
        html: renderChat({
          chat,
          chats: state.chats,
          daemon: state.daemon,
          approvals,
          approvalNotices: notices,
          brief,
          privateNotice,
          codingDiff,
          runDetail,
          drawerOpen: Boolean(state.drawerOpen),
          composerUi: { ...composerUi, capsView },
        }),
      };
    }
    case "private":
      return { data: { route: route.name }, html: "<hutch-private-chat data-private-route></hutch-private-chat>" };
    case "feed": {
      const [feed, approvals] = await Promise.all([api.feed(), loadApprovals(api, false, "brief")]);
      return { data: { feed, approvals }, html: renderFeed(feed, approvals, state.feedUi || {}) };
    }
    case "feed-instructions": {
      const doc = await api.feedInstructionsGet().catch(() => ({ content: "", versions: [] }));
      return { data: { feedDoc: doc }, html: renderFeedEditor(doc) };
    }
    case "approvals": {
      const practice = route.query.get("practice") === "1";
      const focusId = route.query.get("approval") || null;
      try {
        const approvals = await api.approvalsView(practice, "full", focusId);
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
      const [activity, approvals] = await Promise.all([
        api.activity(),
        loadApprovals(api, false, "pending"),
      ]);
      return {
        data: { activity, approvals },
        html: renderActivity(activity, route, {
          assistants: state.assistants,
          approvals,
          notices: state.approvalNotices || {},
          filterBot: state.activityBotFilter || "all",
        }),
      };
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
      return { data: { assistant: view }, html: renderAssistant(view, state.assistants) };
    }
    case "addons": {
      const catalog = await api.skillsList().catch(() => ({ skills: [], mcp_servers: [] }));
      return { data: { catalog }, html: renderAddons(catalog, state.selectedSkill || null) };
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
        return {
          data: { spend },
          html: renderSpend(spend),
        };
      } catch (error) {
        const message = error?.message || String(error);
        return {
          data: { spend: null, error: message },
          html: renderSpend(null, message),
        };
      }
    }
    case "settings": {
      const shortcutsCount = Object.keys(effectiveBindings(state.shortcutOverrides || {})).length;
      try {
        const [settings, standingRules, channels, modelsCatalog, pairedPhones, account] = await Promise.all([
          api.settingsView(),
          api.standingRulesList().catch(() => []),
          api.channelsList().catch(() => ({})),
          api.modelsCatalog().catch(() => ({})),
          api.pairingList().catch(() => ({ phones: [] })),
          api.accountView().catch(() => null),
        ]);
        const extras = {
          tab: route.tab || "general",
          preferences: state.preferences,
          shortcutsCount,
          standingRules: Array.isArray(standingRules) ? standingRules : [],
          channels,
          modelsCatalog,
          pairedPhones: Array.isArray(pairedPhones?.phones) ? pairedPhones.phones : [],
          assistants: state.assistants,
          account,
        };
        return {
          data: { settings, standingRules: extras.standingRules, channels, modelsCatalog },
          html: renderSettings(state.info, state.daemon, state.theme, settings, state.settingsUi || {}, "", extras),
        };
      } catch (error) {
        const message = error?.message || String(error);
        return {
          data: { settings: null, error: message },
          html: renderSettings(state.info, state.daemon, state.theme, null, state.settingsUi || {}, message, {
            tab: route.tab || "general",
            preferences: state.preferences,
            shortcutsCount,
          }),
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
    case "source": {
      const lineId = route.query.get("line") || "";
      const brief = await loadBrief(api);
      return { data: { brief, lineId }, html: renderBriefSource(brief, lineId) };
    }
    case "gallery":
      return { data: {}, html: renderGallery(resolvedTheme()) };
    default:
      return { data: {}, html: renderNotFound() };
  }
}
