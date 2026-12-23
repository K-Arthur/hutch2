import { assert, clickDecision, waitFor, waitRunDone } from "./approvals-selftest-support.js";

function textOf(node) {
  return (node?.textContent || "").replace(/\s+/g, " ").trim();
}

async function gotoMain() {
  if (window.location.hash !== "#/chat/main") window.location.hash = "#/chat/main";
  await waitFor(() => document.querySelector('.chat-view[data-chat-id="main"]'), 12000);
}

function linesOf(section) {
  return [...document.querySelectorAll(`[data-brief-section="${section}"] [data-brief-line]`)].map((node) => ({
    line_id: node.dataset.briefLine || "",
    kind: node.dataset.briefKind || "",
    text: node.querySelector(".brief-line-text")?.textContent || "",
    source: node.querySelector("[data-brief-source]"),
  }));
}

function assertSection(key, expected, steps) {
  const dom = linesOf(key);
  assert(dom.length === expected.length, `${key}: rendered ${dom.length} lines for ${expected.length}`);
  expected.forEach((line, index) => {
    assert(
      dom[index].line_id === line.line_id,
      `${key}: line ${index} id is ${dom[index].line_id}, expected ${line.line_id}`,
    );
    assert(
      dom[index].text === line.text,
      `${key}: line ${line.line_id} text was "${dom[index].text}", expected "${line.text}"`,
    );
  });
  steps.push(`${key}: ${dom.length} lines match GET /v1/brief exactly`);
  return dom;
}

function assertAudit(brief, steps) {
  const audit = brief.standing_rules || {};
  const dom = linesOf("standing-rules");
  assert(dom.length === 1, `standing-rules rendered ${dom.length} lines`);
  assert(dom[0].line_id === audit.line_id, "standing-rules line id differs from the brief");
  assert(dom[0].text === audit.text, `standing-rules text was "${dom[0].text}", expected "${audit.text}"`);
  steps.push("standing-rules audit line matches the daemon wording and counts");
  return dom[0];
}

async function openRecord(link, steps, label) {
  const href = link.getAttribute("href") || "";
  assert(href.startsWith("#/source?line="), `${label} source link is ${href}`);
  link.click();
  const view = await waitFor(
    () => document.querySelector('[data-brief-source-view][data-source-state="ready"]'),
    12000,
  );
  steps.push(`${label} opens its source record`);
  return view;
}

async function verifySources(brief, steps) {
  const approvalSource = (brief.waiting_approvals || [])[0]?.source;
  assert(approvalSource, "the brief has no waiting approval to link");
  const approvalLinks = [...document.querySelectorAll('[data-brief-source="approval"]')];
  assert(approvalLinks.length > 0, "no approval source link rendered");
  const approvalHref = `#/approvals?approval=${approvalSource.id}`;
  for (const link of approvalLinks) {
    assert(link.getAttribute("href") === approvalHref, `approval link was ${link.getAttribute("href")}`);
  }
  steps.push(`${approvalLinks.length} approval links point at ${approvalHref}`);

  const runLinks = [...document.querySelectorAll('[data-brief-source="run"]')];
  if (runLinks.length) {
    const runHref = `#/runs/${encodeURIComponent(
      ((brief.overnight_changes || []).find((line) => line.source?.kind === "run") ||
        (brief.priorities || []).find((line) => line.source?.kind === "run")).source.id,
    )}`;
    assert(runLinks.some((link) => link.getAttribute("href") === runHref), `no run link matched ${runHref}`);
    steps.push(`run source link points at ${runHref}`);
  }

  const watcherLinks = [
    ...document.querySelectorAll(
      '[data-brief-source="folder"], [data-brief-source="mail"], [data-brief-source="calendar"]',
    ),
  ];
  assert(watcherLinks.length > 0, "no watcher change source link rendered");
  const removed = watcherLinks.find((link) => link.dataset.briefSourceChange === "removed");
  if (removed) {
    const view = await openRecord(removed, steps, "removed watcher line");
    assert(textOf(view).includes("removed"), "removed source record does not show the removed state");
    assert(!view.querySelector('[data-action="open-brief-source"]'), "removed source still offers Open file");
    await gotoMain();
  }
  const current = watcherLinks.find((link) => link.dataset.briefSourceChange !== "removed");
  if (current) {
    const view = await openRecord(current, steps, "watcher change line");
    const open = view.querySelector('[data-action="open-brief-source"]');
    assert(open && open.dataset.briefSourcePath, "current watcher source has no Open file action");
    assert(view.querySelector('[data-source-field="change"]'), "source record does not show the change field");
    await gotoMain();
  }

  const audit = brief.standing_rules || {};
  const auditLink = document.querySelector('[data-brief-section="standing-rules"] [data-brief-source]');
  assert(auditLink, "standing-rules audit line has no source link");
  const auditView = await openRecord(auditLink, steps, "standing-rules audit line");
  assert(textOf(auditView).includes(audit.text), "audit source record does not include the audit line");
  assert(auditView.querySelector('[data-source-field="window_start"]'), "audit record omits its window");
  await gotoMain();
}

async function verifyMissingRecord(steps) {
  window.location.hash = "#/source?line=missing-brief-line";
  const missing = await waitFor(
    () => document.querySelector('[data-brief-source-view][data-source-state="missing"]'),
    12000,
  );
  assert(textOf(missing).includes("not in the current brief"), "missing source state wording is absent");
  steps.push("a line absent from the current brief renders the honest missing state");
  await gotoMain();
}

