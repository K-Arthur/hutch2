import { detailTest, engineTest, receiptsTest, replayTest, runViewTest } from "./selftest-run.js";
import {
  presenceFailedTest,
  presenceFreshTest,
  presenceTest,
} from "./selftest-presence.js";
import { spendCapTest, spendTest, spendUnavailableTest } from "./selftest-spend.js";
import { approvalsRegretTest, approvalsTest } from "./selftest-approvals.js";
import { onboardingLocalTest, onboardingSkipTest, onboardingTest } from "./selftest-onboarding.js";
import {
  settingsCleanTest,
  settingsDeleteTest,
  settingsKeysTest,
  settingsTest,
} from "./selftest-settings.js";
import { channelsTest } from "./selftest-channels.js";
import {
  invalidKeyTest,
  onboardingLocalConnectTest,
  retryConnectTest,
  subscriptionsTest,
} from "./selftest-connection.js";
import { tasksTest, deliverableExportTest } from "./selftest-tasks.js";
import { invokeConcurrencyTest, renderCountsTest, shellAssetsTest } from "./selftest-perf.js";
import { briefDaemonDownTest, briefNotReadyTest, briefTest } from "./selftest-brief.js";
import { relayTest } from "./selftest-relay.js";
import {
  privateChatTest,
  privateReloadSourceTest,
  privateReloadTest,
  privateUnavailableTest,
} from "./selftest-private.js";
import { previewTest } from "./selftest-preview.js";
import { voiceErrorTest, voiceTest } from "./selftest-voice.js";
import { screenReaderTest } from "./selftest-screen-reader.js";
import { abcTest } from "./selftest-abc.js";

const DELAY = 50;

