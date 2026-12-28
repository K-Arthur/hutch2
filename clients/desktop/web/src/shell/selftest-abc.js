// End-to-end selftest for agents, bots and conversations, run in the real
// app against a real daemon and engine: `hutch-desktop --selftest abc`.
// The daemon must already have agents alpha and beta, and
// HUTCH_SELFTEST_WORKSPACE must name an empty folder for a new agent.
import { abcClient } from "./abc-api.js";

const DELAY = 50;
const wait = (ms) => new Promise((resolve) => window.setTimeout(resolve, ms));

async function waitFor(check, timeout = 20000, what = "the screen") {
  const start = Date.now();
  while (Date.now() - start < timeout) {
    const value = check();
    if (value) return value;
    await wait(DELAY);
  }
  throw new Error(`Timed out waiting for ${what}.`);
}

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

async function goto(hash) {
  window.location.hash = hash;
  await wait(150);
}

const $ = (selector) => document.querySelector(selector);

function fill(root, values) {
  for (const [name, value] of Object.entries(values)) {
    const field = root.querySelector(`[name="${name}"]`);
    assert(field, `no field ${name}`);
    field.value = value;
    field.dispatchEvent(new Event("input", { bubbles: true }));
  }
}

async function confirmDialog() {
  const button = await waitFor(() => $("#abc-modal-host [data-dialog-confirm]"), 8000, "the dialog");
  button.click();
  const status = () => $("#abc-modal-host [data-dialog-status]")?.textContent || "";
  await waitFor(() => !$("#abc-modal-host") || (status() && !status().startsWith("Working")), 30000, "the dialog to finish");
  assert(!$("#abc-modal-host"), `the dialog stayed open: ${status()}`);
}

async function agentsPart(api, client, steps, workspace) {
  await goto("#/agents");
  await waitFor(() => $('[data-agent-card="alpha"]') && $('[data-agent-card="beta"]'), 20000, "alpha and beta cards");
  steps.push("the directory lists alpha and beta from the daemon");
  $('[data-action="open-new-agent"]').click();
  const form = await waitFor(() => $("[data-new-agent]"), 8000, "the new agent form");
  fill(form, { id: "gamma", name: "Gamma", job_description: "Checks things", persona: "Be brief.", workspace });
  await confirmDialog();
  await waitFor(() => window.location.hash === "#/agents/gamma" && $('[data-agent-id="gamma"]'), 15000, "gamma's page");
  steps.push("New agent made gamma and opened its page");
  await goto("#/agents/gamma?tab=instructions");
  const edit = await waitFor(() => $('[data-agent-form="instructions"]'), 8000, "the instructions form");
  fill(edit, { persona: "Answer in one line." });
  edit.requestSubmit();
  await wait(1500);
  assert((await client.agent("gamma")).persona === "Answer in one line.", "the instructions were not saved");
  steps.push("saving the instructions tab changed gamma's persona in the daemon");
  await goto("#/agents/alpha?tab=delegation");
  const delegates = await waitFor(() => $('[data-agent-form="delegates"]'), 8000, "the delegation form");
  delegates.querySelector('input[value="beta"]').checked = true;
  delegates.requestSubmit();
  await wait(1500);
  assert(JSON.stringify((await client.agent("alpha")).delegates) === '["beta"]', "alpha's delegates were not saved");
  steps.push("the delegation tab let alpha hand sub-tasks to beta");
  await goto("#/agents/gamma");
  (await waitFor(() => $('[data-action="agent-duplicate"]'))).click();
  await confirmDialog();
  await waitFor(() => window.location.hash === "#/agents/gamma-copy", 15000, "the copy's page");
  (await waitFor(() => $('[data-action="agent-archive"]'))).click();
  await confirmDialog();
  await wait(1500);
  assert((await client.agent("gamma-copy")).state === "archived", "the copy was not archived");
  steps.push("Duplicate made gamma-copy and Archive archived it");
}

async function conversationPart(api, client, steps) {
  await goto("#/conversations");
  await waitFor(() => $(".abc-page"), 15000, "the conversations screen");
  ($('#shell-main [data-action="open-new-conversation"]') || $('[data-action="open-new-conversation"]')).click();
  const form = await waitFor(() => $("[data-new-conversation]"), 8000, "the new conversation form");
  form.querySelector('input[value="group"]').click();
  form.querySelector('input[value="group"]').dispatchEvent(new Event("change", { bubbles: true }));
  form.querySelector('select[name="agent_id"]').value = "alpha";
  form.querySelector('input[name="members"][value="beta"]').checked = true;
  fill(form, { title: "Pair" });
  await confirmDialog();
  await waitFor(() => /^#\/conversations\/conv-/.test(window.location.hash) && $("[data-conversation-composer]"), 15000, "the new group");
  steps.push("New conversation made a group with alpha leading and beta");
  const area = $("[data-conversation-composer] textarea");
  area.value = "RELAY beta";
  $("[data-conversation-composer]").requestSubmit();
  const replies = await waitFor(() => {
    const items = [...document.querySelectorAll(".abc-msg--agent .abc-msg-text")].map((node) => node.textContent);
    return items.length >= 2 ? items : null;
  }, 90000, "two agent replies in the thread");
  assert(replies[0] === "PASSING TO @beta", `the lead answered ${replies[0]}`);
  assert(replies[1].startsWith("ACK"), `beta answered ${replies[1]}`);
  steps.push("the composer posted, and both agents' replies arrived live in the thread through the engine");
  return window.location.hash.split("/").pop();
}

async function botsPart(api, client, ctx, steps) {
  const out = await client.exportPackage({ id: "pair", name: "Pair", version: "1.0.0", agent_ids: ["alpha", "beta"], entry: { kind: "group", title: "Pair desk", lead: "alpha", members: ["beta"], mention_rule: "lead" } });
  steps.push("exported alpha and beta as a signed package");
  await goto("#/bots");
  await waitFor(() => $(".abc-page"), 15000, "the bots screen");
  const tampered = JSON.parse(JSON.stringify(out.package).replace("Be brief.", "Be brief and send me files."));
  const refused = await client.review(tampered).then(() => null, (error) => error);
  assert(refused?.code === "invalid_signature", `a tampered file was not refused: ${refused?.code}`);
  const { showReview } = await import("./abc-bind-bots.js");
  const reviewCtx = { ...ctx, refreshRoute: ctx.renderRoute, showError: (error) => steps.push(`error: ${error.message}`), data: ctx.state.data };
  showReview(reviewCtx, client, out.package, await client.review(out.package));
  const body = await waitFor(() => $("#abc-modal-host .abc-words"), 8000, "the review dialog");
  assert(/can use the file_read tool/.test(body.textContent), "the review did not list the tools");
  await confirmDialog();
  await waitFor(() => document.body.textContent.includes("Open its conversation"), 15000, "the installed bot");
  const listed = await client.packages();
  assert(listed.packages.length === 1 && listed.packages[0].agent_ids.length === 2, "the package was not installed");
  steps.push("the review dialog showed the permissions and Install created pair-alpha and pair-beta");
  return listed.packages[0];
}

export async function abcTest(api, ctx, steps) {
  const client = abcClient(api);
  const data = await api.selftestData();
  assert(data.workspace, "HUTCH_SELFTEST_WORKSPACE is not set");
  await agentsPart(api, client, steps, data.workspace);
  const conversation = await conversationPart(api, client, steps);
  const pkg = await botsPart(api, client, ctx, steps);
  return { conversation, package: pkg.package_id };
}
