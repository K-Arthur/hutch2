import {
  assert,
  clickDecision,
  shadowText,
  wait,
  waitFor,
} from "./approvals-selftest-support.js";

async function goto(hash) {
  if (window.location.hash !== hash) window.location.hash = hash;
  await wait(160);
}

function sanitize(value) {
  return String(value || "")
    .toLowerCase()
    .replace(/[^a-z0-9_-]/g, "-")
    .replace(/^-+|-+$/g, "");
}

function textOf(node) {
  return (node?.textContent || "").replace(/\s+/g, " ").trim();
}

async function sequenceCheck(api, runId) {
  const detail = await api.runDetail(runId);
  const expected = [...(detail.events || []), ...(detail.unmapped || [])]
    .map((record) => Number(record.run_seq))
    .sort((left, right) => left - right);
  const log = await waitFor(() => document.querySelector(`[data-task-run="${runId}"]`), 12000);
  const items = [...log.querySelectorAll("[data-action-item]")];
  const rendered = items
    .flatMap((item) => item.dataset.actionSeqs.split(",").map(Number))
    .sort((left, right) => left - right);
  assert(
    JSON.stringify(rendered) === JSON.stringify(expected),
    `action log for ${runId} covered ${rendered} instead of ${expected}`,
  );
  return {
    run_id: runId,
    records: expected.length,
    items: items.length,
    expected,
    rendered,
    log_text: textOf(log),
  };
}

async function attachStep(api, ctx, taskId, name, steps, details) {
  await goto(`#/chat/${taskId}`);
  const composer = await waitFor(() => document.querySelector("hutch-composer"), 12000);
  const button = composer.shadowRoot.querySelector("[data-attach]");
  assert(button, "the composer has no attach button");
  button.click();
  await waitFor(() => document.querySelector("[data-attachment-ask]"), 12000);
  const askText = textOf(document.querySelector("[data-attachment-ask]"));
  assert(askText.includes(`${name} is outside your Hutch folder`), `ask text was "${askText}"`);
  assert(askText.includes("can't open anything else in that folder"), "ask missing scope sentence");
  const chip = document.querySelector('[data-attachment-chip][data-attachment-status="waiting"]');
  assert(chip && textOf(chip).includes("waiting for you"), "waiting chip was not rendered");
  const before = await api.files("from-you", name);
  assert(before.length === 0, "the outside file was recorded before it was allowed");
  steps.push(`attaching ${name} outside the Hutch folder asked first`);

  document.querySelector('[data-action="deny-attachment"]').click();
  await waitFor(() => !document.querySelector("[data-attachment-ask]"), 8000);
  assert(!document.querySelector("[data-attachment-chip]"), "denied chip stayed in the composer");
  assert((await api.files("from-you", name)).length === 0, "denied file appeared in Files");
  steps.push("Not this one removed it and recorded nothing");

  composer.shadowRoot.querySelector("[data-attach]").click();
  await waitFor(() => document.querySelector("[data-attachment-ask]"), 12000);
  steps.push("attaching the same outside file asked a second time");
  document.querySelector('[data-action="allow-attachment"]').click();
  await waitFor(() => !document.querySelector("[data-attachment-ask]"), 12000);
  await waitFor(
    () => document.querySelector('[data-attachment-chip][data-attachment-status="allowed"]'),
    12000,
  );
  const attached = await waitFor(
    async () => {
      const list = await api.files("from-you", name);
      return list.find((item) => item.file.name === name) || null;
    },
    12000,
    200,
  );
  assert(attached.file.made_by === "you", "attachment was not recorded as yours");
  steps.push(`Allow this file recorded ${attached.file.id} in Files from-you`);

  await goto("#/files");
  const chipButton = await waitFor(() => document.querySelector('[data-file-filter="from-you"]'), 12000);
  chipButton.click();
  const row = await waitFor(
    () => document.querySelector(`[data-file-row][data-file-id="${attached.file.id}"]`),
    12000,
  );
  assert(textOf(row).includes(name), "attachment row does not show the file name");
  details.attachment = {
    path: await api.selftestData().then((data) => data.attach_path),
    name,
    asked_twice: true,
    allowed_file_id: attached.file.id,
    files_visible: true,
  };
}

