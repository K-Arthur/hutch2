import { assert, shadowText, wait, waitFor } from "./approvals-selftest-support.js";

export const PRIVATE_PROMPT = "S211_PRIVATE private salary question";
export const PRIVATE_STREAM_ONE = "S211-PRIVATE stream one";
export const PRIVATE_STREAM_TWO = "S211-PRIVATE stream two";
export const PRIVATE_REPLY = "S211-PRIVATE-REPLY";

async function goto(hash) {
  if (window.location.hash !== hash) window.location.hash = hash;
  await wait(160);
}

function textOf(node) {
  return (node?.textContent || "").replace(/\s+/g, " ").trim();
}

function selectValue(selector, value) {
  const select = document.querySelector(selector);
  assert(select, `missing select ${selector}`);
  select.value = value;
  assert(select.value === value, `${selector} has no option ${value}`);
  select.dispatchEvent(new Event("change", { bubbles: true }));
}

function typePrompt(composer, text) {
  const area = composer.shadowRoot.querySelector("textarea");
  area.value = text;
  area.dispatchEvent(new Event("input", { bubbles: true }));
  composer.send();
}

async function marker(api, name, shots, steps) {
  await wait(140);
  const result = await api.selftestMarker(name);
  if (result?.captured) {
    shots.push(name);
    steps.push(`screenshot captured: ${name}`);
  }
}

function frameOk(documentQuery = document) {
  const screen = documentQuery.querySelector("[data-private-screen]");
  const label = screen?.querySelector("[data-private-label]");
  assert(screen, "private screen is mounted");
  assert(label && textOf(label) === "Private, not saved", "the Private, not saved label is missing");
  const style = window.getComputedStyle(screen);
  assert(style.borderTopStyle === "dashed" || style.borderLeftStyle === "dashed", "dashed outline missing");
  const rect = label.getBoundingClientRect();
  assert(rect.width > 0 && rect.height > 0, "label is not visible");
  return screen;
}

async function waitPrivateReady(steps) {
  await waitFor(() => window.hutch?.state?.daemon?.channel === true, 15000);
  await waitFor(() => document.querySelector('.chat-view[data-chat-id="main"]'), 12000);
  const toggle = await waitFor(() => document.querySelector('[data-action="toggle-private-new"]'), 8000);
  assert(toggle.getAttribute("aria-checked") === "false", "Private switch starts off");
  toggle.click();
  await waitFor(
    () => document.querySelector('[data-action="toggle-private-new"]')?.getAttribute("aria-checked") === "true",
    4000,
  );
  steps.push("the Private switch on New chat flipped on");
  document.querySelector("[data-action='new-chat']").click();
  await waitFor(() => window.location.hash === "#/private", 8000);
  await waitFor(() => document.querySelector("[data-private-screen]"), 8000);
  frameOk();
  steps.push("New chat opened the private screen with its dashed outline and label");
}

async function waitNoModelState(api, steps, shots) {
  const error = await waitFor(() => document.querySelector('[data-private-model-error][data-code="private_model_required"]'), 15000);
  const text = textOf(error);
  assert(text.includes("Choose a model first"), `no-model state text: ${text}`);
  assert(text.includes("private_model_required"), "no-model state hides the daemon code");
  const provider = await waitFor(() => document.querySelector("[data-private-provider] option[value='proofcloud']"), 12000);
  assert(provider, "cloud provider option missing");
  assert(document.querySelector("[data-private-provider] option[value='ollama']"), "local provider option missing");
  const composer = document.querySelector("hutch-composer");
  assert(composer.hasAttribute("disabled"), "composer is not disabled without a pinned model");
  const empty = textOf(document.querySelector("[data-private-empty]"));
  assert(empty.includes("reload or reconnect") && empty.includes("nothing to restore"), `empty copy: ${empty}`);
  const refused = await api.privateCreateRun("hutch", "blocked without model", "", "");
  assert(refused?.ok === false && refused?.error?.code === "private_model_required", `direct send: ${JSON.stringify(refused)}`);
  const runs = await api.listRuns();
  assert(!JSON.stringify(runs).includes("blocked without model"), "a direct send created a saved run");
  steps.push("private_model_required blocked sending and offered the picker; no saved run started");
  await marker(api, "empty", shots, steps);
}

