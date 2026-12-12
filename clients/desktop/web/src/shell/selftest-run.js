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
  throw new Error("Timed out waiting for the run view.");
}

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

function sequence(detail) {
  return [...(detail.events || []), ...(detail.unmapped || [])]
    .sort((left, right) => Number(left.run_seq || 0) - Number(right.run_seq || 0))
    .map((record) => Number(record.run_seq || 0));
}

function badgeState() {
  return document.querySelector("[data-engine-badge]")?.dataset.daemonState || "";
}

function snapshot() {
  return window.hutch?.runView?.snapshot();
}

async function ensureChannel() {
  await waitFor(() => window.hutch?.state?.daemon?.channel === true, 15000);
}

async function ensureRunning(steps) {
  await ensureChannel();
  await waitFor(() => document.querySelector("[data-engine-badge]"));
  if (badgeState() === "running") return;
  const restart = await waitFor(() => document.querySelector('[data-action="engine-restart"]'), 8000);
  restart.click();
  await waitFor(() => badgeState() === "running", 20000);
  steps.push("Restart reached running");
}

function type(composer, text) {
  const area = composer.shadowRoot.querySelector("textarea");
  area.value = text;
  composer.send();
}

async function readyComposer() {
  return waitFor(() => {
    const node = document.querySelector("hutch-composer");
    return node && !node.hasAttribute("disabled") ? node : null;
  }, 20000);
}

export async function runViewTest(api, steps) {
  await waitFor(() => document.querySelector('.chat-view[data-chat-id="main"]'));
  await ensureRunning(steps);
  let composer = await readyComposer();
  type(composer, "Write five short numbered lines about a lamp. Keep each line under twelve words.");
  steps.push("sent a real prompt from the composer");
  const started = await waitFor(() => {
    const view = snapshot();
    return view?.run_id ? view : null;
  }, 15000);
  steps.push(`run started ${started.run_id}`);
  await api.dropRunStream();
  steps.push("dropped the live stream after the run started");
  const sawStreaming = Boolean(document.querySelector('[data-streaming="true"]'));
  steps.push(sawStreaming ? "partial text was visible before the drop" : "the run finished before the first paint");
  const finished = await waitFor(() => {
    const view = snapshot();
    return view?.terminal ? view : null;
  }, 90000);
  const detail = await api.runDetail(finished.run_id);
  const store = sequence(detail);
  const applied = finished.applied.map((record) => record.run_seq);
  assert(
    JSON.stringify(applied) === JSON.stringify(store),
    `the view sequence ${applied} does not match the store ${store}`,
  );
  steps.push(`the view sequence matches the store exactly (${store.length} records)`);
  const cards = [...document.querySelectorAll("hutch-tool-card")].map((card) => ({
    id: card.dataset.toolCallId,
    name: card.dataset.toolName,
  }));
  const joined = (detail.tool_calls || [])
    .slice()
    .sort((left, right) => left.proposed_run_seq - right.proposed_run_seq)
    .map((call) => call.tool_call_id);
  assert(
    JSON.stringify(cards.map((card) => card.id)) === JSON.stringify(joined),
    `the cards ${cards.map((card) => card.id)} do not match the store join ${joined}`,
  );
  steps.push(`${cards.length} tool cards match the store join in order`);
  composer = await readyComposer();

  type(composer, "Write a four-hundred-word story about a lamp that will not turn off.");
  const cancelling = await waitFor(() => {
    const view = snapshot();
    return view?.run_id && view.run_id !== finished.run_id ? view : null;
  }, 15000);
  await wait(400);
  const stop = await waitFor(() => document.querySelector('[data-action="stop-run"]'), 8000);
  stop.click();
  const afterAck = snapshot();
  assert(
    afterAck.terminal === false && afterAck.state !== "finished",
    `the cancel acknowledgement finished the run (${afterAck.state})`,
  );
  steps.push("the cancel acknowledgement did not finish the run");
  const cancelled = await waitFor(() => {
    const view = snapshot();
    return view?.terminal ? view : null;
  }, 60000);
  assert(cancelled.state === "stopped", `the cancelled run ended as ${cancelled.state}`);
  assert(cancelled.systems.includes("turn-cancelled"), "turn-cancelled was not a system event");
  assert(
    !cancelled.tools.some((tool) => tool.name === "turn-cancelled"),
    "turn-cancelled rendered as a tool card",
  );
  steps.push("turn-cancelled rendered as a system event, never a tool card");

  let replay = null;
  const data = await api.selftestData();
  if (data.run_id) {
    replay = await window.hutch.runView.show(data.run_id);
    const replayCards = [...document.querySelectorAll("hutch-tool-card")];
    assert(
      replayCards.length === replay.tools.length,
      `the replay rendered ${replayCards.length} cards for ${replay.tools.length} tool calls`,
    );
    steps.push(`replayed run ${data.run_id} rendered ${replayCards.length} tool cards`);
  }
  return {
    run_id: finished.run_id,
    applied,
    store,
    text: finished.text,
    saw_streaming: sawStreaming,
    tools: cards,
    cancel: {
      run_id: cancelling.run_id,
      state: cancelled.state,
      systems: cancelled.systems,
      tools: cancelled.tools,
    },
    replay: replay ? { run_id: data.run_id, tools: replay.tools } : null,
  };
}

