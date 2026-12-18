/* Shared shell state, frame rendering and failure mapping. */
(function (root) {
  "use strict";

  const R = root.HutchRender;
  const A = root.HutchApi;
  const appEl = document.getElementById("app");
  const LAST_SYNC_KEY = "hutch.mobile.lastSynced";
  const CONFIRM_KEY = "hutch.mobile.confirmApprovals";

  function readLastSynced() {
    try {
      const value = Number(window.localStorage.getItem(LAST_SYNC_KEY));
      return Number.isFinite(value) && value > 0 ? value : null;
    } catch (_) {
      return null;
    }
  }

  function readConfirmMode() {
    try {
      return window.localStorage.getItem(CONFIRM_KEY) === "sending_payments"
        ? "sending_payments" : "every";
    } catch (_) {
      return "every";
    }
  }

  function saveConfirmMode(mode) {
    const clean = mode === "sending_payments" ? "sending_payments" : "every";
    try { window.localStorage.setItem(CONFIRM_KEY, clean); } catch (_) { /* keep the in-memory mode */ }
    return clean;
  }

  const state = {
    screen: "loading",
    tab: "feed",
    subview: null,
    session: { paired: false, paired_at: "" },
    bots: [],
    runs: [],
    daemon: null,
    runDetails: {},
    detailKeys: {},
    online: true,
    lastSynced: readLastSynced(),
    syncing: false,
    chatBotId: "default",
    messageDraft: "",
    sendBusy: false,
    sendError: "",
    sendNotice: "",
    pairPayload: "",
    pairBase: "http://127.0.0.1:8787",
    pairName: "Android phone",
    pairToken: "",
    pairError: "",
    pairingBusy: false,
    welcomeNote: false,
    job: null,
    jobReturn: null,
    unpairBusy: false,
    unpairError: "",
    approval: null,
    practiceApproval: null,
    practiceLoading: false,
    practiceError: "",
    confirmMode: readConfirmMode(),
    confirmSetupFrom: "",
    lastViewKey: "",
  };

  function saveLastSynced() {
    try {
      if (state.lastSynced) window.localStorage.setItem(LAST_SYNC_KEY, String(state.lastSynced));
    } catch (_) {
      /* The offline note falls back to "not yet" when storage is unavailable. */
    }
  }

  function viewKey() {
    if (state.screen !== "shell") return state.screen;
    const approval = state.approval ? `${state.approval.id || "practice"}:${state.approval.phase}` : "";
    const practice = state.practiceApproval ? `practice:${state.practiceApproval.id || "new"}` : "";
    return ["shell", state.tab, state.subview || "", state.job ? state.job.runId : "", approval, practice].join(":");
  }

  function isDraftField(element) {
    return element && (element.tagName === "INPUT" || element.tagName === "TEXTAREA") &&
      (element.id === "message-input" || element.closest(".pair-form"));
  }

  function render(force) {
    if (!force && isDraftField(document.activeElement)) return;
    const body = appEl.querySelector(".screen-body");
    const approvalBody = appEl.querySelector(".approval-body");
    const key = viewKey();
    const sameView = key === state.lastViewKey;
    const atBottom = body ? body.scrollTop + body.clientHeight >= body.scrollHeight - 48 : true;
    const previousTop = body ? body.scrollTop : 0;
    const previousApprovalTop = approvalBody ? approvalBody.scrollTop : 0;
    appEl.innerHTML = R.renderApp(state);
    state.lastViewKey = key;
    const nextApproval = appEl.querySelector(".approval-body");
    if (nextApproval && sameView) nextApproval.scrollTop = previousApprovalTop;
    const nextBody = appEl.querySelector(".screen-body");
    if (!nextBody) return;
    const scrollView = key.includes(":chat") || key.includes(":job");
    if (sameView && scrollView && atBottom) nextBody.scrollTop = nextBody.scrollHeight;
    else if (sameView) nextBody.scrollTop = previousTop;
    else nextBody.scrollTop = scrollView ? nextBody.scrollHeight : 0;
  }

  function markOnline() {
    state.online = true;
    state.lastSynced = Date.now();
    saveLastSynced();
  }

  function handleFailure(error, target) {
    const parsed = A.parseError(error);
    if (parsed.code === "unpaired" || parsed.code === "unauthorized") {
      state.session = { paired: false, paired_at: "" };
      state.screen = "welcome";
      state.welcomeNote = parsed.code === "unauthorized";
      state.subview = null;
      state.job = null;
      render(true);
      return parsed;
    }
    if (parsed.code === "unreachable") {
      state.online = false;
      if (target === "job" && state.job) state.job.offline = true;
      render();
    }
    return parsed;
  }

  root.HutchRuntime = {
    appEl,
    state,
    render,
    markOnline,
    handleFailure,
    saveLastSynced,
    saveConfirmMode,
    viewKey,
  };
})(typeof window !== "undefined" ? window : globalThis);