async function previewTransitions(api, steps, shots) {
  selectValue("[data-private-provider]", "proofcloud");
  await waitFor(() => !document.querySelector("[data-private-model]").disabled, 4000);
  selectValue("[data-private-model]", "proof-model");
  const warning = await waitFor(() => document.querySelector("[data-private-warning]"), 12000);
  const warningText = textOf(warning);
  for (const needle of ["Proof Cloud", "This private chat sends your messages to Proof Cloud.", "saves nothing", "reads no memory", "syncs nothing"]) {
    assert(warningText.toLowerCase().includes(needle.toLowerCase()), `cloud warning missing ${needle}: ${warningText}`);
  }
  const composer = document.querySelector("hutch-composer");
  assert(!composer.hasAttribute("disabled"), "composer stayed disabled after the cloud warning appeared");
  frameOk();
  steps.push("choosing the cloud model fetched GET /v1/private/model and showed the provider warning before send");
  await marker(api, "warning", shots, steps);

  await api.selftestResize(1024, 700);
  await wait(320);
  frameOk();
  await marker(api, "compact", shots, steps);
  await api.selftestResize(1440, 900);
  await wait(320);

  selectValue("[data-private-provider]", "ollama");
  await waitFor(() => !document.querySelector("[data-private-model]").disabled, 4000);
  selectValue("[data-private-model]", "local-model");
  await waitFor(() => document.querySelector('[data-private-model-panel][data-local="true"]'), 12000);
  assert(!document.querySelector("[data-private-warning]"), "local model still shows a cloud warning");
  const localText = textOf(document.querySelector("[data-private-local-note]"));
  assert(localText.includes("only fully private option"), `local state copy: ${localText}`);
  frameOk();
  steps.push("switching to the local model re-ran the preview, removed the warning and said why it is fully private");
  await marker(api, "local", shots, steps);

  selectValue("[data-private-provider]", "proofcloud");
  await waitFor(() => !document.querySelector("[data-private-model]").disabled, 4000);
  selectValue("[data-private-model]", "proof-model");
  await waitFor(() => document.querySelector("[data-private-warning]"), 12000);
  steps.push("changing the model mid-chat re-ran the preview and showed the warning again");
}

async function waitApproval(api, steps, shots) {
  const wrap = await waitFor(() => document.querySelector("[data-private-approvals] [data-approval-card]"), 20000);
  const approvalId = wrap.dataset.approvalCard;
  assert(approvalId && approvalId.startsWith("private-approval-"), `approval id: ${approvalId}`);
  const host = wrap.querySelector("hutch-approval-card");
  assert(host && host.hasAttribute("private-chat"), "private card did not use the private approval card");
  const cardText = shadowText(host);
  assert(cardText.includes("Why it parked"), "approval card missing why");
  assert(cardText.includes("private_approval_class_not_supported"), "approval card hides the class refusal code");
  assert(cardText.includes("a standing rule would outlive the run"), "approval card hides the class refusal reason");
  assert(!host.shadowRoot.querySelector('hutch-button[data-decision="approve_class"]'), "approve class control offered in a private chat");
  assert(host.shadowRoot.querySelector('hutch-button[data-decision="approve_once"]'), "approve once missing");
  assert(host.shadowRoot.querySelector('hutch-button[data-decision="deny"]'), "deny missing");
  frameOk();
  steps.push(`private run parked ${approvalId}; the existing card rendered with approve class refused as itself`);
  await marker(api, "approval", shots, steps);
  return { wrap, host, approvalId };
}

