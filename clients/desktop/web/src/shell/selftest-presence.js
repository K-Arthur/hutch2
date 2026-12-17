const BOT = "default";
const SURFACES = ["roster", "assistant-page", "chat-list"];
const DELAY = 50;
const APPROVAL_PROMPT =
  "This is an automated presence test. Make exactly two shell tool calls in order. First call the shell tool to run exactly `echo parked.txt`. Wait for it to finish. Then call the shell tool to run exactly `sleep 2`. Do not use any other tool. After both calls finish, reply DONE.";
const LONG_PROMPT =
  "Write a six-hundred-word essay about the history of lighthouse lamps. Take your time and keep writing until the essay is complete.";

const MAP = {
  idle: { label: "Idle", avatar: "idle", badge: "idle" },
  working: { label: "Working", avatar: "working", badge: "working" },
  waiting: { label: "Waiting on you", avatar: "waiting", badge: "waiting" },
  done: { label: "Done", avatar: "asleep", badge: "finished" },
  failed: { label: "Failed", avatar: "blocked", badge: "blocked" },
};

function wait(ms) {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

async function waitFor(check, timeout = 12000) {
  const start = Date.now();
  while (Date.now() - start < timeout) {
    const value = check();
    if (value) return value;
    await wait(DELAY);
  }
  throw new Error("Timed out waiting for the presence surfaces.");
}

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

function readSurface(surface, bot) {
  const node = document.querySelector(
    `[data-presence-surface="${surface}"][data-presence-bot="${bot}"]`,
  );
  if (!node) return null;
  const avatar =
    node.querySelector("hutch-avatar[data-presence-avatar]") || node.querySelector("hutch-avatar");
  const badge = node.querySelector("hutch-badge[data-presence-badge]");
  const mark = node.querySelector("[data-presence-mark]");
  return {
    surface,
    state: node.dataset.presence || "",
    avatar_state: avatar?.getAttribute("state") || "",
    avatar_label: avatar?.getAttribute("state-label") || "",
    avatar_name:
      avatar?.shadowRoot?.querySelector("[role='img']")?.getAttribute("aria-label") || "",
    badge: badge?.getAttribute("label") || "",
    badge_state: badge?.getAttribute("state") || "",
    mark: mark?.getAttribute("data-state") || "",
  };
}

function matches(row, expected) {
  const meta = MAP[expected];
  if (!meta || !row) return false;
  if (row.state !== expected) return false;
  if (row.avatar_state !== meta.avatar || row.avatar_label !== meta.label) return false;
  if (!row.avatar_name.includes(meta.label)) return false;
  if (row.surface !== "chat-list" && row.badge !== meta.label) return false;
  return true;
}

async function waitSurfaces(bot, expected, steps, timeout = 20000) {
  const rows = await waitFor(() => {
    const values = SURFACES.map((surface) => readSurface(surface, bot));
    return values.every((row) => matches(row, expected)) ? values : null;
  }, timeout);
  steps.push(
    `${expected}: roster, assistant page and sidebar chat list agree (${rows
      .map((row) => `${row.surface} avatar=${row.avatar_state}`)
      .join(", ")})`,
  );
  return rows;
}

async function assistantsScreen() {
  if (window.location.hash !== "#/assistants") {
    window.location.hash = "#/assistants";
  }
  await waitFor(
    () =>
      SURFACES.every((surface) =>
        document.querySelector(`[data-presence-surface="${surface}"][data-presence-bot="${BOT}"]`),
      ),
    15000,
  );
}

function watchSurfaces(bot) {
  const sequence = [];
  let last = "";
  const sample = () => {
    const rows = SURFACES.map((surface) => readSurface(surface, bot));
    if (rows.some((row) => !row)) return;
    const states = rows.map((row) => row.state);
    if (!states.every((state) => state && state === states[0])) return;
    if (states[0] === last) return;
    last = states[0];
    sequence.push(last);
  };
  const observer = new MutationObserver(sample);
  observer.observe(document.body, {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: ["data-presence", "state", "state-label"],
  });
  sample();
  return {
    sequence,
    stop() {
      sample();
      observer.disconnect();
    },
  };
}

function compact(rows) {
  return rows.map((row) => ({
    surface: row.surface,
    state: row.state,
    avatar_state: row.avatar_state,
    avatar_label: row.avatar_label,
    avatar_name: row.avatar_name,
    badge: row.badge,
    mark: row.mark,
  }));
}

async function storeState(api, runId) {
  const detail = await api.runDetail(runId);
  return detail.run;
}

export async function presenceTest(api, steps) {
  await assistantsScreen();
  const idle = await waitSurfaces(BOT, "idle", steps, 15000);
  const watch = watchSurfaces(BOT);
  const run = await api.createRun(BOT, APPROVAL_PROMPT);
  steps.push(`started real run ${run.id} with the approval prompt`);
  const working = await waitSurfaces(BOT, "working", steps, 30000);
  const waiting = await waitSurfaces(BOT, "waiting", steps, 90000);
  const pending = window.hutch.presence.forBot(BOT);
  assert(pending.approvalId, "the pending approval is missing from the presence snapshot");
  steps.push(`run ${run.id} parked on pending approval ${pending.approvalId}`);
  const decided = await api.decideApproval(pending.approvalId, "approve_once");
  assert(decided?.state === "approved", `the decision returned ${decided?.state}`);
  steps.push(`decided approval ${pending.approvalId} approve_once through the channel`);
  const resumed = await waitSurfaces(BOT, "working", steps, 30000);
  const done = await waitSurfaces(BOT, "done", steps, 180000);
  const stored = await storeState(api, run.id);
  assert(stored.state === "completed", `the store says ${stored.state}, not completed`);
  assert(stored.terminal === true, "the completed run is not terminal in the store");
  watch.stop();
  const sequence = watch.sequence.join(",");
  assert(
    sequence === "idle,working,waiting,working,done",
    `the rendered sequence was ${sequence || "(empty)"}`,
  );
  steps.push(`rendered transition sequence: ${sequence}`);
  return {
    run_id: run.id,
    approval_id: pending.approvalId,
    sequence: watch.sequence,
    store_state: stored.state,
    snapshots: {
      idle: compact(idle),
      working: compact(working),
      waiting: compact(waiting),
      resumed: compact(resumed),
      done: compact(done),
    },
  };
}

export async function presenceFailedTest(api, steps) {
  await assistantsScreen();
  const fresh = await waitSurfaces(BOT, "done", steps, 15000);
  steps.push("fresh open first paint showed done before the second run");
  const watch = watchSurfaces(BOT);
  const run = await api.createRun(BOT, LONG_PROMPT);
  steps.push(`started real run ${run.id} that the harness will interrupt`);
  const working = await waitSurfaces(BOT, "working", steps, 30000);
  const failed = await waitSurfaces(BOT, "failed", steps, 120000);
  const stored = await storeState(api, run.id);
  assert(
    stored.state === "interrupted" || stored.state === "failed",
    `the store says ${stored.state}, not interrupted or failed`,
  );
  assert(stored.terminal === true, "the failed run is not terminal in the store");
  watch.stop();
  const sequence = watch.sequence.join(",");
  assert(
    sequence === "done,working,failed",
    `the rendered sequence was ${sequence || "(empty)"}`,
  );
  steps.push(`rendered transition sequence: ${sequence}`);
  return {
    run_id: run.id,
    sequence: watch.sequence,
    store_state: stored.state,
    snapshots: {
      fresh: compact(fresh),
      working: compact(working),
      failed: compact(failed),
    },
  };
}

export async function presenceFreshTest(api, steps) {
  const data = await api.selftestData();
  const expected = data?.presence_state || "failed";
  assert(MAP[expected], `unknown expected presence state ${expected}`);
  await assistantsScreen();
  const rows = await waitSurfaces(BOT, expected, steps, 10000);
  const snapshot = window.hutch.presence.snapshot();
  const latest = (snapshot.runs || []).find((run) => run.bot_id === BOT);
  const state = latest?.state || "none";
  if (expected === "done") {
    assert(state === "completed", `the stored latest run is ${state}, not completed`);
  } else if (expected === "failed") {
    assert(
      state === "interrupted" || state === "failed",
      `the stored latest run is ${state}, not interrupted or failed`,
    );
  }
  steps.push(`fresh open first paint read ${expected} from the store (latest run ${state})`);
  return {
    expected,
    store_state: state,
    snapshots: compact(rows),
  };
}
