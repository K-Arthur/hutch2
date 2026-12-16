// Hutch push proof test screen. This is a dev surface, not a designed screen.
// It never logs the channel token or the FCM device token.

const tauri = window.__TAURI__;
const core = tauri && tauri.core;
const logLines = [];

function log(message) {
  const line = `${new Date().toISOString()} ${message}`;
  logLines.push(line);
  if (logLines.length > 80) logLines.shift();
  const el = document.getElementById("log");
  if (el) el.textContent = logLines.join("\n");
}

function text(id) {
  const el = document.getElementById(id);
  return el ? el.value.trim() : "";
}

function transport() {
  const baseUrl = text("base-url");
  const channelToken = text("channel-token");
  if (!baseUrl || !channelToken) {
    throw new Error("enter the daemon base URL and channel token first");
  }
  return { baseUrl, channelToken };
}

async function invoke(name, args) {
  if (!core || !core.invoke) throw new Error("the Tauri bridge is unavailable");
  return core.invoke(name, args || {});
}

function setText(id, value) {
  const el = document.getElementById(id);
  if (el) el.textContent = value;
}

async function refreshState() {
  try {
    const state = await invoke("registration_state");
    setText(
      "registration-state",
      state.registered
        ? `FCM token held in Rust state (${state.token_length} chars; not displayed)`
        : "No FCM token registered yet"
    );
  } catch (error) {
    setText("registration-state", `State unavailable: ${error}`);
  }
}

async function enableNotifications() {
  try {
    const configured = await invoke("configure_notifications");
    log(`notifications configured: ${JSON.stringify(configured)}`);
    const registered = await invoke("register_push");
    log(`FCM registered: length ${registered.token_length}`);
    await refreshState();
  } catch (error) {
    log(`notification setup failed: ${error}`);
    await refreshState();
  }
}

async function registerWithDaemon() {
  try {
    const { baseUrl, channelToken } = transport();
    const result = await invoke("register_device", { baseUrl, channelToken });
    log(`device registration HTTP ${result.status}: ${JSON.stringify(result.body)}`);
  } catch (error) {
    log(`device registration failed: ${error}`);
  }
}

async function triggerOnce() {
  const { baseUrl, channelToken } = transport();
  const summary = text("summary") || "Push proof approval";
  const result = await invoke("trigger_test_approval", { baseUrl, channelToken, summary });
  const approvalId =
    result.body && result.body.id ? result.body.id : "(no id in response)";
  log(`test approval HTTP ${result.status}: ${approvalId}`);
  return result;
}

async function triggerOne() {
  try {
    const result = await triggerOnce();
    setText("trigger-state", `Triggered HTTP ${result.status}`);
  } catch (error) {
    setText("trigger-state", `Trigger failed: ${error}`);
    log(`trigger failed: ${error}`);
  }
}

async function triggerTen() {
  const started = Date.now();
  let sent = 0;
  for (let index = 1; index <= 10; index += 1) {
    try {
      const { baseUrl, channelToken } = transport();
      const result = await invoke("trigger_test_approval", {
        baseUrl,
        channelToken,
        summary: `Push proof ${index}/10`,
      });
      log(`test approval ${index}/10 HTTP ${result.status}`);
      if (result.status === 201) sent += 1;
    } catch (error) {
      log(`test approval ${index}/10 failed: ${error}`);
    }
  }
  const elapsed = Date.now() - started;
  setText("trigger-state", `Sent ${sent}/10 triggers in ${elapsed} ms`);
}

function nestedExtra(notification) {
  if (!notification) return {};
  const extra = notification.extra;
  if (!extra) return {};
  if (typeof extra === "string") {
    try {
      return JSON.parse(extra);
    } catch (error) {
      return {};
    }
  }
  return extra;
}

async function decideFromAction(payload) {
  const actionId = payload && payload.actionId;
  const extra = nestedExtra(payload && payload.notification);
  const approvalId = extra.approval_id || "";
  log(`action event: actionId=${actionId} approval=${approvalId || "missing"}`);
  if (!actionId || !approvalId) {
    log("action event ignored: missing actionId or approval_id");
    return;
  }
  try {
    const { baseUrl, channelToken } = transport();
    const result = await invoke("decide", {
      baseUrl,
      channelToken,
      approvalId,
      decision: actionId,
    });
    log(`decision HTTP ${result.status}: ${JSON.stringify(result.body)}`);
  } catch (error) {
    log(`decision failed: ${error}`);
  }
}

async function handlePushMessage(payload) {
  const push = payload && payload.payload ? payload.payload : payload;
  const data = (push && push.data) || {};
  log(`push-message kind=${data.kind || "unknown"} approval=${data.approval_id || "missing"}`);
  if (data.kind !== "hutch_approval" || !data.approval_id) return;
  const title = (push && push.title) || `Hutch: ${data.bot_id || "proof"} needs approval`;
  const body = (push && push.body) || `${data.action_class || "action"}: ${data.summary || ""}`;
  try {
    await invoke("show_approval_notification", {
      title,
      body,
      approvalId: data.approval_id,
      actionClass: data.action_class || "",
      summary: data.summary || "",
      expiresAt: data.expires_at || "",
    });
    log(`local action notification posted for ${data.approval_id}`);
  } catch (error) {
    log(`local notification failed: ${error}`);
  }
}

function addListener(event, handler) {
  if (!core || !core.addPluginListener) return;
  core
    .addPluginListener("notifications", event, (payload) => {
      Promise.resolve(handler(payload)).catch((error) => log(`${event} handler failed: ${error}`));
    })
    .then(() => log(`listening for ${event}`))
    .catch((error) => log(`cannot listen for ${event}: ${error}`));
}

function wire() {
  document.getElementById("enable-notifications").addEventListener("click", enableNotifications);
  document.getElementById("register-device").addEventListener("click", registerWithDaemon);
  document.getElementById("check-state").addEventListener("click", refreshState);
  document.getElementById("trigger-one").addEventListener("click", triggerOne);
  document.getElementById("trigger-ten").addEventListener("click", triggerTen);
  addListener("push-message", handlePushMessage);
  addListener("push-token", (payload) => log("push-token rotated (token not displayed)"));
  addListener("push-error", (payload) => log(`push-error: ${JSON.stringify(payload)}`));
  addListener("actionPerformed", decideFromAction);
  refreshState();
}

window.addEventListener("DOMContentLoaded", wire);