async function globalExclusion(api, approvalId, runId, steps) {
  const approvals = await api.approvalsView();
  assert(!JSON.stringify(approvals).includes(approvalId), "private approval appeared in the global approvals inbox");
  assert(!JSON.stringify(approvals).includes(runId), "private run appeared in the global approvals inbox");
  const brief = await api.briefView();
  assert(!JSON.stringify(brief).includes(approvalId) && !JSON.stringify(brief).includes(runId), "private run reached the brief");
  assert(!JSON.stringify(brief).includes(PRIVATE_PROMPT), "private prompt reached the brief");
  const feed = await api.feed();
  assert(!JSON.stringify(feed).includes(approvalId) && !JSON.stringify(feed).includes(PRIVATE_PROMPT), "private content reached Feed");
  const runs = await api.listRuns();
  assert(!JSON.stringify(runs).includes(runId), "private run appeared in /v1/runs");
  const activity = await api.activity();
  assert(!JSON.stringify(activity).includes(runId) && !JSON.stringify(activity).includes(PRIVATE_PROMPT), "private run reached Activity");
  const presence = await api.presenceSnapshot();
  assert(!JSON.stringify(presence).includes(approvalId) && !JSON.stringify(presence).includes(runId), "private approval reached presence");
  for (const query of [PRIVATE_PROMPT, "salary question", "private-secret.txt"]) {
    const result = await api.search(query);
    const text = JSON.stringify(result.groups || []);
    assert(!text.includes(runId) && !text.includes(approvalId) && !text.includes(PRIVATE_PROMPT), `private content reached search for ${query}`);
  }
  steps.push("while parked: global approvals, brief, Feed, Activity, runs and search excluded the private run");
}

async function refusalAndApprove(api, host, approvalId, steps, shots) {
  const currentHost = await waitFor(
    () => document.querySelector(`[data-private-approval="${approvalId}"] hutch-approval-card`),
    5000,
  );
  currentHost.dispatchEvent(new CustomEvent("hutch-approval", {
    bubbles: true,
    composed: true,
    detail: { approvalId, decision: "approve_class" },
  }));
  const refusal = await waitFor(() => {
    const card = document.querySelector(`[data-private-approval="${approvalId}"] hutch-approval-card`);
    const notice = card?.shadowRoot?.querySelector("[data-notice]");
    return notice && notice.textContent.includes("private_approval_class_not_supported") ? notice.textContent : null;
  }, 12000);
  assert(refusal.includes("standing rule would outlive"), `refusal notice: ${refusal}`);
  assert(refusal.includes("stays pending"), `refusal did not say pending: ${refusal}`);
  const still = document.querySelector(`[data-private-approval="${approvalId}"] [data-approval-card]`);
  assert(still?.dataset.approvalState === "pending", "refused class decision settled the approval");
  steps.push("approve class refusal shows private_approval_class_not_supported and the standing-rule reason, pending kept");
  await marker(api, "refused", shots, steps);
  const card = await waitFor(
    () => document.querySelector(`[data-private-approval="${approvalId}"] hutch-approval-card`),
    5000,
  );
  const once = card.shadowRoot.querySelector('hutch-button[data-decision="approve_once"]');
  once.shadowRoot.querySelector("button").click();
  await waitFor(() => document.querySelector('[data-private-run][data-private-terminal="true"]'), 20000);
  const thread = textOf(document.querySelector("[data-private-thread-slot]"));
  assert(thread.includes(PRIVATE_PROMPT), "live private prompt vanished");
  assert(thread.includes(PRIVATE_STREAM_ONE) && thread.includes(PRIVATE_REPLY), "live private reply vanished");
  const end = textOf(document.querySelector("[data-private-run-end]"));
  assert(end.includes("Nothing from this private chat was saved"), `finished copy: ${end}`);
  frameOk();
  steps.push("approve once ran the private run to completion; the live transcript and label stayed visible");
  await marker(api, "finished", shots, steps);
}

