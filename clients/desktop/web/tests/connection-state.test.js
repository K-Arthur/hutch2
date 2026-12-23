import test from "node:test";
import assert from "node:assert/strict";
import { connectionBanner } from "../src/shell/setup-banner.js";
import { renderChat } from "../src/shell/views/chat.js";
import { renderSubscriptions } from "../src/shell/settings-subscriptions.js";

function chatData(connection, state) {
  return {
    chat: {
      summary: {
        id: "main",
        title: "Hutch",
        kind: "main",
        assistant_id: "default",
        assistant_name: "Hutch",
        resident: "capsule",
        state: "ready",
      },
      messages: [],
      assistant: { id: "default", name: "Hutch", resident: "capsule" },
      needs_you: [],
      status_line: "",
      task: null,
    },
    chats: [],
    daemon: {
      connection,
      state,
      word: connection === "connected" ? "Hutch is running" : "Daemon connection failed",
      detail: "The live daemon service stopped answering: cannot connect. Choose Retry to reconnect.",
      channel: connection === "connected",
    },
    approvals: { available: true, cards: [], settings: { batch_low_risk: true }, regret: null },
    brief: null,
    composerUi: { capsView: { available: false } },
  };
}

test("connection banner is absent only when connected and offers Retry otherwise", () => {
  assert.equal(connectionBanner({ connection: "connected", channel: true }), "");
  const disconnected = connectionBanner({ connection: "disconnected", detail: "not connected" });
  assert.match(disconnected, /data-connection="disconnected"/);
  assert.match(disconnected, /data-action="daemon-retry"/);
  assert.match(disconnected, /Retry connection/);
  const error = connectionBanner({
    connection: "error",
    detail: "the daemon service did not answer",
  });
  assert.match(error, /role="alert"/);
  assert.match(error, /data-connection="error"/);
  assert.match(error, /the daemon service did not answer/);
  const connecting = connectionBanner({ connection: "connecting" });
  assert.match(connecting, /data-connection="connecting"/);
  assert.equal(connecting.includes("daemon-retry"), false);
});

test("an unreachable daemon renders a connection panel and disables the composer", () => {
  const html = renderChat(chatData("error", "error"));
  assert.match(html, /data-connection-panel="error"/);
  assert.match(html, /Daemon connection failed/);
  assert.match(html, /data-action="daemon-retry"/);
  assert.match(html, /<hutch-composer[^>]*disabled/);
  assert.equal(html.includes("stopped deliberately"), false);
});

test("a connected stopped engine keeps the engine restart panel", () => {
  const html = renderChat(chatData("connected", "stopped"));
  assert.equal(html.includes("data-connection-panel"), false);
  assert.match(html, /data-action="engine-restart"/);
  assert.match(html, /The Hutch engine stopped/);
});

test("subscription rows render the ChatGPT sign-in and plan-key states", () => {
  const catalog = {
    subscriptions: [
      {
        id: "chatgpt",
        display_name: "ChatGPT",
        method: "oauth",
        plans: "Eligible ChatGPT plans",
        status: { signed_in: false },
      },
      {
        id: "opencode-go",
        display_name: "OpenCode Go",
        method: "plan_key",
        setup_provider: "opencode-go",
        plans: "OpenCode Go",
        status: { signed_in: true },
      },
    ],
  };
  const html = renderSubscriptions(catalog, [], {});
  assert.match(html, /data-subscription="chatgpt" data-subscription-method="oauth"/);
  assert.match(html, /data-subscription-sign-in="chatgpt"/);
  assert.match(html, /Sign in with ChatGPT/);
  assert.match(html, /data-subscription="opencode-go"[^>]*data-subscription-status="connected"/);
  assert.match(html, /Plan key connected/);
  const pending = renderSubscriptions(catalog, [], {
    subscriptionAttempts: { chatgpt: { status: "pending", expires_at: 1900000000 } },
  });
  assert.match(pending, /data-subscription-cancel-sign-in="chatgpt"/);
  assert.match(pending, /Waiting for the browser callback/);
});
