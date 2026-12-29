import test from "node:test";
import assert from "node:assert/strict";
import { renderQuickStart } from "../src/shell/views/quick-start.js";
import { renderOnboarding } from "../src/shell/views/onboarding.js";
import { READY_MADE_TASKS, renderReadyMadeTasks, welcomeTasks } from "../src/shell/ready-made-tasks.js";
import { quickStartApplies } from "../src/shell/onboarding-model.js";

const starter = { model: "qwen3:4b", name: "Qwen3 4B", reason: "enough_memory", memory_gb: 15 };
const consumerWords = /zeroclaw|daemon|\bmcp\b|provider|reason code/i;

test("anyone not yet connected gets the quick start unless they chose the full setup", () => {
  assert.equal(quickStartApplies({ state: "new", connected: false }, {}), true);
  assert.equal(quickStartApplies({ state: "new", connected: false }, { advanced: true }), false);
  assert.equal(quickStartApplies({ state: "new", connected: true }, {}), false);
  assert.equal(quickStartApplies({ state: "complete", connected: false }, {}), false);
  const html = renderOnboarding({ state: "new", connected: false }, { providers: [] }, { quick: { starter } });
  assert.match(html, /data-quick-start/);
  assert.match(html, /Welcome to Hutch/);
  const full = renderOnboarding({ state: "new", connected: false }, { providers: [] }, { advanced: true });
  assert.doesNotMatch(full, /data-quick-start/);
  assert.match(full, /Set up Hutch/);
});

test("the welcome offers four starting points, the chosen one, and the starter AI with its size", () => {
  const html = renderQuickStart({ phase: "welcome", taskId: "tidy-files", starter, size: { model: "qwen3:4b", size: "2.5 GB" } });
  assert.equal(welcomeTasks().length, 4);
  for (const task of welcomeTasks()) assert.match(html, new RegExp(`data-quick-task="${task.id}"`));
  assert.match(html, /data-quick-task="tidy-files" aria-pressed="true"/);
  assert.match(html, /Start: Tidy my files/);
  assert.match(html, /Qwen3 4B, 2\.5 GB/);
  assert.match(html, /Set things up myself/);
  assert.doesNotMatch(html, consumerWords);
});

test("the welcome waits for the starter choice and says when memory could not be read", () => {
  assert.match(renderQuickStart({ phase: "welcome" }), /data-quick-go disabled/);
  const unknown = renderQuickStart({ phase: "welcome", starter: { ...starter, name: "Qwen3 1.7B", reason: "memory_unknown" } });
  assert.match(unknown, /couldn(&#39;|')t read this computer(&#39;|')s memory/);
});

test("getting ready shows each step's real state and the download progress", () => {
  const html = renderQuickStart({
    phase: "preparing",
    taskId: "plan-week",
    starter,
    workspace: "/home/sam/Hutch",
    download: { status: "downloading", percent: 48, message: "pulling 48%" },
  });
  assert.match(html, /\/home\/sam\/Hutch/);
  assert.match(html, /data-quick-step-state="done"/);
  assert.match(html, /aria-valuenow="48"/);
  assert.match(html, /pulling 48%/);
  assert.match(html, /Choose a different AI/);
  assert.doesNotMatch(html, consumerWords);
});

test("without Ollama the three ways forward are offered, and Groq's terms are stated", () => {
  const html = renderQuickStart({ phase: "need-app" });
  assert.match(html, /data-quick-open="ollama"/);
  assert.match(html, /data-quick-groq/);
  assert.match(html, /data-quick-paid/);
  assert.match(html, /Checking for Ollama every few seconds/);
  const groq = renderQuickStart({ phase: "groq", error: "Hutch couldn't connect to Groq with that key: 401" });
  assert.match(groq, /data-quick-groq-key/);
  assert.match(groq, /type="password"/);
  assert.match(groq, /up to 30 days/);
  assert.match(groq, /role="alert">Hutch couldn(&#39;|')t connect to Groq with that key: 401/);
});

test("every ready-made task is plain, and the ones that change things say they ask first", () => {
  assert.equal(READY_MADE_TASKS.length, 6);
  const html = renderReadyMadeTasks();
  for (const task of READY_MADE_TASKS) {
    assert.match(html, new RegExp(`data-ready-task="${task.id}"`));
    assert.doesNotMatch(`${task.title} ${task.note} ${task.prompt}`, consumerWords);
    assert.ok(["send", "draft", "private"].includes(task.start), task.id);
  }
  for (const id of ["plan-week", "job-search", "tidy-files"]) {
    const task = READY_MADE_TASKS.find((item) => item.id === id);
    assert.match(task.prompt, /until I say yes|Don't create, change or delete/, id);
  }
});