async function closeAndInspect(api, runId, approvalId, baseline, steps) {
  document.querySelector('[data-action="close-private"]').click();
  await waitFor(() => window.location.hash === "#/chat/main", 8000);
  const notice = await waitFor(() => document.querySelector("[data-private-closed-notice]"), 8000);
  const noticeText = textOf(notice);
  assert(noticeText.includes("closed") && noticeText.includes("nothing was saved"), `close notice: ${noticeText}`);
  assert(
    noticeText.includes("cost record remains") &&
      noticeText.includes("spend totals include it") &&
      noticeText.includes("no private run is listed"),
    `close cost copy: ${noticeText}`,
  );
  assert(!document.querySelector("[data-private-screen]"), "private screen still mounted after close");
  const chats = await api.listChats();
  const chatsText = JSON.stringify(chats);
  assert(!chatsText.includes(PRIVATE_PROMPT) && !chatsText.includes(runId), "private chat entered the chat list");
  assert(chats.length === baseline.chats.length, "chat list length changed after private close");
  const history = JSON.stringify(await api.getChat("main"));
  assert(!history.includes(PRIVATE_PROMPT) && !history.includes(approvalId), "private content entered main chat history");
  const side = textOf(document.querySelector("[data-chat-list]"));
  assert(!side.includes(PRIVATE_PROMPT) && !side.includes(runId), "private content appeared in the sidebar list");
  for (const query of [PRIVATE_PROMPT, "S211-PRIVATE stream", "private salary question"]) {
    const result = await api.search(query);
    const text = JSON.stringify(result.groups || []);
    assert(!text.includes(runId) && !text.includes(PRIVATE_PROMPT), `post-close search leaked for ${query}`);
  }
  const brief = JSON.stringify(await api.briefView());
  assert(!brief.includes(runId) && !brief.includes(PRIVATE_PROMPT) && !brief.includes(approvalId), "brief kept private content");
  const feed = JSON.stringify(await api.feed());
  assert(!feed.includes(runId) && !feed.includes(PRIVATE_PROMPT), "Feed kept private content");
  const spend = await api.spendView();
  const spendText = JSON.stringify(spend);
  assert(!spendText.includes(runId) && !spendText.includes(PRIVATE_PROMPT), "spend view kept private content");
  assert(
    (spend.runs || []).every((group) => group.scope_id !== runId),
    "private run appeared in the spend run list",
  );
  assert(
    Number(spend.totals?.cost_records || 0) > Number(baseline.spend?.totals?.cost_records || 0),
    "desktop spend totals missed the private cost tick",
  );
  assert(
    spend.totals?.pricing_available === true && Number(spend.totals?.spent_usd) > 0,
    `desktop spend total did not include the priced private tick: ${JSON.stringify(spend.totals)}`,
  );
  const botIds = (spend.bots || []).map((group) => group.scope_id);
  assert(botIds.includes("hutch") || botIds.includes("default"), `private cost bot bucket missing: ${botIds}`);
  assert(
    Number(spend.action_classes?.other?.cost_records || 0) >= 1,
    "private cost did not land in the other action class",
  );
  steps.push("closed: notice shown, chat list and history unchanged, private cost in spend totals, no private run row, search/brief/Feed clean");
  return { notice: noticeText, chats_count: chats.length, spend_totals: spend.totals, spend_runs: spend.runs };
}