export async function replayTest(api, steps) {
  await waitFor(() => document.querySelector('.chat-view[data-chat-id="main"]'));
  await ensureChannel();
  const data = await api.selftestData();
  assert(data.run_id, "HUTCH_SELFTEST_RUN_ID is required for the replay selftest");
  const view = await window.hutch.runView.show(data.run_id);
  const cards = [...document.querySelectorAll("hutch-tool-card")];
  assert(cards.length > 0, "the replayed run rendered no tool cards");
  assert(
    cards.length === view.tools.length,
    `the replay rendered ${cards.length} cards for ${view.tools.length} tool calls`,
  );
  const names = cards.map((card) => card.dataset.toolName);
  steps.push(`replayed run ${data.run_id} rendered ${cards.length} tool cards in order: ${names.join(", ")}`);
  return {
    run_id: data.run_id,
    state: view.state,
    tools: view.tools,
    systems: view.systems,
    cards: names,
  };
}

export async function engineTest(api, steps) {
  await ensureRunning(steps);
  const stop = await waitFor(() => document.querySelector('[data-action="engine-stop"]'), 8000);
  stop.click();
  await waitFor(() => badgeState() === "stopped", 20000);
  steps.push("Stop through the engine menu reached stopped");
  const restart = await waitFor(() => document.querySelector('[data-action="engine-restart"]'), 8000);
  restart.click();
  await waitFor(() => badgeState() === "running", 20000);
  steps.push("Restart from the stopped screen reached running");
  return { final: badgeState() };
}

export async function detailTest(api, steps) {
  await waitFor(() => document.querySelector('.chat-view[data-chat-id="main"]'));
  await ensureChannel();
  const data = await api.selftestData();
  assert(data.run_id, "HUTCH_SELFTEST_RUN_ID is required for the detail selftest");
  const detail = await api.runDetail(data.run_id);
  const view = await window.hutch.runView.show(data.run_id);
  const node = document.querySelector(`.run-view[data-run-id="${data.run_id}"]`);
  assert(node, "the run view did not render");
  assert(
    node.dataset.runState === view.state,
    `the rendered state ${node.dataset.runState} does not match ${view.state}`,
  );
  const expected = detail.run.state === "interrupted" ? "interrupted" : view.state;
  assert(
    view.state === expected,
    `the view shows ${view.state} for a store state of ${detail.run.state}`,
  );
  steps.push(`run ${data.run_id} rendered as ${view.state} (store ${detail.run.state})`);
  return {
    run_id: data.run_id,
    state: view.state,
    store_state: detail.run.state,
    systems: view.systems,
    text: view.text,
  };
}
