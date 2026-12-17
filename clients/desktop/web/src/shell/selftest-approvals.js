import {
  assert,
  assertCompleteCard,
  cardEvidence,
  cardHost,
  clickDecision,
  domCard,
  park,
  shadowText,
  wait,
  waitCard,
  waitFor,
  waitNotice,
  waitRunDone,
  waitSettled,
} from "./approvals-selftest-support.js";

async function deleteLoop(api, ctx, steps) {
  const parked = await park(api, ctx, "APPROVAL_DELETE loop one delete", steps);
  const { run, card, host } = parked;
  assertCompleteCard(card, host, "delete", steps);
  assert(
    card.consequence.text.includes("denied_barred_class"),
    "delete consequence does not name the barred-class refusal",
  );
  assert(card.recommendation.supported === true, "delete card has no recommendation");
  steps.push(`delete card recommendation: ${card.recommendation.label}`);
  clickDecision(card.id, "approve_class");
  const refusal = await waitNotice(card.id, "denied_barred_class");
  const pending = (await api.approvalsView()).cards.find((item) => item.id === card.id);
  assert(pending?.state === "pending", `refused approve-class changed the approval to ${pending?.state}`);
  assert(cardHost(card.id)?.shadowRoot.querySelector('hutch-button[data-decision="approve_once"]'), "approval lost its pending buttons after refusal");
  steps.push(`barred approve-class refused in the UI: ${refusal}`);
  clickDecision(card.id, "approve_once");
  const settled = await waitSettled(api, ctx, run.id, card.id, "approved");
  const settledHost = settled.wrap.querySelector("hutch-approval-card");
  assert(!settledHost.shadowRoot.querySelector("hutch-button[data-decision]"), "settled card still offers decisions");
  await waitRunDone(api, run.id);
  steps.push(`delete ${run.id} approved once and run settled`);
  return {
    run_id: run.id,
    approval_id: card.id,
    card: cardEvidence(card),
    refusal,
    settled_state: settled.card.state,
    decision: settled.card.decision,
    standing_rule_id: settled.card.standing_rule_id,
  };
}

async function sendLoop(api, ctx, steps) {
  const parked = await park(api, ctx, "APPROVAL_SEND out of scope send", steps);
  const { run, card, host } = parked;
  assertCompleteCard(card, host, "send", steps);
  assert(
    card.consequence.text.includes("denied_send_not_reply"),
    "send consequence does not name the new-send refusal",
  );
  clickDecision(card.id, "approve_class");
  const refusal = await waitNotice(card.id, "denied_send_not_reply");
  const pending = (await api.approvalsView()).cards.find((item) => item.id === card.id);
  assert(pending?.state === "pending", `refused send approve-class changed state to ${pending?.state}`);
  steps.push(`out-of-scope send approve-class refused in the UI: ${refusal}`);
  clickDecision(card.id, "deny");
  const settled = await waitSettled(api, ctx, run.id, card.id, "denied");
  const text = shadowText(settled.wrap.querySelector("hutch-approval-card"));
  assert(text.includes("Denied — settled"), "denied card does not show its settled face");
  await waitRunDone(api, run.id);
  steps.push(`send ${run.id} denied from the inbox and run settled`);
  return {
    run_id: run.id,
    approval_id: card.id,
    card: cardEvidence(card),
    refusal,
    settled_state: settled.card.state,
  };
}

async function briefChecks(api, ctx, id, steps) {
  window.location.hash = "#/chat/main";
  await waitFor(() => document.querySelector('.chat-view[data-chat-id="main"]'), 12000);
  const empty = await waitFor(() => document.querySelector('[data-brief-state="not-ready"]'), 12000);
  const emptyText = empty.textContent.replace(/\s+/g, " ").trim();
  assert(emptyText.includes("No brief yet"), `no-brief state text was "${emptyText}"`);
  assert(!document.querySelector("[data-morning-brief]"), "fixture morning brief rendered on main chat");
  assert(!document.querySelector(".chat-view")?.textContent.includes("Good morning"), "fixture brief content leaked");
  assert(!document.querySelector(`[data-brief-link="${id}"]`), "approval rendered in the brief before a brief was produced");
  steps.push("main chat shows the no-brief-yet state; the fixture brief is gone");
  window.location.hash = "#/feed";
  let feedCard = null;
  try {
    feedCard = await waitFor(
      () => document.querySelector(`hutch-feed-card[data-feed-id="approval-${id}"]`),
      12000,
    );
  } catch (error) {
    const view = await api.approvalsView().catch((failure) => ({ error: String(failure) }));
    const cards = (view?.cards || []).map((item) => ({
      id: item.id,
      state: item.state,
      batched: item.batching?.batched,
      low_risk: item.batching?.low_risk,
    }));
    const domIds = [...document.querySelectorAll("hutch-feed-card")].map((el) => el.getAttribute("data-feed-id"));
    const body = document.querySelector(".feed-main")?.textContent?.replace(/\s+/g, " ").trim().slice(0, 200);
    throw new Error(
      `feed card approval-${id} missing after 12s: cards=${JSON.stringify(cards)} dom=${JSON.stringify(domIds)} body="${body}" view=${JSON.stringify(view?.error || view?.available)}`,
    );
  }
  const feedLink = feedCard.querySelector(`a[href="#/approvals?approval=${id}"]`);
  assert(feedLink, "Feed card does not link to the approval card");
  steps.push("batched item appears in the Feed with its card one tap away");
  feedLink.click();
  await waitFor(
    () =>
      window.location.hash === `#/approvals?approval=${id}` &&
      document.querySelector(`[data-approval-card="${id}"][data-focused="true"]`),
    12000,
  );
  steps.push("the Feed batch card opens the focused full approval card");
  return { brief_state: "not_ready", main_chat_text: emptyText, feed_link: feedLink.getAttribute("href") };
}