async function verifyApprovalFlow(api, brief, steps) {
  const line = (brief.waiting_approvals || [])[0];
  const source = line.source;
  const link = document.querySelector(
    `[data-brief-section="waiting-approvals"] [data-brief-source="approval"][data-brief-link="${source.id}"]`,
  );
  assert(link, `no waiting-approval link for ${source.id}`);
  link.click();
  await waitFor(
    () =>
      window.location.hash === `#/approvals?approval=${source.id}` &&
      document.querySelector(`[data-approval-card="${source.id}"][data-approval-state="pending"][data-focused="true"]`),
    12000,
  );
  steps.push(`waiting-approval line opened the focused pending card ${source.id} in the inbox`);
  clickDecision(source.id, "approve_once");
  await waitFor(
    () => document.querySelector(`[data-approval-card="${source.id}"][data-approval-state="approved"]`),
    20000,
  );
  const detail = await waitRunDone(api, source.run_id);
  assert(detail.run.terminal, `run ${source.run_id} did not settle after approval`);
  const view = await api.approvalsView();
  const decided = (view.cards || []).find((card) => card.id === source.id);
  assert(decided?.state === "approved", `approval settled as ${decided?.state}`);
  steps.push(`deciding it there approved once and run ${source.run_id} settled ${detail.run.state}`);
  return { approval_id: source.id, run_id: source.run_id, decision: decided.decision, run_state: detail.run.state };
}

export async function briefTest(api, steps) {
  await gotoMain();
  await waitFor(() => document.querySelector('[data-morning-brief][data-brief-state="ready"]'), 15000);
  const view = await api.briefView();
  assert(view.status === "ready" && view.brief, `brief_view returned ${view.status}`);
  const brief = view.brief;
  const summary = document.querySelector("[data-brief-summary]")?.textContent || "";
  assert(summary === brief.summary, `summary was "${summary}", expected "${brief.summary}"`);
  assert(
    document.querySelector("[data-brief-prepared]")?.textContent === `Prepared ${brief.prepared_at}`,
    "prepared timestamp does not show the daemon's prepared_at",
  );
  assert(document.querySelector("[data-morning-brief]")?.dataset.briefId === brief.brief_id, "brief id differs");
  assert(document.querySelectorAll("[data-brief-section]").length === 4, "the brief did not render four sections");
  assert(!textOf(document.querySelector(".chat-view")).includes("Good morning"), "fixture brief content leaked");
  steps.push(`summary matches the daemon verbatim: ${brief.summary}`);
  const sections = {
    priorities: assertSection("priorities", brief.priorities || [], steps),
    "overnight-changes": assertSection("overnight-changes", brief.overnight_changes || [], steps),
    "waiting-approvals": assertSection("waiting-approvals", brief.waiting_approvals || [], steps),
  };
  assertAudit(brief, steps);
  await verifySources(brief, steps);
  await verifyMissingRecord(steps);
  const decision = await verifyApprovalFlow(api, brief, steps);
  return { brief, summary, sections: Object.keys(sections), decision };
}

export async function briefNotReadyTest(api, steps) {
  await waitFor(() => window.hutch?.state?.daemon?.channel === true, 15000);
  await gotoMain();
  const view = await api.briefView();
  assert(view.status === "not_ready", `brief_view returned ${view.status}`);
  const slot = await waitFor(() => document.querySelector('[data-brief-state="not-ready"]'), 15000);
  const text = textOf(slot);
  assert(text.includes("No brief yet") && text.includes("local records"), `no-brief text was "${text}"`);
  assert(!document.querySelector("[data-morning-brief]"), "a brief rendered before the daemon produced one");
  assert(!textOf(document.querySelector(".chat-view")).includes("Good morning"), "fixture brief content leaked");
  steps.push("404 brief_not_ready shows the no-brief-yet state and no fixture content");
  return { brief_view: view, state_text: text };
}

export async function briefDaemonDownTest(api, mode, steps) {
  const expected = mode.expect_daemon_state || "disconnected";
  await waitFor(() => document.querySelector("[data-engine-badge]"), 12000);
  await waitFor(
    () => document.querySelector(`[data-engine-badge][data-daemon-state="${expected}"]`),
    12000,
  );
  await gotoMain();
  const view = await api.briefView();
  assert(view.status === "unavailable", `brief_view returned ${view.status} with the daemon ${expected}`);
  const panel = await waitFor(() => document.querySelector("[data-engine-panel]"), 12000);
  assert(textOf(panel).length > 0, "daemon panel has no connection state copy");
  assert(!document.querySelector("[data-morning-brief]"), "a brief rendered while the daemon is down");
  assert(!document.querySelector('[data-brief-state="not-ready"]'), "no-brief-yet shown while the daemon is down");
  assert(!textOf(document.querySelector(".chat-view")).includes("Good morning"), "fixture brief content leaked");
  const retry = document.querySelector('[data-action="daemon-retry"]');
  assert(retry, "no Retry connection control while the daemon is down");
  steps.push(`daemon ${expected}: connection panel shown with Retry, no brief and no fixture content`);
  return { expected, brief_view: view, engine_text: textOf(panel) };
}