export async function tasksTest(api, ctx, steps) {
  await waitFor(() => window.hutch?.state?.daemon?.channel === true, 15000);
  const data = await api.selftestData();
  const attachPath = data.attach_path || "";
  const attachName = attachPath.split("/").pop();

  await goto("#/activity?tab=tasks");
  const row = await waitFor(
    () => document.querySelector('section.activity-group[data-state="needs-you"] a.activity-row[data-chat-id^="task-schedule-"]'),
    15000,
  );
  const taskId = row.dataset.chatId;
  assert(row.getAttribute("href") === `#/chat/${taskId}`, "task row does not open its chat");
  steps.push(`needs-you scheduled task ${taskId} listed in Tasks`);

  await goto(`#/chat/${taskId}`);
  await waitFor(() => document.querySelector(`.chat-view[data-chat-id="${taskId}"]`), 12000);
  const panel = await waitFor(() => document.querySelector("[data-task-panel]"), 12000);
  const scheduleSentence = textOf(await waitFor(() => document.querySelector("[data-schedule-sentence]"), 8000));
  const botLines = [...panel.querySelectorAll("[data-bot-line]")].map(textOf);
  const postureLines = [...panel.querySelectorAll("[data-posture-line]")].map(textOf);
  assert(scheduleSentence.includes("Scheduled to run"), "scheduled route is not in plain language");
  assert(botLines.some((line) => line.includes("with tools:")), "bot tool set missing");
  assert(postureLines.some((line) => line.includes("Writes need your approval")), "posture missing");
  steps.push(`task page shows schedule and bot posture: ${scheduleSentence}`);

  const card = await waitFor(() => document.querySelector("[data-chat-approval] [data-approval-card]"), 15000);
  const approvalId = card.dataset.approvalCard;
  assert(approvalId, "pending approval card has no id");
  const runIds = window.hutch.state.data.chat.task.run_ids || [];
  assert(runIds.length > 0, "task has no run id");
  const runId = runIds[runIds.length - 1];
  clickDecision(approvalId, "approve_once");
  steps.push(`approved ${approvalId} inside the task chat (runs: ${runIds.join(", ")})`);
  let lastSeen = null;
  let detail = null;
  try {
    detail = await waitFor(
      async () => {
        const value = await api.runDetail(runId).catch((error) => {
          lastSeen = { error: String(error) };
          return null;
        });
        if (!value) return null;
        lastSeen = { state: value.run?.state, terminal: value.run?.terminal };
        return value.run.terminal ? value : null;
      },
      30000,
      200,
    );
  } catch (error) {
    throw new Error(`run ${runId} did not settle after the approval: ${JSON.stringify(lastSeen)}`);
  }
  assert(detail.run.state === "completed", `scheduled run ended ${detail.run.state}`);

  await goto("#/activity?tab=tasks");
  await waitFor(
    () => document.querySelector(`[data-state="finished"] a.activity-row[data-chat-id="${taskId}"]`),
    15000,
  );
  steps.push("the state change decided in the chat showed in Tasks with no second edit");

  await goto(`#/chat/${taskId}`);
  await waitFor(() => document.querySelector("[data-task-panel]"), 12000);
  const ruleNode = await waitFor(() => document.querySelector("[data-standing-rule]"), 12000);
  const ruleSentence = textOf(ruleNode);
  const ruleId = ruleNode.dataset.ruleId || "";
  assert(ruleSentence.toLowerCase().includes("standing rule"), "rule sentence is not plain language");
  assert(!ruleSentence.includes(ruleId), "rule sentence leaks the rule id");
  assert(!ruleSentence.includes("allowed_by_standing_rule"), "rule sentence leaks the policy code");
  steps.push(`scheduled task names its rule: ${ruleSentence}`);

  const finalPanel = document.querySelector("[data-task-panel]");
  const actionLog = [];
  for (const id of runIds) actionLog.push(await sequenceCheck(api, id));
  assert(actionLog.some((log) => log.log_text.toLowerCase().includes("standing rule used")), "action log misses the standing-rule use record");
  steps.push(`action log covers ${actionLog.reduce((sum, log) => sum + log.records, 0)} records`);

  const draftId = `draft-${sanitize(runId)}`;
  await goto("#/files");
  const draftRow = await waitFor(
    () => document.querySelector(`[data-file-row][data-file-id="${draftId}"]`),
    12000,
  );
  assert(textOf(draftRow).includes("Draft"), "draft row has no Draft kind");
  await goto(`#/files/${draftId}`);
  await waitFor(() => document.querySelector(`[data-file-view][data-file-id="${draftId}"]`), 12000);
  const promptNode = await waitFor(() => document.querySelector("[data-file-prompt]"), 8000);
  const promptText = textOf(promptNode);
  const prompt = detail.run.prompt || "";
  assert(prompt && promptText.includes(prompt), "deliverable does not show its prompt");
  const sourceNodes = [...document.querySelectorAll("[data-file-sources] [data-file-source]")];
  const executed = (detail.events || []).filter((event) => event.type === "tool.executed");
  assert(executed.length > 0, "the run has no tool execution records");
  assert(sourceNodes.length === executed.length, `sources listed ${sourceNodes.length} of ${executed.length}`);
  for (const node of sourceNodes) {
    assert(textOf(node).includes("Open record"), "a source has no openable record link");
  }
  const runHref = document.querySelector("[data-file-run]")?.getAttribute("href") || "";
  assert(runHref === `#/runs/${runId}`, `producing run link is ${runHref}`);
  const chatHref = document.querySelector("[data-file-chat]")?.getAttribute("href") || "";
  assert(chatHref === `#/chat/${taskId}`, `from-chat link is ${chatHref}`);
  steps.push(`deliverable ${draftId} opens with its prompt and ${sourceNodes.length} sources`);

  const details = {
    task_id: taskId,
    before_state: "needs-you",
    after_state: "finished",
    run_id: runId,
    permission: {
      schedule_sentence: scheduleSentence,
      bot_lines: botLines,
      posture_lines: postureLines,
      standing_rule: {
        rule_id: ruleId,
        decision_id: ruleNode.dataset.decisionId || "",
        sentence: ruleSentence,
        records: (ruleNode.dataset.recordSeqs || "").split(",").filter(Boolean).map(Number),
      },
    },
    action_log: actionLog,
    deliverable: {
      file_id: draftId,
      prompt,
      sources: sourceNodes.map((node) => ({
        seq: node.dataset.sourceSeq,
        text: textOf(node),
      })),
      run_href: runHref,
      chat_href: chatHref,
      versions: document.querySelectorAll("[data-file-view] .version-row[aria-current='true']").length,
    },
  };
  await attachStep(api, ctx, taskId, attachName, steps, details);
  return details;
}

