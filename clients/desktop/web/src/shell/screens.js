import { resolvedTheme } from "./theme.js";
import { effectiveBindings } from "./shortcuts.js";
import { runView } from "./run-view.js";
import { renderChat } from "./views/chat.js";
import { consumePrivateNotice } from "./private-notice.js";
import { attempt, failures } from "./load-attempt.js";
import { loadProviderOverview } from "./providers-load.js";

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
  if (route.name === "code" || route.name === "code-new" || route.name === "code-engines" || route.name === "code-sessions" || route.name === "code-session") {
    const { loadCodingScreen } = await import("./coding-screen.js");
    return loadCodingScreen(route, state, api);
  }
  const { ABC_ROUTES, loadAbcScreen } = await import("./abc-screens.js");
  if (ABC_ROUTES.has(route.name)) return loadAbcScreen(route, api);
  switch (route.name) {
    case "chat": {
      const chat = await api.getChat(route.id);
      const privateNotice = consumePrivateNotice();
      const needsApprovals = route.id === "main" || Boolean(chat.task);
      const briefRequest = route.id === "main"
        ? loadBrief(api)
        : Promise.resolve(null);
      const approvalsRequest = needsApprovals ? loadApprovals(api, false, "pending") : Promise.resolve(null);
      const awaitApprovals = route.id === "main" ? Promise.resolve(null) : approvalsRequest;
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
      const computerReq = api.abcRequest("GET", "/v1/computer/sessions").catch(() => []);
      const [approvals, runDetail, codingDiff, sessions] = await Promise.all([awaitApprovals, detailReq, diffReq, computerReq]);
      const agentId = chat.summary.assistant_id || chat.assistant?.id || null;
      const computerSession = Array.isArray(sessions)
        ? sessions.find((item) => item.bot_id === agentId) || (runId ? sessions.find((item) => item.run_id === runId) : null)
        : null;
      const computer = {
        session: computerSession,
        agentId: computerSession?.bot_id || agentId,
        agentName: chat.assistant?.name || chat.summary.assistant_name || agentId || "Agent",
      };
      const notices = state.approvalNotices || {};
      const capsView = {
        available: false,
        unavailable_reason: "loading",
        caps: { per_run_usd: null, per_day_usd: null, per_action_class_usd: {} },
      };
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
          brief: null,
          privateNotice,
          codingDiff,
          runDetail,
          capsView,
          computer,
        },
        pending: {
          brief: briefRequest,
          capsView: capsReq,
          approvals: route.id === "main" ? approvalsRequest : null,
        },
        html: renderChat({
          chat,
          chats: state.chats,
          daemon: state.daemon,
          approvals,
          approvalNotices: notices,
          brief: null,
          privateNotice,
          codingDiff,
          runDetail,
          drawerOpen: Boolean(state.drawerOpen),
          composerUi: { ...composerUi, capsView },
          computer,
        }),
      };
    }
    case "private":
      await import("./private-chat.js");
      return { data: { route: route.name }, html: "<hutch-private-chat data-private-route></hutch-private-chat>" };
    case "feed": {
      const { renderFeed } = await import("./views/feed.js");
      const [feed, approvals] = await Promise.all([api.feed(), loadApprovals(api, false, "brief")]);
      return { data: { feed, approvals }, html: renderFeed(feed, approvals, state.feedUi || {}) };
    }
    case "feed-instructions": {
      const { renderFeedEditor } = await import("./views/feed-editor.js");
      const doc = await api.feedInstructionsGet();
      return { data: { feedDoc: doc }, html: renderFeedEditor(doc) };
    }
    case "approvals": {
      const { renderApprovals } = await import("./views/approvals.js");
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
      const { renderActivity } = await import("./views/activity.js");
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
      const { renderRunList } = await import("./views/receipts.js");
      try {
        const runs = await api.listRuns();
        return { data: { runs }, html: renderRunList(runs) };
      } catch (error) {
        const message = error?.message || String(error);
        return { data: { runs: [], error: message }, html: renderRunList([], message) };
      }
    }
    case "run": {
      const [{ renderReceipts, renderRunList }, { buildReceipts }] = await Promise.all([
        import("./views/receipts.js"),
        import("./run-receipts.js"),
      ]);
      try {
        const detail = await api.runDetail(route.id);
        const receipts = buildReceipts(detail);
        const screen = await (await import("./computer-load.js")).screenSection(api, detail);
        // Browser steps sit under the run's heading, ahead of its receipts.
        const html = renderReceipts(receipts).replace("</header>", `</header>${screen}`);
        return { data: { detail, receipts }, html };
      } catch (error) {
        const message = error?.message || String(error);
        return { data: { error: message }, html: renderRunList([], message) };
      }
    }
    case "assistants": {
      const { renderAssistants } = await import("./views/assistants.js");
      const list = state.assistants;
      const preview = list.length ? await api.getAssistant(list[0].id) : null;
      return { data: { list, preview }, html: renderAssistants(list, preview) };
    }
    case "assistant": {
      const { renderAssistant } = await import("./views/assistants.js");
      const view = await api.getAssistant(route.id);
      return { data: { assistant: view }, html: renderAssistant(view, state.assistants) };
    }
    case "addons": {
      const { renderAddons } = await import("./views/addons.js");
      const load = await attempt(api.skillsList(), { skills: [], mcp_servers: [] });
      const catalog = load.value;
      return { data: { catalog, error: load.error }, html: renderAddons(catalog, state.selectedSkill || null, load.error) };
    }
    case "routines": {
      const runId = route.query.get("run");
      const firingId = route.query.get("firing");
      if (runId && firingId) {
        const { loadRoutineRun } = await import("./views/routine-run.js");
        return loadRoutineRun(api, runId, firingId, state.assistants);
      }
      const { renderRoutines } = await import("./views/routines.js");
      const routines = await api.routines();
      return { data: { routines }, html: renderRoutines(routines, state.assistants) };
    }
    case "studio": {
      const { loadStudioScreen } = await import("./screens-studio.js");
      return loadStudioScreen(api, state);
    }
    case "creator": {
      const { loadCreatorScreen } = await import("./screens-studio.js");
      return loadCreatorScreen(route, api, state);
    }
    case "files": {
      const { renderFiles } = await import("./views/files.js");
      const files = await api.files("all", "");
      return { data: { files }, html: renderFiles(files, "all", "", state.assistants) };
    }
    case "file": {
      const { renderFile } = await import("./views/files.js");
      const view = await api.file(route.id);
      return { data: { file: view }, html: renderFile(view, state.assistants) };
    }
    case "memory": {
      const { renderMemory } = await import("./views/memory.js");
      const item = await api.memory(route.id);
      return { data: { memory: item }, html: renderMemory(item) };
    }
    case "search": {
      const { renderSearch } = await import("./views/search.js");
      const query = (route.query.get("q") || "").trim();
      const response = await api.search(query);
      return { data: { search: response, query }, html: renderSearch(response, query) };
    }
    case "spend": {
      const { renderSpend } = await import("./views/spend.js");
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
      const { renderSettings } = await import("./views/settings.js");
      const shortcutsCount = Object.keys(effectiveBindings(state.shortcutOverrides || {})).length;
      try {
        const [settings, rulesLoad, channelsLoad, modelsLoad, phonesLoad, accountLoad, voiceStatusLoad, voiceModelsLoad, voiceDevicesLoad] = await Promise.all([
          api.settingsView(),
          attempt(api.standingRulesList(), []),
          attempt(api.channelsList(), {}),
          attempt(api.modelsCatalog(), {}),
          attempt(api.pairingList(), { phones: [] }),
          attempt(api.accountView(), null),
          attempt(api.voiceStatus(), {}),
          attempt(api.voiceModels(), { models: [], jobs: [] }),
          attempt(api.voiceDevices(), { input: [], output: [], selected: {} }),
        ]);
        const standingRules = rulesLoad.value;
        const channels = channelsLoad.value;
        const modelsCatalog = modelsLoad.value;
        const pairedPhones = phonesLoad.value;
        const account = accountLoad.value;
        const loadErrors = failures({
          rules: rulesLoad,
          channels: channelsLoad,
          models: modelsLoad,
          phone: phonesLoad,
          relay: accountLoad,
        });
        const activeTab = route.tab || "general";
        const call = (name, fallback) =>
          typeof api[name] === "function"
            ? attempt(api[name](), fallback)
            : Promise.resolve({ value: fallback, error: "" });
        let mailExtras = null;
        if (activeTab === "email") {
          const [providersLoad, accountsLoad] = await Promise.all([
            call("mailProviders", {}),
            call("mailAccounts", { accounts: [], default_account_id: null }),
          ]);
          mailExtras = {
            providers: Array.isArray(providersLoad.value?.providers) ? providersLoad.value.providers : [],
            accounts: Array.isArray(accountsLoad.value?.accounts) ? accountsLoad.value.accounts : [],
            default_account_id: accountsLoad.value?.default_account_id ?? null,
            errors: failures({ accounts: accountsLoad, providers: providersLoad }),
          };
        }
        const providersExtras = activeTab === "connections" ? await loadProviderOverview(api) : { value: null, error: "" };
        const creatorExtras = activeTab === "creator"
          ? await (await import("./screens-studio.js")).loadCreatorSettings(api)
          : null;
        const computerExtras = activeTab === "computer"
          ? await (await import("./computer-load.js")).loadComputerSettings(api)
          : null;
        const videoEditorExtras = activeTab === "video-editor"
          ? await (await import("./screens-studio.js")).loadVideoEditorSettings(api, state)
          : null;
        const vaultLoad = activeTab === "vault"
          ? await attempt(api.vaultView(), null)
          : { value: null, error: "" };
        const extras = {
          tab: activeTab,
          videoEditor: videoEditorExtras,
          vault: vaultLoad.value,
          vaultError: vaultLoad.error,
          computer: computerExtras,
          preferences: state.preferences,
          screenReader: state.screenReader || {},
          shortcutsCount,
          standingRules: Array.isArray(standingRules) ? standingRules : [],
          channels,
          modelsCatalog,
          pairedPhones: Array.isArray(pairedPhones?.phones) ? pairedPhones.phones : [],
          assistants: state.assistants,
          account,
          mail: mailExtras || { accounts: [], providers: [] },
          mailErrors: mailExtras?.errors || {},
          creator: creatorExtras,
          providers: { overview: providersExtras.value || null, error: providersExtras.error || "" },
          voice: {
            status: voiceStatusLoad.value,
            models: voiceModelsLoad.value,
            devices: voiceDevicesLoad.value,
            errors: failures({
              status: voiceStatusLoad,
              models: voiceModelsLoad,
              devices: voiceDevicesLoad,
            }),
          },
          loadErrors,
        };
        return {
          data: { settings, standingRules: extras.standingRules, channels, modelsCatalog, mail: extras.mail, creator: creatorExtras, videoEditor: videoEditorExtras, providers: extras.providers },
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
      const { renderOnboarding } = await import("./views/onboarding.js");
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
      const { renderBriefSource } = await import("./views/brief-source.js");
      const lineId = route.query.get("line") || "";
      const brief = await loadBrief(api);
      return { data: { brief, lineId }, html: renderBriefSource(brief, lineId) };
    }
    case "gallery": {
      const { renderGallery } = await import("./views/gallery.js");
      return { data: {}, html: renderGallery(resolvedTheme()) };
    }
    default: {
      const { renderNotFound } = await import("./views/not-found.js");
      return { data: {}, html: renderNotFound() };
    }
  }
}
