/* Event wiring and boot for the S3.4 mobile shell. */
(function () {
  "use strict";

  const A = window.HutchApi;
  const runtime = window.HutchRuntime;
  const actions = window.HutchActions;
  const approvalActions = window.HutchApprovalActions;
  const surfaceActions = window.HutchSurfaceActions;
  const state = runtime.state;
  const render = runtime.render;
  const appEl = runtime.appEl;

  function handleClick(event) {
    const target = event.target.closest("[data-action]");
    if (!target) return;
    const action = target.dataset.action;
    if (action === "go-pair") {
      state.screen = "pair";
      state.pairError = "";
      render(true);
    } else if (action === "no-computer") {
      state.welcomeNote = !state.welcomeNote;
      render(true);
    } else if (action === "back-welcome") {
      state.screen = "welcome";
      state.pairError = "";
      render(true);
    } else if (action === "go-shell") {
      state.screen = "shell";
      state.tab = "feed";
      state.subview = null;
      render(true);
      actions.refreshAll(true);
    } else if (action === "tab") {
      actions.selectTab(target.dataset.tab);
    } else if (action === "open-run") {
      actions.openJob(target.dataset.run);
    } else if (action === "open-bot") {
      state.chatBotId = target.dataset.bot;
      state.tab = "chat";
      state.subview = null;
      state.sendError = "";
      render(true);
      actions.loadChatDetails().then(() => render(true));
      actions.refreshAll(true);
    } else if (action === "open-assistants" || action === "open-settings") {
      state.subview = action === "open-assistants" ? "assistants" : "settings";
      state.unpairError = "";
      render(true);
      actions.refreshAll(true);
    } else if (action === "back-computer") {
      state.subview = null;
      state.tab = "computer";
      render(true);
      actions.refreshAll(true);
    } else if (action === "back-job") {
      actions.leaveJob();
    } else if (action === "stop-run") {
      actions.doStopRun();
    } else if (action === "unpair") {
      actions.doUnpair();
    } else if (action === "open-approval") {
      approvalActions.openApproval(target.dataset.approval);
    } else if (action === "approval-option") {
      approvalActions.chooseOption(target.dataset.decision);
    } else if (action === "close-approval") {
      approvalActions.closeApproval();
    } else if (action === "approval-open-job") {
      approvalActions.openApprovalRun();
    } else if (action === "approval-retry") {
      approvalActions.retryApproval();
    } else if (action === "practice-approval") {
      approvalActions.startPractice(target.dataset.decision);
    } else if (action === "retry-practice") {
      approvalActions.ensurePracticeApproval(true);
    } else if (action === "open-confirm-setup") {
      state.screen = "confirm";
      state.confirmSetupFrom = "settings";
      render(true);
    } else if (action === "confirm-mode") {
      approvalActions.selectConfirmMode(target.dataset.mode);
    } else if (action === "confirm-save") {
      approvalActions.saveConfirmMode();
    } else if (action === "confirm-later") {
      approvalActions.skipConfirmSetup();
    }
  }

  function handleInput(event) {
    const id = event.target.id;
    if (id === "pair-payload") state.pairPayload = event.target.value;
    if (id === "pair-base") state.pairBase = event.target.value;
    if (id === "pair-name") state.pairName = event.target.value;
    if (id === "pair-token") state.pairToken = event.target.value;
    if (id === "message-input") state.messageDraft = event.target.value;
  }

  function handleSubmit(event) {
    const form = event.target.closest("form[data-action]");
    if (!form) return;
    event.preventDefault();
    if (form.dataset.action === "pair-submit") actions.doPair();
    if (form.dataset.action === "send-message") actions.doSend();
  }

  async function boot() {
    appEl.addEventListener("click", handleClick);
    appEl.addEventListener("input", handleInput);
    appEl.addEventListener("submit", handleSubmit);
    window.addEventListener("resize", () => render(true));
    document.addEventListener("visibilitychange", () => {
      if (document.hidden) return;
      if (state.screen === "shell") actions.refreshAll(true);
      approvalActions.takePendingApproval();
      surfaceActions.takePendingSurface();
    });
    window.addEventListener("focus", () => {
      approvalActions.takePendingApproval();
      surfaceActions.takePendingSurface();
    });
    try {
      const shell = await A.invoke("shell_state", {});
      if (shell && shell.paired) {
        state.session = shell;
        state.screen = "shell";
        state.tab = "feed";
        await actions.refreshAll(true);
        approvalActions.takePendingApproval();
        surfaceActions.takePendingSurface();
      } else {
        state.screen = "welcome";
      }
    } catch (_) {
      state.screen = "welcome";
    }
    render(true);
    window.setInterval(() => {
      if (state.screen === "shell" && state.session.paired) actions.refreshAll(false);
    }, 5000);
    window.setInterval(() => {
      if (state.screen === "shell" && state.subview === "job" && state.job && state.job.watch) render();
    }, 1000);
    window.setInterval(() => approvalActions.takePendingApproval(), 1500);
    window.setInterval(() => surfaceActions.takePendingSurface(), 1500);
  }

  boot();
})();