export async function privateChatTest(api, ctx, steps) {
  const shots = [];
  const baseline = { chats: await api.listChats(), spend: await api.spendView() };
  await waitPrivateReady(steps);
  await waitNoModelState(api, steps, shots);
  await previewTransitions(api, steps, shots);
  frameOk();
  const composer = await waitFor(() => {
    const node = document.querySelector("hutch-composer");
    return node && !node.hasAttribute("disabled") ? node : null;
  }, 8000);
  typePrompt(composer, PRIVATE_PROMPT);
  await waitFor(() => textOf(document.querySelector("[data-private-thread-slot]")).includes(PRIVATE_STREAM_ONE), 20000);
  assert(document.querySelector('[data-private-streaming="true"]'), "streaming marker missing");
  frameOk();
  steps.push("the private run streamed live text and kept the label and dashed outline");
  await marker(api, "streaming", shots, steps);
  const { host, approvalId } = await waitApproval(api, steps, shots);
  const runId = document.querySelector("[data-private-run]")?.dataset.privateRunId || "";
  assert(runId.startsWith("private-"), `private run id: ${runId}`);
  await globalExclusion(api, approvalId, runId, steps);
  await refusalAndApprove(api, host, approvalId, steps, shots);
  const closed = await closeAndInspect(api, runId, approvalId, baseline, steps);
  return {
    run_id: runId,
    approval_id: approvalId,
    screenshots: shots,
    model_preview: { initial: "private_model_required", cloud: "Proof Cloud", local: "fully private" },
    close: closed,
  };
}

export async function privateReloadSourceTest(api, ctx, steps) {
  await waitPrivateReady(steps);
  await waitFor(() => document.querySelector("[data-private-provider] option[value='proofcloud']"), 12000);
  selectValue("[data-private-provider]", "proofcloud");
  await waitFor(() => !document.querySelector("[data-private-model]").disabled, 4000);
  selectValue("[data-private-model]", "proof-model");
  await waitFor(() => document.querySelector("[data-private-warning]"), 12000);
  const composer = await waitFor(() => {
    const node = document.querySelector("hutch-composer");
    return node && !node.hasAttribute("disabled") ? node : null;
  }, 8000);
  typePrompt(composer, PRIVATE_PROMPT);
  const wrap = await waitFor(() => document.querySelector("[data-private-approvals] [data-approval-card]"), 20000);
  const runId = document.querySelector("[data-private-run]")?.dataset.privateRunId || "";
  window.__hutchSkipPrivateCleanup = true;
  steps.push(`private run ${runId} parked in the live view before a simulated reload`);
  return { run_id: runId, approval_id: wrap.dataset.approvalCard, prompt: PRIVATE_PROMPT };
}

export async function privateReloadTest(api, ctx, steps) {
  const shots = [];
  await waitFor(() => window.hutch?.state?.daemon?.channel === true, 15000);
  await waitFor(() => document.querySelector("[data-private-screen]"), 12000);
  frameOk();
  const empty = await waitFor(() => document.querySelector("[data-private-empty]"), 12000);
  const text = textOf(empty);
  assert(text.includes("reload or reconnect") && text.includes("nothing to restore"), `reload copy: ${text}`);
  assert(!document.querySelector("[data-private-run]"), "a reload restored a private run");
  assert(!document.querySelector("[data-private-approvals] [data-approval-card]"), "a reload restored a private approval");
  const composer = document.querySelector("hutch-composer");
  assert(composer.hasAttribute("disabled"), "reloaded private composer is not blocked before a model is chosen");
  steps.push("reload rendered the empty private screen and said nothing is restored");
  await marker(api, "reload-empty", shots, steps);
  return { restored_run: false, restored_approval: false, screenshots: shots };
}

export async function privateUnavailableTest(api, ctx, steps) {
  const shots = [];
  await waitFor(() => document.querySelector("[data-private-screen]"), 12000);
  const error = await waitFor(() => document.querySelector('[data-private-model-error][data-code="channel_unavailable"]'), 12000);
  const text = textOf(error);
  assert(text.includes("could not be read") && text.includes("Sending is blocked"), `preview failure copy: ${text}`);
  const composer = document.querySelector("hutch-composer");
  assert(composer.hasAttribute("disabled"), "composer is not disabled when the preview cannot be fetched");
  frameOk();
  steps.push("preview failure blocked sending with the channel error shown");
  await marker(api, "unavailable", shots, steps);
  return { error_code: "channel_unavailable", screenshots: shots };
}
