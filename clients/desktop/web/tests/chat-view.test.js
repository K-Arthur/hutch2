import test from "node:test";
import assert from "node:assert/strict";
import { renderChat } from "../src/shell/views/chat.js";

function chatData(kind = "main") {
  return {
    chat: {
      summary: {
        id: kind === "main" ? "main" : "job-1",
        title: kind === "main" ? "Hutch" : "Compare desks",
        kind,
        assistant_id: "default",
        assistant_name: "Hutch",
        resident: "capsule",
        state: "ready",
      },
      messages: [{ kind: "assistant", text: "Hello", time: "09:00" }],
      assistant: { id: "default", name: "Hutch", resident: "capsule" },
      needs_you:
        kind === "main"
          ? [
              {
                id: "ap-1",
                approval_id: "ap-1",
                title: "Send your reply to Dana",
                subtitle: "send · waiting for your review",
                chat_id: "run-1",
                href: "#/approvals?approval=ap-1",
              },
            ]
          : [],
      status_line: kind === "main" ? "4 recorded runs" : "",
      task: null,
    },
    chats: [],
    daemon: { state: "running", word: "Engine running", detail: "" },
    approvals: { available: true, cards: [], settings: { batch_low_risk: true }, regret: null },
    brief: null,
    composerUi: { capsView: { available: true, caps: { per_run_usd: 0.5 } } },
  };
}

test("main chat renders real needs-you and status panels from the chat view", () => {
  const html = renderChat(chatData("main"));
  assert.match(html, /data-needs-panel/);
  assert.match(html, /data-needs-id="ap-1"/);
  assert.match(html, /href="#\/approvals\?approval=ap-1"/);
  assert.match(html, /Send your reply to Dana/);
  assert.match(html, /class="status-line"/);
  assert.match(html, /4 recorded runs/);
  assert.equal(html.includes("Dana Okafor"), false);
  assert.equal(html.includes("Lisbon workshop"), false);
});

test("job chat keeps the composer docked and only renders needs-you when backed by data", () => {
  const html = renderChat(chatData("job"));
  assert.match(html, /chat-shell-split/);
  assert.match(html, /class="composer-wrap"/);
  assert.equal(html.includes("data-needs-panel"), false);
  assert.equal(html.includes("status-line"), false);
});
