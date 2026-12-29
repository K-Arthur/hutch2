import test from "node:test";
import assert from "node:assert/strict";
import {
  actionLine,
  computerSummary,
  keyPayload,
  pointInFrame,
  renderComputerBanner,
  renderComputerPanel,
  statusOf,
} from "../src/shell/views/computer-panel.js";
import { renderChat } from "../src/shell/views/chat.js";
import { abcClient } from "../src/shell/abc-api.js";

const session = { bot_id: "research", run_id: "run-1", state: "agent_controlled", busy: false, url: "https://shop.example.com/" };

test("the live panel shows the browser, its state and its controls (Figma AH01)", () => {
  const html = renderComputerPanel({ session, agentName: "Research", action: "Clicked Search", actions: 6 });
  assert.match(html, /data-computer-panel data-agent-id="research" data-state="agent_controlled"/);
  assert.match(html, /Research’s browser/);
  assert.match(html, /data-tone="quiet"><\/span>Open/);
  assert.match(html, /shop\.example\.com/);
  assert.match(html, /Clicked Search/);
  assert.match(html, /Level 0 · Hutch browser · 6 actions · this run/);
  assert.match(html, /data-computer-control="stop"/);
  assert.match(html, /data-computer-control="takeover"/);
  assert.match(html, /Reading and searching go ahead/);
  assert.match(renderComputerPanel({ session: { ...session, busy: true }, agentName: "Research" }), /data-tone="ok"><\/span>Working/);
});

test("take over replaces the controls and shows the banner (Figma AH04)", () => {
  const controlled = { ...session, state: "take_over" };
  const panel = renderComputerPanel({ session: controlled, agentName: "Research" });
  assert.match(panel, /data-state="take_over"/);
  assert.match(panel, /data-tone="warn"><\/span>You have control/);
  assert.match(panel, /data-computer-control="handback"/);
  assert.match(panel, /Research waits until you hand back/);
  assert.match(panel, /role="group"/);
  assert.match(panel, /data-computer-control="stop"/);
  assert.ok(!panel.includes('data-computer-control="takeover"'));
  const banner = renderComputerBanner(controlled, "Research");
  assert.match(banner, /You have control of Research’s browser/);
  assert.match(banner, /The live view in the panel is yours/);
  assert.match(banner, /No screenshots, keystrokes or page text are kept or sent to the model/);
  assert.equal(renderComputerBanner(session, "Research"), "");
  assert.equal(statusOf("paused").word, "Paused");
});

test("the chat screen carries the panel slot and the banner slot", () => {
  const data = {
    chat: {
      summary: { id: "job-1", title: "Oak desk stock", kind: "job", assistant_id: "research", assistant_name: "Research", resident: "ghost bell", state: "ready" },
      messages: [],
      assistant: { id: "research", name: "Research", resident: "ghost bell" },
      needs_you: [],
      status_line: "",
      task: null,
    },
    chats: [],
    daemon: { state: "running", detail: "" },
    approvals: { available: true, cards: [], settings: {}, regret: null },
    computer: { session: { ...session, state: "take_over" }, agentName: "Research" },
  };
  const html = renderChat(data);
  assert.match(html, /data-computer-banner-slot[\s\S]*You have control of Research’s browser/);
  assert.match(html, /data-computer-slot[\s\S]*data-computer-panel/);
  assert.match(html, /data-computer-control="handback"/);
});

test("records drive the session state, action and count", () => {
  const summary = computerSummary([
    { source: "hutch:computer", reason: "computer.session.state", raw: { bot_id: "research", state: "take_over", url: "https://shop.example.com/cart", run_id: "run-1" } },
    { type: "tool.proposed", payload: { tool_name: "hutch.computer_open", raw_input: { card: { summary: "open the page" } } } },
    { type: "tool.proposed", payload: { tool_name: "hutch.computer_click", raw_input: { card: { summary: "click button \"Search\"" } } } },
    { type: "tool.proposed", payload: { tool_name: "hutch.other_tool", raw_input: { card: { summary: "ignored" } } } },
  ]);
  assert.deepEqual(summary, {
    state: "take_over",
    url: "https://shop.example.com/cart",
    runId: "run-1",
    botId: "research",
    action: "click button \"Search\"",
    actions: 2,
  });
  assert.equal(actionLine("take_over", "Research", "anything"), "Research waits until you hand back");
});

test("keyboard and pointer mapping stay inside the page viewport", () => {
  assert.deepEqual(keyPayload({ key: "a", code: "KeyA", ctrlKey: false, metaKey: false }, "keyDown"), {
    type: "input_insert_text",
    text: "a",
  });
  assert.deepEqual(keyPayload({ key: "Enter", code: "Enter", shiftKey: true }, "keyDown"), {
    type: "input_keyboard",
    eventType: "keyDown",
    key: "Enter",
    code: "Enter",
    text: "\r",
    modifiers: 8,
  });
  assert.equal(keyPayload({ key: "Enter", code: "Enter" }, "keyUp").text, undefined);
  assert.equal(keyPayload({ key: "a", code: "KeyA", ctrlKey: true }, "keyDown").type, "input_keyboard");
  const point = pointInFrame({ left: 10, top: 20, width: 200, height: 100 }, { deviceWidth: 800, deviceHeight: 400 }, 110, 70);
  assert.deepEqual(point, { x: 400, y: 200 });
  assert.deepEqual(pointInFrame({ left: 0, top: 0, width: 100, height: 100 }, {}, -20, 500), { x: 0, y: 100 });
  assert.equal(pointInFrame({ left: 0, top: 0, width: 0, height: 0 }, {}, 1, 1), null);
});

test("the panel escapes names, URLs and actions", () => {
  const nasty = "<img src=x>";
  const html = renderComputerPanel({
    session: { ...session, bot_id: nasty, url: nasty },
    agentName: nasty,
    action: nasty,
  });
  assert.ok(!html.includes("<img src=x>"), html);
  assert.match(renderComputerBanner({ ...session, state: "take_over" }, nasty), /&lt;img src=x&gt;/);
});

test("the desktop client sends the session control and input routes", async () => {
  const calls = [];
  const client = abcClient({ abcRequest: async (...args) => { calls.push(args); return {}; } });
  await client.computerTakeover("research");
  await client.computerHandback("research");
  await client.computerInput("research", { type: "input_insert_text", text: "hi" });
  assert.deepEqual(calls.map((call) => [call[0], call[1]]), [
    ["POST", "/v1/computer/sessions/research/takeover"],
    ["POST", "/v1/computer/sessions/research/handback"],
    ["POST", "/v1/computer/sessions/research/input"],
  ]);
});