async function batchingOnPass(api, ctx, steps) {
  const parked = await park(api, ctx, "APPROVAL_WRITE batched low-risk write", steps);
  const { run, card, host } = parked;
  assertCompleteCard(card, host, "write", steps);
  assert(card.batching?.low_risk === true && card.batching?.batched === true, "write card was not classified low-risk/batched");
  assert(domCard(card.id)?.dataset.batching === "batched", "write card DOM is not tagged batched");
  const tag = domCard(card.id)?.querySelector("[data-batch-tag]");
  assert(tag?.textContent.includes("Batched for the morning brief"), "write card does not say it is batched");
  const brief = await briefChecks(api, ctx, card.id, steps);
  clickDecision(card.id, "approve_class");
  const settled = await waitSettled(api, ctx, run.id, card.id, "approved");
  const ruleId = settled.card.standing_rule_id;
  assert(ruleId, "approve class did not return a standing rule id");
  await waitRunDone(api, run.id);
  steps.push(`write ${run.id} approved as class through S1.6, rule ${ruleId}`);
  window.location.hash = "#/approvals";
  await waitFor(() => document.querySelector("[data-approvals-view]"), 12000);
  const regretPanel = await waitFor(
    () => document.querySelector('[data-regret-panel][data-regret-available="true"]'),
    12000,
  );
  const regretLabel = regretPanel.querySelector("[data-regret-label]")?.textContent.trim() || "";
  assert(
    regretLabel.includes("0 of 2 approved decisions later undone (0%)"),
    `regret label was "${regretLabel}"`,
  );
  assert(
    (regretPanel.querySelector("[data-regret-note]")?.textContent || "").includes("no undo records yet"),
    "regret panel does not state there are no undo records yet",
  );
  const definition = regretPanel.querySelector("[data-regret-definition]")?.textContent || "";
  assert(definition.toLowerCase().includes("approvals later undone"), "regret definition is not on the surface");
  steps.push(`regret rate renders from the store: ${regretLabel}`);
  return {
    run_id: run.id,
    approval_id: card.id,
    card: cardEvidence(card),
    brief,
    rule_id: ruleId,
    settled_state: settled.card.state,
    regret_label: regretLabel,
    regret_note: regretPanel.querySelector("[data-regret-note]")?.textContent.trim() || "",
    regret_definition: definition.trim(),
  };
}

async function batchingOffPass(api, ctx, steps) {
  window.location.hash = "#/approvals";
  await waitFor(() => document.querySelector('[data-batch-setting="off"]'), 12000);
  document.querySelector('[data-batch-setting="off"]').click();
  await waitFor(
    async () => {
      const view = await api.approvalsView();
      const panel = document.querySelector("[data-batch-panel]");
      return view.settings?.batch_low_risk === false && panel?.dataset.batchValue === "off";
    },
    12000,
    150,
  );
  steps.push("batching setting switched off in the inbox");
  const parked = await park(api, ctx, "APPROVAL_NETWORK batching off interrupt", steps);
  const { run, card } = parked;
  assert(card.batching?.low_risk === true && card.batching?.batched === false, "low-risk item still batched with setting off");
  assert(card.batching.text.includes("batching is off"), `off-setting tag was "${card.batching.text}"`);
  window.location.hash = "#/feed";
  await waitFor(() => document.querySelector(".feed-cards"), 12000);
  await wait(400);
  assert(
    !document.querySelector(`hutch-feed-card[data-feed-id="approval-${card.id}"]`),
    "interrupting item appeared in the Feed's batched approvals",
  );
  steps.push("with batching off, the next low-risk item interrupts and stays out of the brief and Feed batch");
  window.location.hash = "#/approvals";
  await waitFor(() => domCard(card.id), 12000);
  clickDecision(card.id, "deny");
  const settled = await waitSettled(api, ctx, run.id, card.id, "denied");
  await waitRunDone(api, run.id);
  steps.push(`interrupting write ${run.id} denied from the inbox`);
  document.querySelector('[data-batch-setting="on"]').click();
  await waitFor(
    async () => {
      const view = await api.approvalsView();
      const panel = document.querySelector("[data-batch-panel]");
      return view.settings?.batch_low_risk === true && panel?.dataset.batchValue === "on";
    },
    12000,
    150,
  );
  return {
    run_id: run.id,
    approval_id: card.id,
    card: cardEvidence(card),
    settled_state: settled.card.state,
    setting_restored: true,
  };
}

