export const DELAY = 100;

export function wait(ms) {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

export async function waitFor(check, timeout = 12000, interval = DELAY) {
  const start = Date.now();
  while (Date.now() - start < timeout) {
    const value = await check();
    if (value) return value;
    await wait(interval);
  }
  throw new Error("Timed out waiting for the approvals inbox.");
}

export function assert(condition, message) {
  if (!condition) throw new Error(message);
}

export function shadowText(host) {
  const raw = host?.shadowRoot?.textContent ?? host?.textContent ?? "";
  return raw.replace(/\s+/g, " ").trim();
}

export function domCard(id) {
  return document.querySelector(`[data-approval-card="${id}"]`);
}

export function cardHost(id) {
  return domCard(id)?.querySelector("hutch-approval-card") || domCard(id) || null;
}

export function clickDecision(id, decision) {
  const card = domCard(id);
  const host = cardHost(id);
  assert(card && host, `no approval card rendered for ${id}`);
  let buttonHost = card.querySelector(`hutch-button[data-decision="${decision}"]`);
  if (!buttonHost && host.shadowRoot) {
    buttonHost = host.shadowRoot.querySelector(`hutch-button[data-decision="${decision}"]`);
  }
  if (!buttonHost && card.shadowRoot) {
    buttonHost = card.shadowRoot.querySelector(`hutch-button[data-decision="${decision}"]`);
  }
  assert(buttonHost, `no ${decision} button on card ${id}`);
  buttonHost.shadowRoot.querySelector("button").click();
  if (decision === "approve_class") {
    const dialog = document.querySelector("[data-permission-dialog]");
    assert(dialog, "Always allow did not open the scope dialog");
    const allow = dialog.querySelector('hutch-button[data-dialog-decision="approve_class"]');
    assert(allow, "scope dialog has no Allow for 7 days button");
    allow.shadowRoot.querySelector("button").click();
  }
}

export function cardEvidence(card) {
  return {
    id: card.id,
    run_id: card.run_id,
    state: card.state,
    what: card.what,
    why: card.why,
    cost: card.cost,
    consequence: card.consequence,
    recommendation: card.recommendation,
    batching: card.batching,
    options: card.options,
    policy_reason: card.policy_reason,
    decision_id: card.decision_id,
    trace: card.trace,
  };
}

export function assertCompleteCard(card, host, label, steps) {
  assert(card.what?.text, `${label}: what missing`);
  assert(card.why && card.why.text, `${label}: why missing`);
  assert(card.cost && card.cost.text, `${label}: cost missing`);
  assert(card.consequence && card.consequence.text, `${label}: consequence missing`);
  assert(card.recommendation && card.recommendation.reason, `${label}: recommendation reason missing`);
  const text = shadowText(host);
  if (host?.getAttribute) {
    for (const attr of ["what", "why", "consequence", "cost", "recommendation", "reason"]) {
      if (host.hasAttribute(attr)) {
        assert((host.getAttribute(attr) || "").trim(), `${label}: card attribute ${attr} is empty`);
      }
    }
  }
  if (host?.shadowRoot && host.hasAttribute?.("variant")) {
    assert(text.includes("Why it parked"), `${label}: card does not show Why it parked`);
    assert(text.includes("If approved"), `${label}: card does not show If approved`);
    assert(
      text.includes("Hutch recommends") || text.includes("No recommendation"),
      `${label}: card does not show a recommendation or its absence`,
    );
  } else {
    assert(text.includes(card.what.title || "Approval"), `${label}: card does not show its title`);
    assert(text.includes(card.what.text), `${label}: card does not show what will happen`);
  }
  steps.push(
    `${label}: card shows what, why, cost, consequence, recommendation and reason (seqs: request ${card.trace?.approval_request?.run_seq}, policy ${card.trace?.policy_decision?.run_seq})`,
  );
}

export async function waitCard(api, runId, state = "pending", timeout = 20000) {
  return waitFor(
    async () => {
      const view = await api.approvalsView();
      const card = (view.cards || []).find(
        (item) => item.run_id === runId && (!state || item.state === state),
      );
      return card ? { view, card } : null;
    },
    timeout,
    150,
  );
}

export async function showApprovals(ctx) {
  await ctx.renderRoute();
  return waitFor(() =>
    document.querySelector('[data-approvals-view][data-available="true"]'),
  );
}

export async function park(api, ctx, prompt, steps) {
  const run = await api.createRun("hutch", prompt);
  steps.push(`started run ${run.id}: ${prompt.split(" ")[0]}`);
  const { card } = await waitCard(api, run.id, "pending");
  const root = await showApprovals(ctx);
  const wrap = await waitFor(() => domCard(card.id));
  const host = wrap.querySelector("hutch-approval-card") || wrap;
  assert(root, "approvals view rendered");
  return { run, card, wrap, host };
}

export async function waitSettled(api, ctx, runId, id, state) {
  const card = await waitFor(
    async () => {
      const view = await api.approvalsView();
      const found = (view.cards || []).find((item) => item.id === id);
      return found && found.state === state ? found : null;
    },
    20000,
    150,
  );
  await ctx.renderRoute();
  const wrap = await waitFor(() =>
    document.querySelector(`[data-approval-card="${id}"][data-approval-state="${state}"]`),
  );
  return { card, wrap };
}

export async function waitRunDone(api, runId) {
  return waitFor(async () => {
    const detail = await api.runDetail(runId);
    return detail.run.terminal ? detail : null;
  }, 30000, 200);
}

export async function waitNotice(id, code) {
  return waitFor(() => {
    const card = domCard(id);
    const notice =
      card?.querySelector("[data-notice]") ||
      card?.querySelector("hutch-approval-card")?.shadowRoot?.querySelector("[data-notice]");
    if (notice && notice.textContent.includes(code)) return notice.textContent.trim();
    return null;
  }, 12000);
}
