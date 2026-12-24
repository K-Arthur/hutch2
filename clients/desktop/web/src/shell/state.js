function tauri() {
  return window.__TAURI__;
}

export function hasBridge() {
  return Boolean(tauri()?.core?.invoke);
}

async function invoke(name, args) {
  const bridge = tauri();
  if (!bridge?.core?.invoke) {
    throw new Error("This build must run inside the Hutch app. The gallery remains available at web/index.html.");
  }
  return bridge.core.invoke(name, args);
}

export const api = {
  appInfo: () => invoke("get_app_info"),
  daemonStatus: () => invoke("daemon_status"),
  briefView: () => invoke("brief_view"),
  openBriefSource: (path) => invoke("open_brief_source", { path }),
  listChats: () => invoke("list_chats"),
  getChat: (chatId) => invoke("get_chat", { chatId }),
  sendMessage: (chatId, text) => invoke("send_message", { chatId, text }),
  createChat: (assistantId) => invoke("create_chat", { assistantId }),
  listAssistants: () => invoke("list_assistants"),
  getAssistant: (assistantId) => invoke("get_assistant", { assistantId }),
  botCreate: (payload) => invoke("bot_create", { payload }),
  botUpdate: (botId, payload) => invoke("bot_update", { botId, payload }),
  activity: () => invoke("list_activity"),
  feed: () => invoke("list_feed"),
  feedInstructionsGet: () => invoke("feed_instructions_get"),
  feedInstructionsSave: (content, note = "") => invoke("feed_instructions_save", { content, note }),
  feedVersionRestore: (versionId) => invoke("feed_version_restore", { versionId }),
  feedMuteSource: (source, muted) => invoke("feed_mute_source", { source, muted }),
  feedDismiss: (cardId) => invoke("feed_dismiss", { cardId }),
  files: (filter = "all", query = "") => invoke("list_files", { filter, query }),
  file: (fileId) => invoke("get_file", { fileId }),
  exportFile: (fileId, destination = null) => invoke("export_file", { fileId, destination }),
  filePreviewOpen: (fileId) => invoke("file_preview_open", { fileId }),
  filePreviewClose: (previewId) => invoke("file_preview_close", { previewId }),
  filePreviewSource: (fileId) => invoke("file_preview_source", { fileId }),
  previewOpenExternal: (url) => invoke("preview_open_external", { url }),
  previewOpenInBrowser: (previewId) => invoke("preview_open_in_browser", { previewId }),
  exportSession: (args = {}) =>
    invoke("export_session", {
      format: args.format,
      chatId: args.chatId ?? null,
      runId: args.runId ?? null,
      title: args.title ?? null,
      kind: args.kind ?? "chat",
      allowLivePrivate: Boolean(args.allowLivePrivate),
      destination: args.destination ?? null,
    }),
  chooseAttachment: () => invoke("choose_attachment"),
  checkAttachment: (path) => invoke("check_attachment", { path }),
  allowAttachment: (path, chatId, chatTitle) =>
    invoke("allow_attachment", { path, chatId, chatTitle }),
  createPastedAttachment: (text, chatId, chatTitle) =>
    invoke("create_pasted_attachment", { text, chatId, chatTitle }),
  openHutchFolder: (fileId = null) => invoke("open_hutch_folder", { fileId }),
  memory: (memoryId) => invoke("get_memory", { memoryId }),
  memorySave: (memoryId, content) => invoke("memory_save", { memoryId, content }),
  memoryOpen: (memoryId) => invoke("memory_open", { memoryId }),
  routines: () => invoke("list_routines"),
  routineCreate: (payload) => invoke("routine_create", { payload }),
  routineToggle: (routineId, enabled) => invoke("routine_toggle", { routineId, enabled }),
  search: (query) => invoke("search", { query }),
  selftestMode: () => invoke("selftest_mode"),
  selftestData: () => invoke("selftest_data"),
  report: (payload) => invoke("selftest_report", payload),
  shellStage: (name, at) => invoke("shell_stage", { name, at }),
  firstFrame: (at) => invoke("shell_first_frame", { at }),
  daemonStart: () => invoke("daemon_start"),
  daemonStop: () => invoke("daemon_stop"),
  daemonRetry: () => invoke("daemon_retry"),
  createRun: (assistantId, prompt, modelOverride = null, provider = null, chatId = null, chatTitle = null, persistent = null) =>
    invoke("create_run", { assistantId, prompt, modelOverride, provider, chatId, chatTitle, persistent }),
  privateModelPreview: ({ botId = "default", provider = null, model = null } = {}) =>
    invoke("private_model_preview", { botId, provider, model }),
  privateModelOptions: () => invoke("private_model_options"),
  privateCreateRun: (assistantId, prompt, provider, model) =>
    invoke("private_create_run", { assistantId, prompt, provider, model }),
  privateApprovals: (runId) => invoke("private_approvals", { runId }),
  selftestMarker: (name) => invoke("selftest_marker", { name }),
  selftestDaemonEmit: (view) => invoke("selftest_daemon_emit", { view }),
  selftestResize: (width, height) => invoke("selftest_resize_window", { width, height }),
  cancelRun: (runId) => invoke("cancel_run", { runId }),
  decideApproval: (approvalId, decision) =>
    invoke("decide_approval", { approvalId, decision }),
  runDetail: (runId) => invoke("run_detail", { runId }),
  listRuns: (limit = 50) => invoke("list_runs", { limit }),
  presenceSnapshot: () => invoke("presence_snapshot"),
  spendView: () => invoke("spend_view"),
  capsView: () => invoke("caps_view"),
  setCaps: (caps) => invoke("set_caps", { caps }),
  approvalsView: (practice = false, scope = "full", focus = null) =>
    invoke("approvals_view", { practice, scope, focus }),
  setApprovalSettings: (batchLowRisk) => invoke("set_approval_settings", { batchLowRisk }),
  decideApprovalResult: (approvalId, decision, practice = false) =>
    invoke("approval_decide", { approvalId, decision, practice }),
  settingsView: () => invoke("settings_view"),
  accountView: () => invoke("account_view"),
  accountRefresh: () => invoke("account_refresh"),
  settingsSaveKey: (providerId, key, model) =>
    invoke("settings_save_key", { providerId, key, model }),
  settingsRemoveKey: (providerId) => invoke("settings_remove_key", { providerId }),
  settingsTestKey: (providerId) => invoke("settings_test_key", { providerId }),
  subscriptionStatus: (planId) => invoke("subscription_status", { planId }),
  subscriptionSignIn: (planId) => invoke("subscription_sign_in", { planId }),
  subscriptionCancelSignIn: (planId) => invoke("subscription_cancel_sign_in", { planId }),
  subscriptionSignOut: (planId) => invoke("subscription_sign_out", { planId }),
  pairingList: () => invoke("pairing_list"),
  pairingStart: () => invoke("pairing_start"),
  pairingRemove: (deviceId) => invoke("pairing_remove", { deviceId }),
  preferencesGet: () => invoke("preferences_get"),
  preferencesPatch: (patch) => invoke("preferences_patch", { patch }),
  screenReaderDetect: (choice = null) => invoke("screen_reader_detect", { choice }),
  shortcutsGet: () => invoke("shortcuts_get"),
  shortcutsSave: (bindings) => invoke("shortcuts_save", { bindings }),
  shortcutsReset: () => invoke("shortcuts_reset"),
  standingRulesList: () => invoke("standing_rules_list"),
  standingRuleEdit: (ruleId, patch) => invoke("standing_rule_edit", { ruleId, patch }),
  standingRuleRevoke: (ruleId) => invoke("standing_rule_revoke", { ruleId }),
  skillsList: () => invoke("skills_list"),
  skillGet: (skillId) => invoke("skill_get", { skillId }),
  skillPassGate: (skillId, digest) => invoke("skill_pass_gate", { skillId, digest }),
  codingDiffGet: (runId) => invoke("coding_diff_get", { runId }),
  codingDiffAction: (runId, action) => invoke("coding_diff_action", { runId, action }),
  channelsList: () => invoke("channels_list"),
  channelSave: (payload) => invoke("channel_save", { payload }),
  modelsCatalog: () => invoke("models_catalog"),
  windowCloseOrHide: () => invoke("window_close_or_hide"),
  appQuitNow: () => invoke("app_quit_now"),
  exportEverything: (destination = null) => invoke("export_everything", { destination }),
  deleteEverything: (confirmation) => invoke("delete_everything", { confirmation }),
  onboardingStatus: () => invoke("onboarding_status"),
  onboardingOptions: () => invoke("onboarding_options"),
  connectOwnKey: (providerId, key, model) =>
    invoke("onboarding_connect_own_key", { providerId, key, model }),
  connectPlanKey: (planId, key) => invoke("onboarding_connect_plan_key", { planId, key }),
  connectLocal: (providerId, apiBase, model) =>
    invoke("onboarding_connect_local", { providerId, apiBase, model }),
  detectLocal: () => invoke("onboarding_local_detect"),
  localSize: (model) => invoke("onboarding_local_size", { model }),
  localDownload: (model) => invoke("onboarding_local_download", { model }),
  downloadStatus: () => invoke("onboarding_download_status"),
  workspaceDefault: () => invoke("onboarding_workspace_default"),
  chooseWorkspace: () => invoke("onboarding_choose_workspace"),
  setWorkspace: (path) => invoke("onboarding_set_workspace", { path }),
  permissions: () => invoke("onboarding_permissions"),
  practiceStart: () => invoke("onboarding_practice_start"),
  practiceStatus: () => invoke("onboarding_practice_status"),
  skipOnboarding: () => invoke("onboarding_skip"),
  engineStart: () => invoke("onboarding_engine_start"),
  firstRun: (prompt) => invoke("onboarding_first_run", { prompt }),
  completeOnboarding: () => invoke("onboarding_complete"),
  subscribeRun: (runId, after) => invoke("subscribe_run", { runId, after }),
  unsubscribeRun: () => invoke("unsubscribe_run"),
  dropRunStream: () => invoke("selftest_drop_run_stream"),
  voiceStatus: () => invoke("voice_status"),
  voiceModels: () => invoke("voice_models"),
  voiceInstallModel: (modelId, source = null) => invoke("voice_install_model", { modelId, source }),
  voiceDeleteModel: (modelId) => invoke("voice_delete_model", { modelId }),
  voiceDevices: () => invoke("voice_devices"),
  voiceSelectDevices: (input, output) => invoke("voice_select_devices", { input, output }),
  voiceStartSession: (request) => invoke("voice_start_session", { request }),
  voiceStopSession: (sessionId) => invoke("voice_stop_session", { sessionId }),
  voiceMute: (sessionId, muted) => invoke("voice_mute", { sessionId, muted }),
  voiceInterrupt: (sessionId) => invoke("voice_interrupt", { sessionId }),
  voiceMode: (sessionId, mode) => invoke("voice_mode", { sessionId, mode }),
  voiceTalk: (sessionId, held) => invoke("voice_talk", { sessionId, held }),
  voiceSnapshot: (sessionId) => invoke("voice_snapshot", { sessionId }),
  voiceSubscribeSession: (sessionId, after = 0) =>
    invoke("voice_subscribe_session", { sessionId, after }),
  voiceUnsubscribeSession: () => invoke("voice_unsubscribe_session"),
  voiceSubscribeModels: (after = 0) => invoke("voice_subscribe_models", { after }),
  voiceUnsubscribeModels: () => invoke("voice_unsubscribe_models"),
  onVoiceEvent: (handler) =>
    window.__TAURI__.event.listen("voice-event", (event) => handler(event.payload)),
  onDaemon: (handler) =>
    window.__TAURI__.event.listen("daemon-status", (event) => handler(event.payload)),
  onRunRecord: (handler) =>
    window.__TAURI__.event.listen("run-record", (event) => handler(event.payload)),
  onRunState: (handler) =>
    window.__TAURI__.event.listen("run-state", (event) => handler(event.payload)),
  onRunError: (handler) =>
    window.__TAURI__.event.listen("run-error", (event) => handler(event.payload)),
  onPresence: (handler) =>
    window.__TAURI__.event.listen("presence", (event) => handler(event.payload)),
  onPreviewChanged: (handler) =>
    window.__TAURI__.event.listen("preview-changed", (event) => handler(event.payload)),
};