function wait(ms) {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

async function waitFor(check, timeout = 8000) {
  const start = Date.now();
  while (Date.now() - start < timeout) {
    const value = check();
    if (value) return value;
    await wait(DELAY);
  }
  throw new Error("Timed out waiting for the screen.");
}

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

async function goto(hash) {
  window.location.hash = hash;
  await wait(120);
}

function hrefOf(node) {
  return node?.getAttribute("href") || "";
}

async function jobChat(api, ctx, steps) {
  await waitFor(() => document.querySelector('.chat-view[data-chat-id="main"]'));
  steps.push("main chat rendered");
  const sent = await api.sendMessage("main", "Summarize what changed in my workspace today and draft a short reply.");
  const id = sent?.chat_id || "";
  assert(id, "sending from the main chat returned no run id");
  await ctx.refreshAll();
  steps.push(`sent a real run ${id} from the main chat`);
  const expected = `#/chat/${id}`;
  const card = await waitFor(() => document.querySelector(`[data-job-link][data-chat-id="${id}"]`));
  const cards = [...document.querySelectorAll(`[data-job-link][data-chat-id="${id}"]`)];
  assert(cards.length === 1, "exactly one job chat was created");
  assert(card.querySelector("a.row-action")?.getAttribute("href") === expected, "the linking card points at the chat");
  steps.push("chat list row and linking card created once");
  const sidebar = await waitFor(() => document.querySelector(`a.chat-row[data-chat-id="${id}"]`));
  assert(hrefOf(sidebar) === expected, "the chat list row points at the chat");
  const deadline = Date.now() + 60000;
  let detail = null;
  while (Date.now() < deadline) {
    detail = await api.runDetail(id).catch(() => null);
    if (detail?.run?.terminal) break;
    await wait(200);
  }
  assert(detail?.run?.terminal, "the run did not reach a terminal state");
  steps.push(`the run reached ${detail.run.state} in the store`);
  await goto("#/activity?tab=updates");
  const update = await waitFor(() => document.querySelector(`[href="${expected}"]`), 12000);
  assert(update, "Activity updates has no entry for the finished run");
  steps.push("Activity updates lists the finished run");
  await goto("#/assistants/default");
  const assistant = await waitFor(() => document.querySelector(`a.activity-row[href="${expected}"]`), 12000);
  assert(assistant, "the assistant page has no row for the run");
  steps.push("assistant page lists the run");
  const routes = [];
  await goto("#/chat/main");
  const cardAgain = await waitFor(() => document.querySelector(`[data-job-link][data-chat-id="${id}"] a.row-action`));
  cardAgain.click();
  await waitFor(() => document.querySelector(`.chat-view[data-chat-id="${id}"]`));
  routes.push("card");
  await goto("#/chat/main");
  const sidebarAgain = await waitFor(() => document.querySelector(`a.chat-row[data-chat-id="${id}"]`));
  sidebarAgain.click();
  await waitFor(() => document.querySelector(`.chat-view[data-chat-id="${id}"]`));
  routes.push("chat list");
  await goto("#/activity?tab=updates");
  const updateAgain = await waitFor(() => document.querySelector(`[href="${expected}"]`));
  updateAgain.click();
  await waitFor(() => document.querySelector(`.chat-view[data-chat-id="${id}"]`));
  routes.push("Activity updates");
  await goto("#/assistants/default");
  const assistantAgain = await waitFor(() => document.querySelector(`a.activity-row[href="${expected}"]`));
  assistantAgain.click();
  await waitFor(() => document.querySelector(`.chat-view[data-chat-id="${id}"]`));
  routes.push("assistant page");
  assert(window.location.hash === expected, "all four routes land on the same chat");
  steps.push(`all four routes landed: ${routes.join(", ")}`);
  return { chat_id: id, routes, run_state: "terminal" };
}

async function search(api, ctx, steps) {
  await goto("#/search");
  const input = await waitFor(() => document.querySelector("[data-search-input]"));
  const queries = ["invoice", "Private", "chat"];
  for (const query of queries) {
    input.value = query;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await wait(350);
    const results = document.querySelector("[data-search-results]");
    const html = results?.innerHTML || "";
    assert(!html.includes('data-result-id="private"'), `private id leaked for ${query}`);
    assert(!html.includes("Private invoice chat"), `private title leaked for ${query}`);
    assert(
      !document.querySelector('[data-result-id="private"]'),
      `private row rendered for ${query}`,
    );
  }
  steps.push(`private chat absent for ${queries.length} queries`);

  await goto("#/search?q=invoice");
  const result = await waitFor(() => document.querySelector('[data-result-kind="chat"]'));
  for (const kind of ["chat", "assistant", "file", "memory"]) {
    await waitFor(() => document.querySelector(`[data-result-kind="${kind}"]`));
  }
  steps.push("all four result groups rendered for invoice");
  result.click();
  await waitFor(() => document.querySelector(".chat-view"));
  assert(window.location.hash.startsWith("#/chat/"), "a chat result opens its chat");

  await goto("#/search?q=invoice");
  const file = await waitFor(() => document.querySelector('[data-result-kind="file"]'));
  file.click();
  await waitFor(() => document.querySelector(".file-title"));
  assert(window.location.hash.startsWith("#/files/"), "a file result opens its file");
  steps.push("file result opens the file");

  await goto("#/search?q=invoice");
  const assistant = await waitFor(() => document.querySelector('[data-result-kind="assistant"]'));
  assistant.click();
  await waitFor(() => document.querySelector(".assistant-page"));
  assert(window.location.hash.startsWith("#/assistants/"), "an assistant result opens its page");

  await goto("#/search?q=invoice");
  const memory = await waitFor(() => document.querySelector('[data-result-kind="memory"]'));
  memory.click();
  await waitFor(() => document.querySelector(".memory-lines"));
  assert(window.location.hash.startsWith("#/memory/"), "a memory result opens its file");
  steps.push("assistant and memory results open their targets");
  return { private_id: "private" };
}

async function galleryMode(steps) {
  await goto("#/gallery");
  const frame = await waitFor(() => document.querySelector(".gallery-frame"));
  const ready = await waitFor(() => {
    const doc = frame.contentDocument;
    return doc?.querySelector("#app[data-gallery-ready='true']");
  }, 10000);
  assert(ready, "the gallery did not mark itself ready in the shell");
  steps.push("gallery loaded inside the shell iframe");
  return { src: frame.getAttribute("src") };
}

async function themeMode(steps) {
  await goto("#/settings/appearance");
  const light = await waitFor(() => document.querySelector('[data-theme-choice="light"]'));
  light.click();
  await waitFor(() => document.documentElement.dataset.theme === "light");
  const lightBackground = window.getComputedStyle(document.body).backgroundColor;
  const dark = await waitFor(() => document.querySelector('[data-theme-choice="dark"]'));
  dark.click();
  await waitFor(() => document.documentElement.dataset.theme === "dark");
  const darkBackground = window.getComputedStyle(document.body).backgroundColor;
  assert(lightBackground !== darkBackground, "the shell background did not change between modes");
  steps.push(`light ${lightBackground} vs dark ${darkBackground}`);
  document.querySelector('[data-theme-choice="system"]')?.click();
  return { light: lightBackground, dark: darkBackground };
}

async function daemon(mode, steps) {
  const expected = mode.expect_daemon_state || "disconnected";
  const badge = await waitFor(() => document.querySelector("[data-engine-badge]"));
  await waitFor(() => badge.dataset.daemonState === expected, 10000);
  const word = badge.querySelector("[data-engine-word]")?.textContent || "";
  assert(word.length > 0, "the engine word is empty");
  steps.push(`engine badge shows ${expected} (${word})`);
  const down = ["connecting", "disconnected", "error", "stopped", "crashed", "unreachable"];
  if (down.includes(expected)) {
    await waitFor(() => document.querySelector("[data-engine-panel]"), 6000);
    const composer = document.querySelector("hutch-composer");
    assert(composer?.hasAttribute("disabled"), "the composer is not disabled while the daemon is down");
    steps.push("daemon state panel rendered and the composer is disabled");
    const connection = document.querySelector("[data-connection-banner]")?.dataset.connection || "";
    if (expected === "disconnected" || expected === "error") {
      assert(connection === expected, `connection banner shows ${connection || "nothing"}`);
      assert(document.querySelector('[data-action="daemon-retry"]'), "no Retry connection control");
      steps.push(`connection banner shows ${expected} with Retry`);
    }
  } else {
    assert(!document.querySelector("[data-connection-banner]"), "connected state still rendered a connection banner");
    steps.push("connected state hides the connection banner");
  }
  return { state: expected, word, connection: expected };
}

export async function runSelftest(mode, ctx) {
  const steps = [];
  let passed = false;
  let details = {};
  try {
    if (mode.name === "job-chat") details = await jobChat(ctx.api, ctx, steps);
    else if (mode.name === "invoke-concurrency") details = await invokeConcurrencyTest(ctx.api, steps);
    else if (mode.name === "shell-assets") details = await shellAssetsTest(ctx.api, steps);
    else if (mode.name === "render-counts") details = await renderCountsTest(ctx.api, steps);
    else if (mode.name === "search") details = await search(ctx.api, ctx, steps);
    else if (mode.name === "gallery") details = await galleryMode(steps);
    else if (mode.name === "theme") details = await themeMode(steps);
    else if (mode.name === "daemon") details = await daemon(mode, steps);
    else if (mode.name === "run-view") details = await runViewTest(ctx.api, steps);
    else if (mode.name === "engine") details = await engineTest(ctx.api, steps);
    else if (mode.name === "receipts") details = await receiptsTest(ctx.api, steps);
    else if (mode.name === "replay") details = await replayTest(ctx.api, steps);
    else if (mode.name === "run-detail") details = await detailTest(ctx.api, steps);
    else if (mode.name === "spend") details = await spendTest(ctx.api, ctx, steps);
    else if (mode.name === "spend-unavailable") details = await spendUnavailableTest(ctx.api, ctx, steps);
    else if (mode.name === "spend-cap") details = await spendCapTest(ctx.api, ctx, steps);
    else if (mode.name === "presence") details = await presenceTest(ctx.api, steps);
    else if (mode.name === "presence-failed") details = await presenceFailedTest(ctx.api, steps);
    else if (mode.name === "presence-fresh") details = await presenceFreshTest(ctx.api, steps);
    else if (mode.name === "approvals") details = await approvalsTest(ctx.api, ctx, steps);
    else if (mode.name === "approvals-regret") details = await approvalsRegretTest(ctx.api, ctx, steps);
    else if (mode.name === "onboarding") details = await onboardingTest(ctx.api, ctx, steps);
    else if (mode.name === "onboarding-skip") details = await onboardingSkipTest(ctx.api, ctx, steps);
    else if (mode.name === "onboarding-local") details = await onboardingLocalTest(ctx.api, ctx, steps);
    else if (mode.name === "onboarding-local-connect") details = await onboardingLocalConnectTest(ctx.api, ctx, steps);
    else if (mode.name === "subscriptions") details = await subscriptionsTest(ctx.api, ctx, steps);
    else if (mode.name === "retry-connect") details = await retryConnectTest(ctx.api, ctx, steps);
    else if (mode.name === "invalid-key") details = await invalidKeyTest(ctx.api, ctx, steps);
    else if (mode.name === "settings") details = await settingsTest(ctx.api, ctx, steps);
    else if (mode.name === "settings-delete") details = await settingsDeleteTest(ctx.api, ctx, steps);
    else if (mode.name === "settings-clean") details = await settingsCleanTest(ctx.api, ctx, steps);
    else if (mode.name === "settings-keys") details = await settingsKeysTest(ctx.api, ctx, steps);
    else if (mode.name === "relay") details = await relayTest(ctx.api, ctx, steps);
    else if (mode.name === "channels") details = await channelsTest(ctx.api, ctx, steps);
    else if (mode.name === "tasks") details = await tasksTest(ctx.api, ctx, steps);
    else if (mode.name === "deliverable-export") details = await deliverableExportTest(ctx.api, ctx, steps);
    else if (mode.name === "brief") details = await briefTest(ctx.api, steps);
    else if (mode.name === "brief-not-ready") details = await briefNotReadyTest(ctx.api, steps);
    else if (mode.name === "brief-daemon-down") details = await briefDaemonDownTest(ctx.api, mode, steps);
    else if (mode.name === "private-chat") details = await privateChatTest(ctx.api, ctx, steps);
    else if (mode.name === "private-reload-source") details = await privateReloadSourceTest(ctx.api, ctx, steps);
    else if (mode.name === "private-reload") details = await privateReloadTest(ctx.api, ctx, steps);
    else if (mode.name === "private-unavailable") details = await privateUnavailableTest(ctx.api, ctx, steps);
    else if (mode.name === "html-preview") details = await previewTest(ctx.api, ctx, steps);
    else if (mode.name === "voice") details = await voiceTest(ctx.api, ctx, steps);
    else if (mode.name === "voice-error") details = await voiceErrorTest(ctx.api, ctx, steps);
    else if (mode.name === "abc") details = await abcTest(ctx.api, ctx, steps);
    else if (mode.name === "screen-reader") details = await screenReaderTest(ctx.api, ctx, mode, steps);
    else throw new Error(`Unknown selftest ${mode.name}`);
    passed = true;
  } catch (error) {
    steps.push(`failed: ${error?.message || String(error)}`);
    details = { error: error.message, hash: window.location.hash };
  }
  try {
    await ctx.api.report({ name: mode.name, passed, steps, details });
  } catch (error) {
    document.title = `selftest failed: ${error.message}`;
    console.error(error);
  }
}
