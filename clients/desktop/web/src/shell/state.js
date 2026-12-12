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
  listChats: () => invoke("list_chats"),
  getChat: (chatId) => invoke("get_chat", { chatId }),
  sendMessage: (chatId, text) => invoke("send_message", { chatId, text }),
  createChat: (assistantId) => invoke("create_chat", { assistantId }),
  listAssistants: () => invoke("list_assistants"),
  getAssistant: (assistantId) => invoke("get_assistant", { assistantId }),
  activity: () => invoke("list_activity"),
  feed: () => invoke("list_feed"),
  files: (filter = "all", query = "") => invoke("list_files", { filter, query }),
  file: (fileId) => invoke("get_file", { fileId }),
  memory: (memoryId) => invoke("get_memory", { memoryId }),
  routines: () => invoke("list_routines"),
  search: (query) => invoke("search", { query }),
  selftestMode: () => invoke("selftest_mode"),
  selftestData: () => invoke("selftest_data"),
  report: (payload) => invoke("selftest_report", payload),
  firstFrame: (at) => invoke("shell_first_frame", { at }),
  onDaemon: (handler) =>
    window.__TAURI__.event.listen("daemon-status", (event) => handler(event.payload)),
};
