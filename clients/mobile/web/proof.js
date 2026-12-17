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

function setText(id, value) {
  const el = document.getElementById(id);
  if (el) el.textContent = value;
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

async function armBridge() {
  try {
    const { baseUrl, channelToken } = transport();
    const configured = await invoke("configure_bridge", { baseUrl, channelToken });
    log(`bridge armed: ${JSON.stringify(configured)}`);
    const registered = await invoke("register_push");
    log(`FCM registered: length ${registered.token_length}`);
    await refreshState();
  } catch (error) {
    log(`bridge setup failed: ${error}`);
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

async function pairPhone() {
  try {
    const pairingPayload = text("pairing-payload");
    const deviceName = text("device-name") || "Android phone";
    const { channelToken } = transport();
    const result = await invoke("pair_phone", { pairingPayload, deviceName, channelToken });
    const body = result.body || {};
    const id = body.id || "(no device id)";
    setText("pairing-state", `Pairing HTTP ${result.status}: ${id}`);
    log(`pairing HTTP ${result.status}: ${id} paired_at=${body.paired_at || "?"}`);
  } catch (error) {
    setText("pairing-state", `Pairing failed: ${error}`);
    log(`pairing failed: ${error}`);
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

async function showApproval() {
  const approvalId = text("approval-id");
  if (!approvalId) {
    log("enter a parked approval id first");
    return;
  }
  try {
    const result = await invoke("show_approval_notification", {
      title: "Hutch: proof approval",
      body: text("summary") || "Lock-screen action proof",
      approvalId,
      actionClass: "proof",
      summary: text("summary") || "",
      expiresAt: "",
    });
    log(`local action notification: ${JSON.stringify(result)}`);
  } catch (error) {
    log(`local action notification failed: ${error}`);
  }
}

async function refreshAction() {
  try {
    const result = await invoke("last_action_result");
    setText("action-state", result.result || "No action recorded yet.");
  } catch (error) {
    setText("action-state", `Action result unavailable: ${error}`);
  }
}

function wire() {
  document.getElementById("arm-bridge").addEventListener("click", armBridge);
  document.getElementById("register-device").addEventListener("click", registerWithDaemon);
  document.getElementById("pair-phone").addEventListener("click", pairPhone);
  document.getElementById("check-state").addEventListener("click", refreshState);
  document.getElementById("trigger-one").addEventListener("click", triggerOne);
  document.getElementById("trigger-ten").addEventListener("click", triggerTen);
  document.getElementById("show-approval").addEventListener("click", showApproval);
  document.getElementById("check-action").addEventListener("click", refreshAction);
  refreshState();
  refreshAction();
}

window.addEventListener("DOMContentLoaded", wire);