async function expiryPass(api, ctx, steps) {
  const parked = await park(api, ctx, "APPROVAL_NETWORK expiry while batched", steps);
  const { run, card } = parked;
  assert(card.batching?.batched === true, "expiry item was not batched");
  steps.push("low-risk write parked while batching is on; waiting for the 30 s timeout to expire");
  await waitFor(
    async () => {
      const view = await api.approvalsView();
      const found = (view.cards || []).find((item) => item.id === card.id);
      return found?.state === "expired" ? found : null;
    },
    60000,
    500,
  );
  window.location.hash = "#/feed";
  const feedCard = await waitFor(
    () => document.querySelector(`hutch-feed-card[data-feed-id="approval-${card.id}"]`),
    12000,
  );
  const feedText = `${feedCard.getAttribute("kind") || ""} ${feedCard.getAttribute("body") || ""}`;
  assert(
    feedText.includes("Expired") && feedText.includes("cannot be decided"),
    `expired feed text was "${feedText}"`,
  );
  const link = feedCard.querySelector(`a[href="#/approvals?approval=${card.id}"]`);
  assert(link, "expired batched Feed card has no approval link");
  link.click();
  const wrap = await waitFor(
    () =>
      document.querySelector(`[data-approval-card="${card.id}"][data-approval-state="expired"][data-focused="true"]`),
    12000,
  );
  const host = wrap.querySelector("hutch-approval-card");
  const text = shadowText(host);
  assert(text.includes("Expired — settled; it cannot be decided from the inbox."), "expired card does not show its settled face");
  assert(!host.shadowRoot.querySelector("hutch-button[data-decision]"), "expired card still offers decision buttons");
  steps.push("expired batched item appears in the Feed brief card as expired, one tap away, and cannot be decided");
  const detail = await waitFor(async () => {
    const value = await api.runDetail(run.id);
    return value.run.terminal ? value : null;
  }, 20000, 250);
  return {
    run_id: run.id,
    approval_id: card.id,
    card: cardEvidence(card),
    feed_text: feedText,
    settled_text: text,
    store_state: detail.run.state,
  };
}

export async function approvalsTest(api, ctx, steps) {
  await waitFor(() => window.hutch?.state?.daemon?.channel === true, 15000);
  const saved = await api.feedInstructionsSave(
    "- Watch the workspace for changes\n- Batched low-risk approvals appear here\n",
    "Approvals selftest setup",
  );
  assert(saved?.exists === true, "feed instructions were not saved before opening the Feed");
  steps.push("feed instructions saved so the Feed is past its first-run screen");
  window.location.hash = "#/approvals";
  const root = await waitFor(() => document.querySelector('[data-approvals-view][data-available="true"]'), 15000);
  assert(root, "inbox route did not render");
  const initial = await waitFor(async () => {
    const view = await api.approvalsView();
    return view.available ? view : null;
  }, 12000);
  assert(initial.settings?.batch_low_risk === true, "batching setting did not default on");
  assert(initial.regret?.available === true, "initial regret rate is not available");
  steps.push("inbox route rendered with the batching setting on and store-computed regret panel");
  const deleteResult = await deleteLoop(api, ctx, steps);
  const sendResult = await sendLoop(api, ctx, steps);
  const writeResult = await batchingOnPass(api, ctx, steps);
  const offResult = await batchingOffPass(api, ctx, steps);
  const expiryResult = await expiryPass(api, ctx, steps);
  return {
    initial_settings: initial.settings,
    initial_regret: initial.regret,
    delete_run: deleteResult,
    send_run: sendResult,
    write_run: writeResult,
    batching_off: offResult,
    expiry: expiryResult,
  };
}

export async function approvalsRegretTest(api, ctx, steps) {
  await waitFor(() => window.hutch?.state?.daemon?.channel === true, 15000);
  window.location.hash = "#/approvals";
  await waitFor(() => document.querySelector('[data-approvals-view][data-available="true"]'), 15000);
  const view = await waitFor(async () => {
    const value = await api.approvalsView();
    return value.available ? value : null;
  }, 12000);
  const panel = await waitFor(
    () => document.querySelector('[data-regret-panel][data-regret-available="true"]'),
    12000,
  );
  const label = panel.querySelector("[data-regret-label]")?.textContent.trim() || "";
  const note = panel.querySelector("[data-regret-note]")?.textContent.trim() || "";
  const definition = panel.querySelector("[data-regret-definition]")?.textContent.trim() || "";
  assert(view.regret.approved_decisions === 2, `approved decisions = ${view.regret.approved_decisions}`);
  assert(view.regret.undone === 1, `undone = ${view.regret.undone}`);
  assert(
    label.includes("1 of 2 approved decisions later undone (50%)"),
    `regret label after revoke was "${label}"`,
  );
  assert(definition.includes("standing rule") && definition.includes("prompt count"), "definition is incomplete");
  steps.push(`regret rate after rule revocation: ${label}`);
  return {
    regret: view.regret,
    label,
    note,
    definition,
    cards: (view.cards || []).map((card) => ({ id: card.id, state: card.state })),
  };
}