export async function deliverableExportTest(api, ctx, steps) {
  await waitFor(() => window.hutch?.state?.daemon?.channel === true, 15000);
  const data = await api.selftestData();
  const fileId = data.file_id;
  assert(fileId, "HUTCH_SELFTEST_FILE_ID is required for deliverable-export");
  await goto(`#/files/${fileId}`);
  await waitFor(() => document.querySelector("[data-file-view]"), 12000);

  const share = await waitFor(() => document.querySelector('#topbar-slot [data-action="share-file"]'), 12000);
  share.click();
  const shareNotice = await waitFor(() => {
    const notice = document.querySelector("[data-file-notice]");
    return notice && notice.textContent.includes("Share links are not live") ? textOf(notice) : null;
  }, 8000);
  steps.push("the share control is present and honest: no link is made");

  const exportButton = document.querySelector('#topbar-slot [data-action="export-file"]');
  assert(exportButton, "the file route has no Export action");
  exportButton.click();
  const notice = await waitFor(() => {
    const node = document.querySelector("[data-file-notice]");
    return node?.dataset?.exportPath ? node : null;
  }, 15000, 200);
  const exportPath = notice.dataset.exportPath;
  assert(notice.textContent.includes("Exported to"), "export notice does not name the path");
  steps.push(`explicit Export wrote ${exportPath}`);
  return { file_id: fileId, export_path: exportPath, notice: textOf(notice), share_notice: shareNotice };
}
