import { escapeHtml, stateBadge, stateWord } from "./util.js";
import { buildReceipts } from "./run-receipts.js";
import { approvalCardHtml } from "./approval-view.js";

function permissionBlock(task) {
  const schedule = task.schedule;
  const rules = task.standing_rules || [];
  const scheduleLine = schedule?.sentence || "";
  const botLines = task.bot_lines || [];
  const postureLines = task.posture?.lines || [];
  const profileId = task.posture?.profile_id || "";
  const attrs = schedule?.expression
    ? ` data-schedule-expression="${escapeHtml(schedule.expression)}" data-schedule-timezone="${escapeHtml(
        schedule.timezone,
      )}"`
    : "";
  const posture = postureLines
    .map((line) => `<p class="task-posture-line" data-posture-line>${escapeHtml(line)}</p>`)
    .join("");
  const ruleRows = rules.length
    ? rules
        .map(
          (rule) => `<p class="task-rule-line" data-standing-rule data-rule-id="${escapeHtml(
            rule.rule_id,
          )}" data-decision-id="${escapeHtml(rule.decision_id)}" data-record-seqs="${(rule.records || []).join(
            ",",
          )}">${escapeHtml(rule.sentence)}</p>`,
        )
        .join("")
    : `<p class="view-note" data-no-standing-rules>No standing rule was used by this task's runs.</p>`;
  return `<section class="task-permission" data-task-permission data-origin="${escapeHtml(
    task.origin || "",
  )}" data-scheduled="${task.scheduled ? "true" : "false"}"${attrs}>
    <h3 class="task-section-title">Standing permission</h3>
    ${scheduleLine ? `<p class="task-permission-line" data-schedule-sentence>${escapeHtml(scheduleLine)}</p>` : ""}
    ${botLines
      .map((line) => `<p class="task-permission-line" data-bot-line>${escapeHtml(line)}</p>`)
      .join("")}
    <div class="task-posture" data-posture-lines>${posture}</div>
    <div class="task-rules" data-standing-rules>${ruleRows}</div>
    ${
      profileId
        ? `<p class="view-note" data-profile-id="${escapeHtml(profileId)}">Permission profile: ${escapeHtml(
            profileId,
          )}</p>`
        : ""
    }
  </section>`;
}

function logItem(item) {
  const seqs = item.seqs?.length ? item.seqs : [item.seq];
  const start = seqs[0];
  const end = seqs[seqs.length - 1];
  const label = seqs.length === 1 ? String(start) : `${start}-${end}`;
  const text = item.text || "";
  return `<li class="task-log-item" data-action-item data-action-seqs="${seqs.join(",")}" data-kind="${escapeHtml(
    item.kind || "",
  )}" data-status="${escapeHtml(item.status || "")}">
    <span class="task-log-seq">${escapeHtml(label)}</span>
    <span class="task-log-body">
      <span class="task-log-title">${escapeHtml(item.title || "Record")}</span>
      ${text ? `<span class="task-log-text">${escapeHtml(text)}</span>` : ""}
    </span>
    <span class="task-log-at">${escapeHtml(item.at || "")}</span>
  </li>`;
}

function runLog(detail) {
  const receipts = buildReceipts(detail);
  const run = detail.run || {};
  const items = receipts.items || [];
  const count = receipts.summary?.records ?? items.reduce((total, item) => total + (item.seqs?.length || 1), 0);
  return `<div class="task-run-log" data-task-run="${escapeHtml(run.id || "")}" data-record-count="${count}" data-run-state="${escapeHtml(
    run.state || "",
  )}">
    <div class="task-run-head">
      <span class="task-run-id">${escapeHtml(run.id || "run")}</span>
      <span class="task-run-state">${escapeHtml(stateWord(run.state || ""))}</span>
      <span class="task-run-count">${count} records</span>
    </div>
    <ol class="task-log-list">${items.map(logItem).join("")}</ol>
  </div>`;
}

export function renderTaskPanel(task) {
  if (!task) return "";
  const runs = task.runs || [];
  const permission =
    task.origin === "schedule" || task.origin === "trigger" || (task.standing_rules || []).length
      ? permissionBlock(task)
      : "";
  return `<section class="task-panel" data-task-panel data-task-state="${escapeHtml(
    task.state || "",
  )}" data-task-origin="${escapeHtml(task.origin || "")}">
    <div class="task-panel-head">
      <h2 class="task-panel-title">Task details</h2>
      ${stateBadge(task.state || "finished", task.state_word || stateWord(task.state))}
    </div>
    <p class="task-panel-note">Derived from this task's chat and run records. State: ${escapeHtml(
      task.state_word || stateWord(task.state),
    )}.</p>
    ${permission}
    <section class="task-action-log" data-task-action-log aria-label="Local action log">
      <h3 class="task-section-title">Local action log</h3>
      <p class="view-note">Every record from the local transcript store, in order. Nothing is edited or paraphrased from a run summary.</p>
      <div class="task-run-logs">${
        runs.length ? runs.map(runLog).join("") : `<p class="view-note">No local run records were found for this task.</p>`
      }</div>
    </section>
  </section>`;
}

export function pendingCardsForTask(approvals, task) {
  if (!task) return [];
  const ids = new Set(Array.isArray(task.run_ids) ? task.run_ids : []);
  if (task.run_id) ids.add(task.run_id);
  if (task.detail?.run?.id) ids.add(task.detail.run.id);
  if (!ids.size) return [];
  return (approvals?.cards || []).filter(
    (card) => card.state === "pending" && ids.has(card.run_id),
  );
}

export function renderApprovalDock(cards, notices = {}) {
  if (!cards?.length) return "";
  const body = cards
    .map((card) => {
      const notice = notices[card.id];
      const text = notice
        ? `Refused (${notice.code || "refused"}): ${notice.message || "The decision was refused."} The approval stays pending.`
        : "";
      return `<div class="chat-approval-card" data-chat-approval="${escapeHtml(card.id)}">${approvalCardHtml(
        card,
        text,
      )}</div>`;
    })
    .join("");
  return `<section class="chat-approval-dock" data-chat-approvals data-count="${cards.length}" aria-label="Needs you">
    <div class="chat-approval-head">
      <span class="panel-title">Needs you</span>
      <span class="needs-count">${cards.length}</span>
    </div>
    ${body}
  </section>`;
}
